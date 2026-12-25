use std::collections::HashSet;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use recovery_core::{
    deduplicate, BeatmapDifficulty, BeatmapSet, EvidenceLevel, EvidenceRecord, Ruleset,
};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum OsuApiError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Request cancelled.")]
    Cancelled,
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsuUser {
    pub id: i32,
    pub username: String,
    #[serde(default)]
    pub avatar_url: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default = "default_expires")]
    expires_in: i64,
}

fn default_expires() -> i64 {
    86400
}

#[derive(Debug, Deserialize)]
struct MostPlayedItem {
    beatmap_id: i32,
    count: i32,
    beatmap: Option<MostPlayedBeatmap>,
    beatmapset: Option<MostPlayedBeatmapSet>,
}

#[derive(Debug, Deserialize)]
struct MostPlayedBeatmap {
    id: i32,
    #[serde(default)]
    version: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    difficulty_rating: f64,
}

#[derive(Debug, Deserialize)]
struct MostPlayedBeatmapSet {
    id: i32,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    creator: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    video: bool,
}

#[derive(Debug, Clone)]
pub struct DiscoveryResult {
    pub sets: Vec<BeatmapSet>,
    pub notice: String,
}

struct AuthState {
    access_token: Option<String>,
    expires_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct OsuApiClient {
    http: Client,
    base_url: String,
    auth: Arc<RwLock<AuthState>>,
}

impl OsuApiClient {
    pub fn new() -> Result<Self, OsuApiError> {
        let http = Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self::with_client(http, "https://osu.ppy.sh"))
    }

