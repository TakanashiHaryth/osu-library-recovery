use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use recovery_core::{BeatmapSet, DownloadVariant};
use regex::Regex;
use reqwest::{Client, StatusCode};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use tokio::sync::{RwLock, Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::provider::{BeatmapDownloadProvider, MinoDownloadProvider};
use crate::validator::{
    ArchiveValidator, ValidationResult, MAX_PACKAGE_BYTES, MISMATCHED_SET_ID_MESSAGE,
    MISSING_SET_ID_MESSAGE, TRUNCATED_ENTRY_MESSAGE,
};

#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub success: bool,
    pub local_path: Option<PathBuf>,
    pub error_message: Option<String>,
    pub sha256_hash: Option<String>,
    pub file_size_bytes: u64,
    pub unavailable: bool,
    pub provider_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DownloadProgressUpdate {
    pub percentage: Option<f64>,
    pub bytes_received: u64,
    pub total_bytes: Option<u64>,
    pub message: String,
    pub bytes_per_second: f64,
}

pub fn format_speed(bytes_per_second: f64) -> String {
    if bytes_per_second <= 0.0 {
        return "0 KB/s".to_string();
    }
    if bytes_per_second >= 1024.0 * 1024.0 {
        format!("{:.2} MB/s", bytes_per_second / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KB/s", bytes_per_second / 1024.0)
    }
}

#[derive(Clone)]
pub struct BeatmapDownloader {
    http: Client,
    providers: Vec<Arc<dyn BeatmapDownloadProvider>>,
    legacy_checksums: Arc<RwLock<HashMap<i32, HashSet<String>>>>,
    official_gate: Arc<Semaphore>,
    official_base_url: String,
}

impl BeatmapDownloader {
    pub fn new() -> Result<Self, reqwest::Error> {
        let http = Client::builder()
            .user_agent("BeatmapLibraryRecovery/3.0")
            .connect_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self::with_providers(http, vec![Arc::new(MinoDownloadProvider)]))
    }

    pub fn with_providers(http: Client, providers: Vec<Arc<dyn BeatmapDownloadProvider>>) -> Self {
        let providers = if providers.is_empty() {
            vec![Arc::new(MinoDownloadProvider) as Arc<dyn BeatmapDownloadProvider>]
        } else {
            providers
        };
        Self {
            http,
            providers,
            legacy_checksums: Arc::new(RwLock::new(HashMap::new())),
            official_gate: Arc::new(Semaphore::new(2)),
            official_base_url: "https://osu.ppy.sh".to_string(),
        }
    }

    pub fn with_official_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.official_base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn primary_provider(&self) -> &dyn BeatmapDownloadProvider {
        self.providers[0].as_ref()
    }

    pub async fn download_set<F>(
        &self,
        set: &BeatmapSet,
        target_path: &Path,
        variant: DownloadVariant,
        mut on_progress: F,
        ct: &CancellationToken,
    ) -> Result<DownloadResult, String>
    where
        F: FnMut(DownloadProgressUpdate),
    {
        if set.set_id <= 0 {
            return Ok(DownloadResult {
                success: false,
                local_path: None,
                error_message: Some("This local beatmap has no online Set ID.".to_string()),
                sha256_hash: None,
                file_size_bytes: 0,
                unavailable: true,
                provider_name: None,
            });
        }
        if target_path.exists() {
            return Ok(DownloadResult {
                success: false,
                local_path: None,
                error_message: Some("Destination already exists; it has been preserved.".to_string()),
                sha256_hash: None,
                file_size_bytes: 0,
                unavailable: false,
                provider_name: None,
            });
        }

        let mut last_result: Option<DownloadResult> = None;
        for provider in &self.providers {
            if variant == DownloadVariant::NoVideo && !provider.supports_no_video() {
                last_result = Some(DownloadResult {
                    success: false,
                    local_path: None,
                    error_message: Some(format!("{} does not support No Video downloads.", provider.display_name())),
                    sha256_hash: None,
                    file_size_bytes: 0,
                    unavailable: false,
                    provider_name: Some(provider.display_name().to_string()),
                });
                continue;
            }
            let res = self
                .download_from_provider(provider.as_ref(), set, target_path, variant, &mut on_progress, ct)
                .await?;
            if res.success {
                return Ok(res);
            }
            last_result = Some(res);
        }

        Ok(last_result.unwrap_or(DownloadResult {
            success: false,
            local_path: None,
            error_message: Some("Download could not be completed.".to_string()),
            sha256_hash: None,
            file_size_bytes: 0,
            unavailable: false,
            provider_name: None,
        }))
    }

    async fn download_from_provider<F>(
        &self,
        provider: &dyn BeatmapDownloadProvider,
        set: &BeatmapSet,
        target_path: &Path,
        variant: DownloadVariant,
        on_progress: &mut F,
        ct: &CancellationToken,
    ) -> Result<DownloadResult, String>
    where
        F: FnMut(DownloadProgressUpdate),
    {
        let url = provider.build_download_url(set.set_id, variant)?;
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create staging dir: {e}"))?;
        }
        let temporary = target_path.with_extension(format!("osz.{}.tmp", Uuid::new_v4().simple()));
        let mut entity_tag: Option<String> = None;
        let mut last_modified: Option<String> = None;
        let mut known_total: Option<u64> = None;

        let result = async {
            for attempt in 0..3u32 {
                if ct.is_cancelled() {
                    return Err("Cancelled.".to_string());
                }

                let mut existing_bytes = std::fs::metadata(&temporary).map(|m| m.len()).unwrap_or(0);
                let requesting_range = provider.supports_byte_range_resume() && existing_bytes > 0;
                let mut req = self.http.get(url.clone());
                if requesting_range {
                    req = req.header("Range", format!("bytes={existing_bytes}-"));
                    if let Some(ref etag) = entity_tag {
                        req = req.header("If-Range", etag);
                    } else if let Some(ref lm) = last_modified {
                        req = req.header("If-Range", lm);
                    }
                }

                on_progress(DownloadProgressUpdate {
                    percentage: known_total.filter(|&t| t > 0).map(|t| 100.0 * existing_bytes as f64 / t as f64),
                    bytes_received: existing_bytes,
                    total_bytes: known_total,
                    message: if attempt == 0 {
                        format!("Connecting to {}: {}", provider.display_name(), set.title)
                    } else {
                        format!("Retrying {} (attempt {}/3): {}", provider.display_name(), attempt + 1, set.title)
                    },
                    bytes_per_second: 0.0,
                });

                let resp = match tokio::select! {
                    _ = ct.cancelled() => return Err("Cancelled.".to_string()),
                    r = tokio::time::timeout(Duration::from_secs(30), req.send()) => r,
                } {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => {
                        if attempt == 2 {
                            return Ok(fail_res(
                                provider.display_name(),
                                format!("Download from {} was interrupted after 3 attempts. Details: {e}", provider.display_name()),
                                false,
                            ));
                        }
                        tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))).await;
                        continue;
                    }
                    Err(_) => {
                        if attempt == 2 {
                            return Ok(fail_res(
                                provider.display_name(),
                                "Download timed out after 3 attempts. Please retry later.".to_string(),
                                false,
                            ));
                        }
                        tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))).await;
                        continue;
                    }
                };

                if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE && requesting_range {
                    let _ = std::fs::remove_file(&temporary);
                    known_total = None;
                    entity_tag = None;
                    last_modified = None;
                    continue;
                }

                if resp.status() == StatusCode::TOO_MANY_REQUESTS || resp.status().is_server_error() {
                    if attempt == 2 {
                        return Ok(fail_res(
                            provider.display_name(),
                            format!("Download source returned HTTP {} after 3 attempts.", resp.status().as_u16()),
                            false,
                        ));
                    }
                    let delay = parse_retry_after(&resp)
                        .unwrap_or_else(|| Duration::from_millis(500 * (1 << attempt)));
                    on_progress(DownloadProgressUpdate {
                        percentage: None,
                        bytes_received: existing_bytes,
                        total_bytes: known_total,
                        message: format!(
                            "{} returned HTTP {}; retrying in {}s...",
                            provider.display_name(),
                            resp.status().as_u16(),
                            delay.as_secs().max(1)
                        ),
                        bytes_per_second: 0.0,
                    });
                    tokio::select! {
                        _ = ct.cancelled() => return Err("Cancelled.".to_string()),
                        _ = tokio::time::sleep(delay) => {}
                    }
                    continue;
                }

                if !resp.status().is_success() {
                    let unavail = matches!(resp.status(), StatusCode::NOT_FOUND | StatusCode::GONE);
                    return Ok(fail_res(
                        provider.display_name(),
                        format!(
                            "{} returned HTTP {}. The package is unavailable from this source; check {} or use a local package.",
                            provider.display_name(),
                            resp.status().as_u16(),
                            set.official_url()
                        ),
                        unavail,
                    ));
                }

                let mut append_mode = false;
                let mut expected_total = resp.content_length();
                if resp.status() == StatusCode::PARTIAL_CONTENT && requesting_range {
                    if let Some((from, total_opt)) = parse_content_range(&resp) {
                        if from == existing_bytes {
                            append_mode = true;
                            expected_total = total_opt
                                .or_else(|| expected_total.map(|rem| existing_bytes + rem))
                                .or(known_total);
                        } else {
                            let _ = std::fs::remove_file(&temporary);
                            known_total = None;
                            if attempt < 2 {
                                continue;
                            }
                            return Ok(fail_res(
                                provider.display_name(),
                                format!("{} returned an unexpected byte range.", provider.display_name()),
                                false,
                            ));
                        }
                    }
                } else {
                    existing_bytes = 0;
                    entity_tag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
                    last_modified = resp.headers().get("last-modified").and_then(|v| v.to_str().ok()).map(String::from);
                    known_total = expected_total;
                }

                if expected_total.is_some_and(|t| t > MAX_PACKAGE_BYTES) {
                    return Ok(fail_res(
                        provider.display_name(),
                        "Download exceeds the 1 GiB recovery size limit.".to_string(),
                        false,
                    ));
                }

                let mut out = if append_mode {
                    OpenOptions::new().create(true).append(true).open(&temporary).await
                } else {
                    OpenOptions::new().create(true).write(true).truncate(true).open(&temporary).await
                }
                .map_err(|e| format!("Cannot open temp file: {e}"))?;

                let mut stream = resp.bytes_stream();
                let mut total = existing_bytes;
                let mut session_bytes: u64 = 0;
                let transfer_start = Instant::now();
                let mut last_report = Instant::now() - Duration::from_secs(1);
                let mut stream_err: Option<String> = None;

                while let Some(chunk_res) = tokio::select! {
                    _ = ct.cancelled() => return Err("Cancelled.".to_string()),
                    next = tokio::time::timeout(Duration::from_secs(30), stream.next()) => match next {
                        Ok(item) => item,
                        Err(_) => {
                            stream_err = Some("Connection stalled for 30 seconds without receiving data.".to_string());
                            None
                        }
                    }
                } {
                    match chunk_res {
                        Ok(chunk) => {
                            total = total.saturating_add(chunk.len() as u64);
                            session_bytes = session_bytes.saturating_add(chunk.len() as u64);
                            if total > MAX_PACKAGE_BYTES {
                                let _ = std::fs::remove_file(&temporary);
                                return Ok(fail_res(
                                    provider.display_name(),
                                    "Download exceeds the recovery size limit.".to_string(),
                                    false,
                                ));
                            }
                            if let Err(e) = out.write_all(&chunk).await {
                                stream_err = Some(format!("Disk write error: {e}"));
                                break;
                            }
                            let pct = expected_total
                                .filter(|&t| t > 0)
                                .map(|t| (100.0 * total as f64 / t as f64).min(99.0));
                            let now = Instant::now();
                            if now.duration_since(last_report) >= Duration::from_millis(150)
                                || expected_total.is_some_and(|t| total == t)
                            {
                                last_report = now;
                                let elapsed = transfer_start.elapsed().as_secs_f64().max(0.05);
                                let bps = session_bytes as f64 / elapsed;
                                let dl_mb = total as f64 / (1024.0 * 1024.0);
                                let msg = if let Some(exp) = expected_total.filter(|&t| t > 0) {
                                    format!(
                                        "Downloading {}: {:.1} / {:.1} MB ({:.0}%) · {}",
                                        set.title,
                                        dl_mb,
                                        exp as f64 / (1024.0 * 1024.0),
                                        pct.unwrap_or(0.0),
                                        format_speed(bps)
                                    )
                                } else {
                                    format!("Downloading {}: {:.1} MB · {}", set.title, dl_mb, format_speed(bps))
                                };
                                on_progress(DownloadProgressUpdate {
                                    percentage: pct,
                                    bytes_received: total,
                                    total_bytes: expected_total,
                                    message: msg,
                                    bytes_per_second: bps,
                                });
                            }
                        }
                        Err(e) => {
                            stream_err = Some(format!("Stream interrupted: {e}"));
                            break;
                        }
                    }
                }
                let _ = out.flush().await;
                drop(out);

                if stream_err.is_none() && expected_total.is_some_and(|exp| total != exp) {
                    stream_err = Some("Download was truncated.".to_string());
                }

                if let Some(err_msg) = stream_err {
                    if attempt == 2 {
                        return Ok(fail_res(
                            provider.display_name(),
                            format!(
                                "Download from {} was interrupted after 3 attempts. Please retry later. Details: {err_msg}",
                                provider.display_name()
                            ),
                            false,
                        ));
                    }
                    on_progress(DownloadProgressUpdate {
                        percentage: None,
                        bytes_received: total,
                        total_bytes: expected_total,
                        message: format!("Transfer interrupted for {}; retrying ({}/3)...", set.title, attempt + 2),
                        bytes_per_second: 0.0,
                    });
                    tokio::select! {
                        _ = ct.cancelled() => return Err("Cancelled.".to_string()),
                        _ = tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))) => {}
                    }
                    continue;
                }

                on_progress(DownloadProgressUpdate {
                    percentage: Some(99.0),
                    bytes_received: total,
                    total_bytes: expected_total,
                    message: format!("Validating package: {}", set.title),
                    bytes_per_second: 0.0,
                });

                let validation = self
                    .validate_package(&temporary, Some(set.set_id), variant == DownloadVariant::NoVideo, ct)
                    .await?;

                if validation.error_message.as_deref() == Some(TRUNCATED_ENTRY_MESSAGE) && attempt < 2 {
                    let _ = std::fs::remove_file(&temporary);
                    known_total = None;
                    tokio::select! {
                        _ = ct.cancelled() => return Err("Cancelled.".to_string()),
                        _ = tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))) => {}
                    }
                    continue;
                }

                if !validation.is_valid {
                    let err = if validation.error_message.as_deref() == Some(TRUNCATED_ENTRY_MESSAGE) {
                        format!(
                            "{} returned an incomplete archive after 3 attempts. Please retry later.",
                            provider.display_name()
                        )
                    } else {
                        validation.error_message.unwrap_or_else(|| "Validation failed.".to_string())
                    };
                    return Ok(DownloadResult {
                        success: false,
                        local_path: None,
                        error_message: Some(err),
                        sha256_hash: None,
                        file_size_bytes: validation.file_size_bytes,
                        unavailable: false,
                        provider_name: Some(provider.display_name().to_string()),
                    });
                }

                std::fs::rename(&temporary, target_path)
                    .map_err(|e| format!("Failed finalizing package: {e}"))?;
                return Ok(DownloadResult {
                    success: true,
                    local_path: Some(target_path.to_path_buf()),
                    error_message: None,
                    sha256_hash: validation.sha256_hash,
                    file_size_bytes: validation.file_size_bytes,
                    unavailable: false,
                    provider_name: Some(provider.display_name().to_string()),
                });
            }

            Ok(fail_res(provider.display_name(), "Download could not be completed.".to_string(), false))
        }
        .await;

        if temporary.exists() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    pub async fn validate_package(
        &self,
        path: &Path,
        expected_set_id: Option<i32>,
        require_no_video: bool,
        ct: &CancellationToken,
    ) -> Result<ValidationResult, String> {
        let path_owned = path.to_path_buf();
        let validation = tokio::task::spawn_blocking(move || {
            ArchiveValidator::validate_osz(&path_owned, expected_set_id, require_no_video, None)
        })
        .await
        .map_err(|e| format!("Validator task failed: {e}"))?;

        let needs_official = matches!(
            validation.error_message.as_deref(),
            Some(MISSING_SET_ID_MESSAGE) | Some(MISMATCHED_SET_ID_MESSAGE)
        );
        let Some(set_id) = expected_set_id.filter(|&id| id > 0) else {
            return Ok(validation);
        };
        if !needs_official {
            return Ok(validation);
        }

        match self.get_official_beatmap_checksums(set_id, ct).await {
            Ok(checksums) => {
                let path_owned = path.to_path_buf();
                let verified = tokio::task::spawn_blocking(move || {
                    ArchiveValidator::validate_osz(&path_owned, Some(set_id), require_no_video, Some(&checksums))
                })
                .await
                .map_err(|e| format!("Validator task failed: {e}"))?;
                if verified.is_valid {
                    Ok(verified)
                } else {
                    Ok(ValidationResult {
                        error_message: Some(
                            "Legacy beatmap checksum did not match the requested set on osu!. Package was rejected."
                                .to_string(),
                        ),
                        ..verified
                    })
                }
            }
            Err(e) if ct.is_cancelled() => Err(e),
            Err(e) => Ok(ValidationResult {
                error_message: Some(format!(
                    "Legacy package Set IDs need official checksum verification, which could not complete: {e}"
                )),
                ..validation
            }),
        }
    }

    pub async fn get_official_beatmap_checksums(
        &self,
        set_id: i32,
        ct: &CancellationToken,
    ) -> Result<HashSet<String>, String> {
        if set_id <= 0 {
            return Err("Invalid Set ID.".to_string());
        }
        if let Some(cached) = self.legacy_checksums.read().await.get(&set_id) {
            return Ok(cached.clone());
        }
        let _permit = self
            .official_gate
            .acquire()
            .await
            .map_err(|_| "Official metadata limiter closed.".to_string())?;
        if let Some(cached) = self.legacy_checksums.read().await.get(&set_id) {
            return Ok(cached.clone());
        }

        let url = format!("{}/beatmapsets/{set_id}", self.official_base_url);
        let resp = tokio::select! {
            _ = ct.cancelled() => return Err("Cancelled.".to_string()),
            r = tokio::time::timeout(Duration::from_secs(30), self.http.get(&url).send()) => {
                r.map_err(|_| "Official metadata request timed out.".to_string())?
                    .map_err(|e| format!("Official metadata HTTP error: {e}"))?
            }
        };
        if !resp.status().is_success() {
            return Err(format!("Official metadata returned HTTP {}.", resp.status().as_u16()));
        }
        let html = resp
            .text()
            .await
            .map_err(|e| format!("Official metadata read error: {e}"))?;
        if html.len() > 4 * 1024 * 1024 {
            return Err("Official metadata exceeds the read limit.".to_string());
        }

        let re = Regex::new(r#"(?is)<script\b[^>]*\bid=["']json-beatmapset["'][^>]*>(.*?)</script>"#)
            .expect("valid regex");
        let caps = re
            .captures(&html)
            .ok_or_else(|| "Official beatmap metadata was not available.".to_string())?;
        let doc: serde_json::Value =
            serde_json::from_str(&caps[1]).map_err(|e| format!("Official metadata JSON invalid: {e}"))?;
        if doc.get("id").and_then(|v| v.as_i64()) != Some(i64::from(set_id)) {
            return Err("Official metadata identifies another set.".to_string());
        }
        let checksums: HashSet<String> = doc
            .get("beatmaps")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Official metadata has no beatmaps array.".to_string())?
            .iter()
            .filter_map(|m| m.get("checksum").and_then(|v| v.as_str()))
            .filter(|h| h.len() == 32 && h.chars().all(|c| c.is_ascii_hexdigit()))
            .map(|h| h.to_ascii_lowercase())
            .collect();
        if checksums.is_empty() {
            return Err("Official metadata has no beatmap checksums.".to_string());
        }

        self.legacy_checksums
            .write()
            .await
            .insert(set_id, checksums.clone());
        Ok(checksums)
    }
}

fn fail_res(provider: &str, msg: String, unavailable: bool) -> DownloadResult {
    DownloadResult {
        success: false,
        local_path: None,
        error_message: Some(msg),
        sha256_hash: None,
        file_size_bytes: 0,
        unavailable,
        provider_name: Some(provider.to_string()),
    }
}

fn parse_retry_after(resp: &reqwest::Response) -> Option<Duration> {
    let val = resp.headers().get("retry-after")?.to_str().ok()?.trim();
    let secs = val.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.min(60)))
}

fn parse_content_range(resp: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let val = resp.headers().get("content-range")?.to_str().ok()?.trim();
    let rest = val.strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (from_str, _) = range_part.split_once('-')?;
    let from = from_str.trim().parse::<u64>().ok()?;
    let total = if total_part.trim() == "*" {
        None
    } else {
        total_part.trim().parse::<u64>().ok()
    };
    Some((from, total))
}
