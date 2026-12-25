use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use recovery_core::{
    BeatmapSet, DownloadVariant, OutputMode, RecoveryItemStatus, RecoveryPaths, TargetClient,
};
use recovery_import::{
    ClientImportHandoff, LazerImportHandoff, LazerPathDetector, StableImportHandoff,
    StablePathDetector,
};
use recovery_packaging::{ManifestGenerator, ZipBundleGenerator};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::downloader::BeatmapDownloader;
use crate::job_store::{RecoveryJob, RecoveryJobStore, RecoveryJobSummary};
use crate::local_package::LocalPackageBuilder;

#[derive(Debug, Clone)]
pub struct QueueProgress {
    pub completed_count: usize,
    pub total_count: usize,
    pub percentage: f64,
    pub current_item_title: String,
    pub status_message: String,
    pub bytes_per_second: f64,
    pub updated_set: Option<BeatmapSet>,
}

#[derive(Debug, Clone)]
pub struct StagingCleanupResult {
    pub removed_jobs: usize,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RecoveryRunOutput {
    pub job_id: String,
    pub summary: String,
    pub report_directory: PathBuf,
    pub sets: Vec<BeatmapSet>,
}

pub struct RecoveryQueueManager {
    downloader: BeatmapDownloader,
    handoff: Option<Arc<dyn ClientImportHandoff>>,
    concurrency: usize,
    jobs_directory: PathBuf,
}

impl RecoveryQueueManager {
    pub fn new(
        downloader: BeatmapDownloader,
        concurrency: usize,
        jobs_directory: Option<PathBuf>,
        handoff: Option<Arc<dyn ClientImportHandoff>>,
    ) -> Self {
        let default_jobs = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OsuLibraryRecovery")
            .join("jobs");
        Self {
            downloader,
            handoff,
            concurrency: concurrency.clamp(1, 6),
            jobs_directory: jobs_directory.unwrap_or(default_jobs),
        }
    }

    pub fn jobs_directory(&self) -> &Path {
        &self.jobs_directory
    }

    pub fn get_pending_job(&self) -> Result<Option<RecoveryJob>, String> {
        if !self.jobs_directory.exists() {
            return Ok(None);
        }
        RecoveryJobStore::new(&self.jobs_directory)?.load(None)
    }

    pub fn get_job_history(&self, limit: usize) -> Result<Vec<RecoveryJobSummary>, String> {
        if !self.jobs_directory.exists() {
            return Ok(Vec::new());
        }
        RecoveryJobStore::new(&self.jobs_directory)?.list_jobs(limit)
    }