    pub fn with_client(http: Client, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            auth: Arc::new(RwLock::new(AuthState {
                access_token: None,
                expires_at: DateTime::<Utc>::MIN_UTC,
            })),
        }
    }

    pub async fn is_authenticated(&self) -> bool {
        let guard = self.auth.read().await;
        guard.access_token.as_ref().is_some_and(|t| !t.is_empty()) && Utc::now() < guard.expires_at
    }

    async fn bearer_token(&self) -> Option<String> {
        let guard = self.auth.read().await;
        if Utc::now() < guard.expires_at {
            guard.access_token.clone()
        } else {
            None
        }
    }

    pub async fn authenticate(
        &self,
        client_id: i32,
        client_secret: &str,
        ct: &CancellationToken,
    ) -> Result<bool, OsuApiError> {
        let url = format!("{}/oauth/token", self.base_url);
        let form = [
            ("client_id", client_id.to_string()),
            ("client_secret", client_secret.to_string()),
            ("grant_type", "client_credentials".to_string()),
            ("scope", "public".to_string()),
        ];

        for attempt in 0..3 {
            if ct.is_cancelled() {
                return Err(OsuApiError::Cancelled);
            }
            let resp = tokio::select! {
                _ = ct.cancelled() => return Err(OsuApiError::Cancelled),
                r = self.http.post(&url).form(&form).send() => r?,
            };
            if attempt < 2 && (resp.status() == StatusCode::TOO_MANY_REQUESTS || resp.status().is_server_error()) {
                tokio::time::sleep(Duration::from_millis(500 * (1 << attempt))).await;
                continue;
            }
            if !resp.status().is_success() {
                return Ok(false);
            }
            let parsed: TokenResponse = resp.json().await?;
            let mut guard = self.auth.write().await;
            guard.access_token = Some(parsed.access_token);
            guard.expires_at = Utc::now() + chrono::Duration::seconds((parsed.expires_in - 60).max(60));
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn resolve_user(
        &self,
        username_or_id: &str,
        ct: &CancellationToken,
    ) -> Result<Option<OsuUser>, OsuApiError> {
        let trimmed = username_or_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        if let Some(token) = self.bearer_token().await {
            let url = format!("{}/api/v2/users/{}", self.base_url, urlencoding_segment(trimmed));
            if let Ok(resp) = self.get_with_retry(&url, Some(&token), ct).await {
                if resp.status().is_success() {
                    if let Ok(user) = resp.json::<OsuUser>().await {
                        return Ok(Some(user));
                    }
                }
            }
        }

        if let Ok(direct_id) = trimmed.parse::<i32>() {
            if direct_id > 0 {
                return Ok(Some(OsuUser {
                    id: direct_id,
                    username: trimmed.to_string(),
                    avatar_url: format!("https://a.ppy.sh/{direct_id}"),
                }));
            }
        }

        // Public web redirect resolver
        let web_url = format!("{}/users/{}", self.base_url, urlencoding_segment(trimmed));
        let web_res = tokio::select! {
            _ = ct.cancelled() => return Err(OsuApiError::Cancelled),
            r = self.http.get(&web_url).header("Accept", "text/html,application/xhtml+xml").send() => r,
        };

        if let Ok(resp) = web_res {
            if let Some(user) = extract_user_from_url(resp.url().as_str(), trimmed) {
                return Ok(Some(user));
            }
        }

        // Fallback via system curl (handles Cloudflare TLS fingerprint if needed)
        self.resolve_user_with_curl(trimmed, ct).await
    }

    pub async fn lookup_beatmap_by_checksum(
        &self,
        checksum: &str,
        ct: &CancellationToken,
    ) -> Result<Option<BeatmapSet>, OsuApiError> {
        if checksum.len() != 32 || !checksum.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(None);
        }
        let Some(token) = self.bearer_token().await else {
            return Ok(None);
        };
        let url = format!("{}/api/v2/beatmaps/lookup?checksum={checksum}", self.base_url);
        let resp = self.get_with_retry(&url, Some(&token), ct).await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(OsuApiError::Message(format!(
                "Beatmap lookup returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        let root: serde_json::Value = resp.json().await?;
        let Some(set_id) = root.get("beatmapset_id").and_then(|v| v.as_i64()).map(|v| v as i32) else {
            return Ok(None);
        };
        if set_id <= 0 {
            return Ok(None);
        }
        let mut set = BeatmapSet {
            set_id,
            title: format!("Resolved set {set_id}"),
            beatmap_checksum: Some(checksum.to_ascii_lowercase()),
            status: "resolved".to_string(),
            ..Default::default()
        };
        if let Some(meta) = root.get("beatmapset").and_then(|v| v.as_object()) {
            if let Some(t) = meta.get("title").and_then(|v| v.as_str()) {
                set.title = t.to_string();
            }
            if let Some(a) = meta.get("artist").and_then(|v| v.as_str()) {
                set.artist = a.to_string();
            }
            if let Some(c) = meta.get("creator").and_then(|v| v.as_str()) {
                set.mapper = c.to_string();
            }
            if let Some(s) = meta.get("status").and_then(|v| v.as_str()) {
                set.status = s.to_string();
            }
        }
        if let Some(bid) = root.get("id").and_then(|v| v.as_i64()) {
            set.difficulties.push(BeatmapDifficulty {
                beatmap_id: bid as i32,
                version: root
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                star_rating: root
                    .get("difficulty_rating")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                ruleset_id: root
                    .get("mode_int")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
            });
        }
        Ok(Some(set))
    }

    pub async fn discover_player_library<F>(
        &self,
        username_or_id: &str,
        rulesets: &[Ruleset],
        mut on_progress: F,
        ct: &CancellationToken,
    ) -> Result<DiscoveryResult, OsuApiError>
    where
        F: FnMut(String),
    {
        let mut raw_sets: Vec<BeatmapSet> = Vec::new();
        let mut notice = String::new();

        on_progress(format!("Resolving account '{username_or_id}'..."));
        let Some(user) = self.resolve_user(username_or_id, ct).await? else {
            on_progress(format!("Could not resolve user '{username_or_id}'."));
            return Ok(DiscoveryResult {
                sets: Vec::new(),
                notice: format!("Could not resolve user '{username_or_id}'."),
            });
        };

        on_progress(format!("Found user: {} (ID: {}). Fetching Most Played...", user.username, user.id));

        let token = self.bearer_token().await;
        let mut offset = 0usize;
        const LIMIT: usize = 100;
        let mut page = 1usize;
        let mut seen_beatmaps: HashSet<i32> = HashSet::new();

        while !ct.is_cancelled() {
            on_progress(format!("Fetching Most Played page {page} (offset: {offset})..."));
            let rel = if token.is_some() {
                format!("api/v2/users/{}/beatmapsets/most_played?limit={LIMIT}&offset={offset}", user.id)
            } else {
                format!("users/{}/beatmapsets/most_played?limit={LIMIT}&offset={offset}", user.id)
            };
            let url = format!("{}/{rel}", self.base_url);

            let resp = self.get_with_retry(&url, token.as_deref(), ct).await?;
            let json_text = if token.is_none() && is_cloudflare_challenge(&resp) {
                self.fetch_public_json_with_curl(&rel, ct).await?
            } else if !resp.status().is_success() {
                notice.push_str(&format!(
                    "Most-played stopped at page {page}: HTTP {}. Results may be partial. ",
                    resp.status().as_u16()
                ));
                break;
            } else {
                resp.text().await?
            };

            let items: Vec<MostPlayedItem> = serde_json::from_str(&json_text)?;
            if items.is_empty() {
                break;
            }

            let mut new_count = 0usize;
            for item in &items {
                if !seen_beatmaps.insert(item.beatmap_id) {
                    continue;
                }
                new_count += 1;
                if let Some(ref bms) = item.beatmapset {
                    let mut set = BeatmapSet {
                        set_id: bms.id,
                        artist: bms.artist.clone(),
                        title: bms.title.clone(),
                        mapper: bms.creator.clone(),
                        status: bms.status.clone(),
                        has_video: bms.video,
                        ..Default::default()
                    };
                    if let Some(ref bm) = item.beatmap {
                        set.difficulties.push(BeatmapDifficulty {
                            beatmap_id: bm.id,
                            version: bm.version.clone(),
                            star_rating: bm.difficulty_rating,
                            ruleset_id: Ruleset::from_mode_str(&bm.mode) as i32,
                        });
                    }
                    set.evidence.push(EvidenceRecord {
                        level: EvidenceLevel::ConfirmedOnline,
                        source_type: "OsuApi_MostPlayed".to_string(),
                        source_reference: format!("BeatmapId:{}", item.beatmap_id),
                        play_count: Some(item.count),
                        discovered_at: Utc::now(),
                    });
                    raw_sets.push(set);
                }
            }

            if new_count == 0 {
                notice.push_str("Most-played returned a repeated page; stopped to avoid a loop. ");
                break;
            }

            if items.len() < LIMIT {
                break;
            }
            offset += items.len();
            page += 1;
        }

        if ct.is_cancelled() {
            return Err(OsuApiError::Cancelled);
        }

        if let Some(ref tok) = token {
            for &ruleset in rulesets {
                if ct.is_cancelled() {
                    return Err(OsuApiError::Cancelled);
                }
                on_progress(format!("Fetching Recent Scores for {}...", ruleset.display_name()));
                let url = format!(
                    "{}/api/v2/users/{}/scores/recent?include_fails=1&mode={}&limit=50",
                    self.base_url,
                    user.id,
                    ruleset.api_name()
                );
                let resp = self.get_with_retry(&url, Some(tok), ct).await?;
                if !resp.status().is_success() {
                    notice.push_str(&format!(
                        "Recent scores for {}: HTTP {}. ",
                        ruleset.display_name(),
                        resp.status().as_u16()
                    ));
                    continue;
                }
                if let Ok(serde_json::Value::Array(arr)) = resp.json::<serde_json::Value>().await {
                    for el in arr {
                        if let Some(bms) = el.get("beatmapset").and_then(|v| v.as_object()) {
                            if let Some(id) = bms.get("id").and_then(|v| v.as_i64()) {
                                let mut set = BeatmapSet {
                                    set_id: id as i32,
                                    artist: bms.get("artist").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                                    title: bms.get("title").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                                    mapper: bms.get("creator").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                                    status: bms.get("status").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                                    has_video: bms.get("video").and_then(|v| v.as_bool()).unwrap_or(false),
                                    ..Default::default()
                                };
                                set.evidence.push(EvidenceRecord {
                                    level: EvidenceLevel::ConfirmedOnline,
                                    source_type: "OsuApi_RecentScore".to_string(),
                                    source_reference: format!("Ruleset:{}", ruleset.display_name()),
                                    play_count: Some(1),
                                    discovered_at: Utc::now(),
                                });
                                raw_sets.push(set);
                            }
                        }
                    }
                }
            }
        }

        on_progress("Deduplicating and merging library evidence...".to_string());
        let deduplicated = deduplicate(raw_sets);
        on_progress(format!(
            "Discovery complete: {} unique beatmap sets identified.",
            deduplicated.len()
        ));

        Ok(DiscoveryResult {
            sets: deduplicated,
            notice,
        })
    }

    async fn get_with_retry(
        &self,
        url: &str,
        bearer: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<reqwest::Response, OsuApiError> {
        let mut delay_ms = 500u64;
        for attempt in 0..3 {
            if ct.is_cancelled() {
                return Err(OsuApiError::Cancelled);
            }
            let mut req = self
                .http
                .get(url)
                .header("Accept", "application/json")
                .header("X-Requested-With", "XMLHttpRequest");
            if let Some(tok) = bearer {
                req = req.bearer_auth(tok);
            }

            let res = tokio::select! {
                _ = ct.cancelled() => return Err(OsuApiError::Cancelled),
                r = req.send() => r,
            };

            match res {
                Ok(resp) if attempt < 2 && (resp.status() == StatusCode::TOO_MANY_REQUESTS || resp.status().is_server_error()) => {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    delay_ms *= 2;
                    continue;
                }
                Ok(resp) => return Ok(resp),
                Err(_) if attempt < 2 => {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    delay_ms *= 2;
                    continue;
                }
                Err(e) => return Err(OsuApiError::Http(e)),
            }
        }
        Err(OsuApiError::Message("Request failed after retries.".to_string()))
    }

    async fn resolve_user_with_curl(
        &self,
        username: &str,
        ct: &CancellationToken,
    ) -> Result<Option<OsuUser>, OsuApiError> {
        let url = format!("{}/users/{}", self.base_url, urlencoding_segment(username));
        let null_dev = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let output = run_curl(
            &[
                "--output",
                null_dev,
                "--write-out",
                "%{url_effective}",
                &url,
            ],
            ct,
        )
        .await?;
        Ok(extract_user_from_url(output.trim(), username))
    }

    async fn fetch_public_json_with_curl(
        &self,
        relative_url: &str,
        ct: &CancellationToken,
    ) -> Result<String, OsuApiError> {
        let url = format!("{}/{relative_url}", self.base_url);
        run_curl(
            &[
                "--header",
                "Accept: application/json",
                "--header",
                "X-Requested-With: XMLHttpRequest",
                &url,
            ],
            ct,
        )
        .await
    }
}

fn is_cloudflare_challenge(resp: &reqwest::Response) -> bool {
    resp.status() == StatusCode::FORBIDDEN
        && resp
            .headers()
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("challenge"))
}

fn extract_user_from_url(url_str: &str, original_name: &str) -> Option<OsuUser> {
    let parsed = url::Url::parse(url_str).ok()?;
    let last = parsed.path().trim_end_matches('/').rsplit('/').next()?;
    let id = last.parse::<i32>().ok()?;
    if id <= 0 {
        return None;
    }
    Some(OsuUser {
        id,
        username: original_name.to_string(),
        avatar_url: format!("https://a.ppy.sh/{id}"),
    })
}

fn urlencoding_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn run_curl(extra_args: &[&str], ct: &CancellationToken) -> Result<String, OsuApiError> {
    if ct.is_cancelled() {
        return Err(OsuApiError::Cancelled);
    }
    let bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let args: Vec<String> = [
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-time",
        "20",
        "--user-agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/120 Safari/537.36",
    ]
    .into_iter()
    .map(String::from)
    .chain(extra_args.iter().map(|s| (*s).to_string()))
    .collect();

    let res = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(bin);
        cmd.args(&args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        cmd.output()
    })
    .await
    .map_err(|e| OsuApiError::Message(format!("curl task failed: {e}")))?
    .map_err(|e| OsuApiError::Message(format!("curl unavailable: {e}")))?;

    if !res.status.success() {
        return Err(OsuApiError::Message(format!(
            "curl failed: {}",
            String::from_utf8_lossy(&res.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&res.stdout).to_string())
}