    pub fn get_staging_size_bytes(&self) -> u64 {
        if !self.jobs_directory.exists() {
            return 0;
        }
        WalkDir::new(&self.jobs_directory)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_type().is_file()
                    && !e
                        .file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case("jobs.redb")
            })
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum()
    }

    pub fn cleanup_finished_staging(&self) -> Result<StagingCleanupResult, String> {
        if !self.jobs_directory.exists() {
            return Ok(StagingCleanupResult {
                removed_jobs: 0,
                freed_bytes: 0,
            });
        }
        let store = RecoveryJobStore::new(&self.jobs_directory)?;
        let finished_ids: HashSet<String> = store
            .list_jobs(1000)?
            .into_iter()
            .filter(|j| j.finished)
            .map(|j| j.id)
            .collect();
        let mut removed = 0usize;
        let mut freed = 0u64;
        for id in finished_ids {
            let job_dir = self.jobs_directory.join(&id);
            if !job_dir.is_dir() {
                continue;
            }
            let bytes: u64 = WalkDir::new(&job_dir)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_file())
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum();
            if std::fs::remove_dir_all(&job_dir).is_ok() {
                removed += 1;
                freed += bytes;
            }
        }
        Ok(StagingCleanupResult {
            removed_jobs: removed,
            freed_bytes: freed,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_recovery<F>(
        &self,
        selected_sets: Vec<BeatmapSet>,
        mode: OutputMode,
        destination_path: String,
        username: String,
        default_variant: DownloadVariant,
        target_client: TargetClient,
        client_storage_path: Option<String>,
        resume_job_id: Option<String>,
        concurrency_override: Option<usize>,
        on_progress: F,
        ct: CancellationToken,
    ) -> Result<RecoveryRunOutput, String>
    where
        F: Fn(QueueProgress) + Send + Sync + 'static,
    {
        if selected_sets.is_empty() {
            return Err("No beatmaps selected.".to_string());
        }
        if let Some(ref rid) = resume_job_id {
            if rid.len() != 64 || !rid.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("Invalid saved recovery job ID.".to_string());
            }
        }

        // Deduplicate by recovery key preserving order
        let mut seen = HashSet::new();
        let mut sets: Vec<BeatmapSet> = selected_sets
            .into_iter()
            .filter(|s| seen.insert(s.recovery_key()))
            .collect();

        // Collect all source paths for read-only boundary checks
        let mut source_paths: Vec<PathBuf> = Vec::new();
        for s in &sets {
            if let Some(ref dir) = s.local_source_directory {
                source_paths.push(PathBuf::from(dir));
            }
            if let Some(ref pkg) = s.local_package_path {
                if let Some(p) = Path::new(pkg).parent() {
                    source_paths.push(p.to_path_buf());
                }
            }
            for ev in &s.evidence {
                if ev.source_type == "osu-file" {
                    if let Some(p) = Path::new(&ev.source_reference).parent() {
                        source_paths.push(p.to_path_buf());
                    }
                }
            }
        }
        if let Some(ref storage) = client_storage_path {
            if !storage.trim().is_empty() {
                source_paths.push(PathBuf::from(storage));
            }
        }
        if let Some(lazer_dir) = LazerPathDetector::detect(None).data_directory {
            source_paths.push(lazer_dir);
        }

        RecoveryPaths::require_outside(&self.jobs_directory, &source_paths).map_err(|e| e.to_string())?;
        let dest_path_buf = if mode != OutputMode::AutoImport {
            if destination_path.trim().is_empty() {
                return Err("Choose a destination.".to_string());
            }
            let p = PathBuf::from(&destination_path);
            RecoveryPaths::require_outside(&p, &source_paths).map_err(|e| e.to_string())?;
            p
        } else {
            PathBuf::new()
        };

        let mut identity_items: Vec<(String, DownloadVariant)> = sets
            .iter()
            .map(|s| (s.recovery_key(), s.resolve_variant(default_variant)))
            .collect();
        identity_items.sort_by(|a, b| a.0.cmp(&b.0));
        let identity_json = serde_json::json!({
            "mode": mode,
            "destination": destination_path,
            "username": username,
            "client": target_client,
            "storage": client_storage_path,
            "items": identity_items,
        })
        .to_string();
        let job_id = resume_job_id.unwrap_or_else(|| hex::encode(Sha256::digest(identity_json.as_bytes())));

        let store = Arc::new(RecoveryJobStore::new(&self.jobs_directory)?);
        let job_dir = self.jobs_directory.join(&job_id);
        let staging = job_dir.join("beatmaps");
        RecoveryPaths::require_outside(&job_dir, &source_paths).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&staging).map_err(|e| format!("Cannot create staging directory: {e}"))?;

        let previous: HashMap<String, BeatmapSet> = store
            .load(Some(&job_id))?
            .map(|j| j.sets.into_iter().map(|s| (s.recovery_key(), s)).collect())
            .unwrap_or_default();

        for set in &mut sets {
            if let Some(old) = previous.get(&set.recovery_key()) {
                set.sha256_hash = old.sha256_hash.clone();
                set.file_size_bytes = old.file_size_bytes;
                set.recovery_status = if old.recovery_status == RecoveryItemStatus::SubmittedToClient {
                    RecoveryItemStatus::SubmittedToClient
                } else {
                    RecoveryItemStatus::Pending
                };
            } else {
                set.recovery_status = RecoveryItemStatus::Pending;
            }
            set.failure_reason = None;
        }

        let job = RecoveryJob {
            id: job_id.clone(),
            mode,
            destination: destination_path.clone(),
            username: username.clone(),
            variant: default_variant,
            client: target_client,
            source_path: client_storage_path.clone(),
            sets: sets.clone(),
        };
        store.save(&job, false)?;

        let report_dir = if matches!(mode, OutputMode::DownloadFolder | OutputMode::ManifestOnly) {
            dest_path_buf.clone()
        } else {
            job_dir.clone()
        };
        std::fs::create_dir_all(&report_dir).map_err(|e| format!("Cannot create report directory: {e}"))?;

        if mode == OutputMode::ManifestOnly {
            write_reports(&report_dir, &job_id, &sets, &username)?;
            store.complete(&job_id, true)?;
            let summary = format!(
                "Exported {} manifest entries. No downloads or imports requested.",
                sets.len()
            );
            on_progress(QueueProgress {
                completed_count: sets.len(),
                total_count: sets.len(),
                percentage: 100.0,
                current_item_title: String::new(),
                status_message: summary.clone(),
                bytes_per_second: 0.0,
                updated_set: None,
            });
            return Ok(RecoveryRunOutput {
                job_id,
                summary,
                report_directory: report_dir,
                sets,
            });
        }

        let handoff: Option<Arc<dyn ClientImportHandoff>> = if mode == OutputMode::AutoImport {
            if let Some(ref h) = self.handoff {
                Some(h.clone())
            } else {
                let storage_ref = client_storage_path.as_deref().map(Path::new);
                match target_client {
                    TargetClient::Stable => {
                        Some(Arc::new(StableImportHandoff::new(StablePathDetector::detect(storage_ref))))
                    }
                    TargetClient::Lazer => {
                        Some(Arc::new(LazerImportHandoff::new(LazerPathDetector::detect(storage_ref))))
                    }
                }
            }
        } else {
            None
        };

        let total_count = sets.len();
        let effective_concurrency = concurrency_override
            .map(|c| c.clamp(1, 6))
            .unwrap_or(self.concurrency);
        let semaphore = Arc::new(Semaphore::new(effective_concurrency));
        let completed = Arc::new(AtomicUsize::new(0));
        let active_progress = Arc::new(Mutex::new(HashMap::<String, f64>::new()));
        let active_speeds = Arc::new(Mutex::new(HashMap::<String, f64>::new()));
        let progress_cb = Arc::new(on_progress);
        let source_paths_arc = Arc::new(source_paths);

        let mut handles = Vec::with_capacity(total_count);
        for mut set in sets {
            let permit = semaphore.clone().acquire_owned().await.map_err(|_| "Worker pool closed.".to_string())?;
            let downloader = self.downloader.clone();
            let store_c = store.clone();
            let handoff_c = handoff.clone();
            let staging_c = staging.clone();
            let dest_c = dest_path_buf.clone();
            let sources_c = source_paths_arc.clone();
            let job_id_c = job_id.clone();
            let completed_c = completed.clone();
            let active_prog_c = active_progress.clone();
            let active_spd_c = active_speeds.clone();
            let cb_c = progress_cb.clone();
            let ct_c = ct.clone();

            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let key = set.recovery_key();
                let title = set.title.clone();
                let calc_pct = || -> f64 {
                    let done = completed_c.load(Ordering::Relaxed) as f64;
                    let inflight: f64 = active_prog_c.lock().unwrap().values().sum();
                    ((done + inflight) * 100.0 / total_count as f64).min(99.9)
                };
                let calc_speed = || -> f64 { active_spd_c.lock().unwrap().values().sum() };

                if ct_c.is_cancelled() {
                    set.recovery_status = RecoveryItemStatus::Cancelled;
                    set.failure_reason = Some("Cancelled; staged packages are retained for resume.".to_string());
                    let _ = store_c.save_item(&job_id_c, &set);
                    return set;
                }

                if mode == OutputMode::AutoImport && set.recovery_status == RecoveryItemStatus::SubmittedToClient {
                    let count = completed_c.fetch_add(1, Ordering::Relaxed) + 1;
                    cb_c(QueueProgress {
                        completed_count: count,
                        total_count,
                        percentage: 100.0 * count as f64 / total_count as f64,
                        current_item_title: title,
                        status_message: format!("Already submitted ({count}/{total_count})"),
                        bytes_per_second: calc_speed(),
                        updated_set: Some(set.clone()),
                    });
                    return set;
                }

                set.recovery_status = RecoveryItemStatus::Downloading;
                active_prog_c.lock().unwrap().insert(key.clone(), 0.0);
                active_spd_c.lock().unwrap().insert(key.clone(), 0.0);
                cb_c(QueueProgress {
                    completed_count: completed_c.load(Ordering::Relaxed),
                    total_count,
                    percentage: calc_pct(),
                    current_item_title: title.clone(),
                    status_message: format!("Recovering: {title}"),
                    bytes_per_second: calc_speed(),
                    updated_set: Some(set.clone()),
                });

                let requested_variant = set.resolve_variant(default_variant);
                let require_no_video = requested_variant == DownloadVariant::NoVideo;
                let expected_set_id = (set.set_id > 0).then_some(set.set_id);
                let package = staging_c.join(set.safe_package_file_name());

                let step_res: Result<(), (RecoveryItemStatus, String)> = async {
                    if let Err(e) = RecoveryPaths::require_outside(&package, &sources_c) {
                        return Err((RecoveryItemStatus::Failed, e.to_string()));
                    }

                    // 1. Reuse already-staged package if valid
                    let mut validation = None;
                    if package.is_file() {
                        let v = downloader
                            .validate_package(&package, expected_set_id, require_no_video, &ct_c)
                            .await
                            .map_err(|e| (if ct_c.is_cancelled() { RecoveryItemStatus::Cancelled } else { RecoveryItemStatus::Failed }, e))?;
                        let hash_ok = set.sha256_hash.as_deref().is_none_or(|h| v.sha256_hash.as_deref() == Some(h));
                        if v.is_valid && hash_ok {
                            validation = Some(v);
                        } else {
                            let quarantined = package.with_extension(format!("invalid-{}", Uuid::new_v4().simple()));
                            let _ = std::fs::rename(&package, quarantined);
                        }
                    }

                    // 2. Reuse verified output in DownloadFolder mode
                    if validation.is_none() && mode == OutputMode::DownloadFolder && set.sha256_hash.is_some() {
                        let saved_out = dest_c.join(set.safe_package_file_name());
                        if saved_out.is_file() {
                            if let Ok(saved) = downloader
                                .validate_package(&saved_out, expected_set_id, require_no_video, &ct_c)
                                .await
                            {
                                if saved.is_valid && saved.sha256_hash == set.sha256_hash {
                                    if std::fs::copy(&saved_out, &package).is_ok() {
                                        validation = Some(saved);
                                    }
                                }
                            }
                        }
                    }

                    // 3. Build locally (Full & No Video) or download from provider
                    if validation.is_none() {
                        if let Some(ref local_pkg) = set.local_package_path {
                            let lp = PathBuf::from(local_pkg);
                            let v = downloader
                                .validate_package(&lp, expected_set_id, require_no_video, &ct_c)
                                .await
                                .map_err(|e| (RecoveryItemStatus::Failed, e))?;
                            if v.is_valid {
                                std::fs::copy(&lp, &package)
                                    .map_err(|e| (RecoveryItemStatus::Failed, format!("Copy error: {e}")))?;
                            } else if require_no_video {
                                let full_v = downloader
                                    .validate_package(&lp, expected_set_id, false, &ct_c)
                                    .await
                                    .map_err(|e| (RecoveryItemStatus::Failed, e))?;
                                if !full_v.is_valid {
                                    return Err((
                                        RecoveryItemStatus::Failed,
                                        full_v.error_message.unwrap_or_else(|| "Invalid local package.".to_string()),
                                    ));
                                }
                                let pkg_c = package.clone();
                                let ct_b = ct_c.clone();
                                tokio::task::spawn_blocking(move || {
                                    LocalPackageBuilder::build_from_package(&lp, &pkg_c, expected_set_id, true, &ct_b)
                                })
                                .await
                                .map_err(|e| (RecoveryItemStatus::Failed, e.to_string()))?
                                .map_err(|e| (RecoveryItemStatus::Failed, e))?;
                            } else {
                                return Err((
                                    RecoveryItemStatus::Failed,
                                    v.error_message.unwrap_or_else(|| "Invalid local package.".to_string()),
                                ));
                            }
                        } else if set.local_source_directory.is_some() {
                            let set_clone = set.clone();
                            let pkg_c = package.clone();
                            let ct_b = ct_c.clone();
                            tokio::task::spawn_blocking(move || {
                                LocalPackageBuilder::build_from_folder(&set_clone, &pkg_c, require_no_video, &ct_b)
                            })
                            .await
                            .map_err(|e| (RecoveryItemStatus::Failed, e.to_string()))?
                            .map_err(|e| (RecoveryItemStatus::Failed, e))?;
                        } else {
                            let key_p = key.clone();
                            let title_p = title.clone();
                            let dl = downloader
                                .download_set(
                                    &set,
                                    &package,
                                    requested_variant,
                                    |update| {
                                        if let Some(pct) = update.percentage {
                                            active_prog_c
                                                .lock()
                                                .unwrap()
                                                .insert(key_p.clone(), (pct / 100.0).clamp(0.0, 0.99));
                                        }
                                        active_spd_c
                                            .lock()
                                            .unwrap()
                                            .insert(key_p.clone(), update.bytes_per_second);
                                        cb_c(QueueProgress {
                                            completed_count: completed_c.load(Ordering::Relaxed),
                                            total_count,
                                            percentage: calc_pct(),
                                            current_item_title: title_p.clone(),
                                            status_message: update.message,
                                            bytes_per_second: calc_speed(),
                                            updated_set: None,
                                        });
                                    },
                                    &ct_c,
                                )
                                .await
                                .map_err(|e| (if ct_c.is_cancelled() { RecoveryItemStatus::Cancelled } else { RecoveryItemStatus::Failed }, e))?;

                            if !dl.success {
                                let st = if dl.unavailable {
                                    RecoveryItemStatus::Unavailable
                                } else {
                                    RecoveryItemStatus::Failed
                                };
                                return Err((st, dl.error_message.unwrap_or_else(|| "Download failed.".to_string())));
                            }
                        }

                        validation = Some(
                            downloader
                                .validate_package(&package, expected_set_id, require_no_video, &ct_c)
                                .await
                                .map_err(|e| (RecoveryItemStatus::Failed, e))?,
                        );
                    }

                    let valid = validation.unwrap();
                    if !valid.is_valid {
                        return Err((
                            RecoveryItemStatus::Failed,
                            valid.error_message.unwrap_or_else(|| "Validation failed.".to_string()),
                        ));
                    }

                    set.sha256_hash = valid.sha256_hash.clone();
                    set.file_size_bytes = Some(valid.file_size_bytes);
                    set.recovery_status = RecoveryItemStatus::Staged;
                    let _ = store_c.save_item(&job_id_c, &set);

                    if mode == OutputMode::DownloadFolder {
                        let out_file = dest_c.join(set.safe_package_file_name());
                        RecoveryPaths::require_outside(&out_file, &sources_c)
                            .map_err(|e| (RecoveryItemStatus::Failed, e.to_string()))?;
                        if out_file.exists() {
                            let existing = downloader
                                .validate_package(&out_file, expected_set_id, false, &ct_c)
                                .await
                                .map_err(|e| (RecoveryItemStatus::Failed, e))?;
                            if !existing.is_valid || existing.sha256_hash != valid.sha256_hash {
                                return Err((
                                    RecoveryItemStatus::Failed,
                                    "Output file already exists with different contents; it has been preserved.".to_string(),
                                ));
                            }
                        } else {
                            std::fs::create_dir_all(&dest_c)
                                .map_err(|e| (RecoveryItemStatus::Failed, format!("Cannot create destination: {e}")))?;
                            std::fs::copy(&package, &out_file)
                                .map_err(|e| (RecoveryItemStatus::Failed, format!("Copy to output failed: {e}")))?;
                        }
                        set.recovery_status = RecoveryItemStatus::Completed;
                    } else if let Some(ref h) = handoff_c {
                        set.recovery_status = RecoveryItemStatus::Importing;
                        let _ = store_c.save_item(&job_id_c, &set);
                        let h_c = h.clone();
                        let pkg_c = package.clone();
                        let imp = tokio::task::spawn_blocking(move || h_c.handoff_osz(&pkg_c))
                            .await
                            .map_err(|e| (RecoveryItemStatus::Failed, e.to_string()))?;
                        if imp.success {
                            set.recovery_status = RecoveryItemStatus::SubmittedToClient;
                            set.failure_reason = None;
                        } else {
                            return Err((RecoveryItemStatus::Failed, imp.message));
                        }
                    }

                    Ok(())
                }
                .await;

                if let Err((status, reason)) = step_res {
                    set.recovery_status = status;
                    set.failure_reason = Some(if status == RecoveryItemStatus::Cancelled {
                        "Cancelled; staged packages are retained for resume.".to_string()
                    } else {
                        reason
                    });
                }

                active_prog_c.lock().unwrap().remove(&key);
                active_spd_c.lock().unwrap().remove(&key);
                let _ = store_c.save_item(&job_id_c, &set);
                let count = completed_c.fetch_add(1, Ordering::Relaxed) + 1;
                cb_c(QueueProgress {
                    completed_count: count,
                    total_count,
                    percentage: 100.0 * count as f64 / total_count as f64,
                    current_item_title: title,
                    status_message: format!("Processed {count}/{total_count}"),
                    bytes_per_second: calc_speed(),
                    updated_set: Some(set.clone()),
                });
                set
            }));
        }

        let mut final_sets = Vec::with_capacity(total_count);
        for h in handles {
            match h.await {
                Ok(s) => final_sets.push(s),
                Err(e) => return Err(format!("Worker panicked: {e}")),
            }
        }

        if mode == OutputMode::ZipBundle && !ct.is_cancelled() {
            let packages: Vec<(BeatmapSet, PathBuf)> = final_sets
                .iter()
                .filter(|s| s.recovery_status == RecoveryItemStatus::Staged)
                .map(|s| (s.clone(), staging.join(s.safe_package_file_name())))
                .collect();
            for s in &mut final_sets {
                if s.recovery_status == RecoveryItemStatus::Staged {
                    s.recovery_status = RecoveryItemStatus::Completed;
                }
            }
            let dest_clone = dest_path_buf.clone();
            let user_clone = username.clone();
            let sets_clone = final_sets.clone();
            let zip_res = tokio::task::spawn_blocking(move || {
                ZipBundleGenerator::build_bundle(&dest_clone, &user_clone, &packages, &sets_clone)
            })
            .await
            .map_err(|e| format!("Bundle task failed: {e}"))?;

            if let Err(e) = zip_res {
                for s in &mut final_sets {
                    if s.recovery_status == RecoveryItemStatus::Completed {
                        s.recovery_status = RecoveryItemStatus::Staged;
                    }
                    let _ = store.save_item(&job_id, s);
                }
                return Err(e);
            }
            for s in &final_sets {
                let _ = store.save_item(&job_id, s);
            }
        }

        write_reports(&report_dir, &job_id, &final_sets, &username)?;
        let all_done = final_sets.iter().all(|s| {
            matches!(
                s.recovery_status,
                RecoveryItemStatus::Completed
                    | RecoveryItemStatus::SubmittedToClient
                    | RecoveryItemStatus::ImportVerified
                    | RecoveryItemStatus::Unavailable
            )
        });
        store.complete(&job_id, all_done)?;

        let cnt = |st: RecoveryItemStatus| final_sets.iter().filter(|s| s.recovery_status == st).count();
        let summary = format!(
            "Packages saved: {}; submitted (not verified): {}; failed: {}; unavailable: {}; cancelled: {}. Reports: {}",
            cnt(RecoveryItemStatus::Completed),
            cnt(RecoveryItemStatus::SubmittedToClient),
            cnt(RecoveryItemStatus::Failed),
            cnt(RecoveryItemStatus::Unavailable),
            cnt(RecoveryItemStatus::Cancelled),
            report_dir.display()
        );

        progress_cb(QueueProgress {
            completed_count: completed.load(Ordering::Relaxed),
            total_count,
            percentage: if ct.is_cancelled() {
                100.0 * completed.load(Ordering::Relaxed) as f64 / total_count as f64
            } else {
                100.0
            },
            current_item_title: String::new(),
            status_message: summary.clone(),
            bytes_per_second: 0.0,
            updated_set: None,
        });

        Ok(RecoveryRunOutput {
            job_id,
            summary,
            report_directory: report_dir,
            sets: final_sets,
        })
    }
}

fn write_reports(
    directory: &Path,
    job_id: &str,
    sets: &[BeatmapSet],
    username: &str,
) -> Result<(), String> {
    let prefix = format!("recovery_{}", &job_id[..job_id.len().min(12)]);
    let sha_lines = sets
        .iter()
        .filter_map(|s| {
            s.sha256_hash
                .as_deref()
                .map(|h| format!("{h}  {}", s.safe_package_file_name()))
        })
        .collect::<Vec<_>>()
        .join("\n");

    let outputs = [
        (format!("{prefix}.json"), ManifestGenerator::generate_json_manifest(sets, username)),
        (format!("{prefix}.csv"), ManifestGenerator::generate_csv_manifest(sets)),
        (format!("{prefix}.txt"), ManifestGenerator::generate_report(sets, username)),
        (format!("{prefix}.sha256"), sha_lines),
    ];

    for (name, content) in outputs {
        let path = directory.join(&name);
        let temp = directory.join(format!("{name}.{}.tmp", Uuid::new_v4().simple()));
        std::fs::write(&temp, content).map_err(|e| format!("Report write failed: {e}"))?;
        if let Err(e) = std::fs::rename(&temp, &path) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("Report finalize failed: {e}"));
        }
    }
    Ok(())
}
