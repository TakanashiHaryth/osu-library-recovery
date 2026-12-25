#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod settings;
mod thumbnails;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use eframe::egui;
use egui::{Color32, CornerRadius, FontId, RichText, Stroke, Vec2};
use recovery_core::{
    apply_filter, apply_sort, deduplicate, BeatmapDifficulty, BeatmapMetadata, BeatmapSet,
    BeatmapSortMode, DownloadVariant, EvidenceLevel, EvidenceRecord, FilterCriteria,
    LibraryFilterMode, LocalFileState, OutputMode, RecoveryItemStatus, RecoveryPaths, Ruleset,
    TargetClient,
};
use recovery_downloads::{
    format_speed, ArchiveValidator, BeatmapDownloadProvider, BeatmapDownloader,
    CustomUrlDownloadProvider, MinoDownloadProvider, QueueProgress, RecoveryJob,
    RecoveryQueueManager,
};
use recovery_import::{verify_submitted_sets, LazerPathDetector, StablePathDetector};
use recovery_local::{
    scan_installed_library, scan_logs, scan_manifest_json, scan_replays, scan_stable_library,
    OsuStorageLocator,
};
use recovery_osu_api::OsuApiClient;
use recovery_packaging::ManifestGenerator;
use tokio_util::sync::CancellationToken;

use settings::{WorkspaceSettings, WorkspaceSettingsStore};
use thumbnails::ThumbnailManager;

// Dark rose-pink theme palette (matching the Avalonia design)
const BG_DARK: Color32 = Color32::from_rgb(0x0C, 0x0E, 0x14);
const SIDEBAR_BG: Color32 = Color32::from_rgb(0x11, 0x14, 0x1D);
const SURFACE: Color32 = Color32::from_rgb(0x15, 0x19, 0x23);
const INPUT_BG: Color32 = Color32::from_rgb(0x10, 0x14, 0x1D);
const STROKE_COL: Color32 = Color32::from_rgb(0x29, 0x2F, 0x3D);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xFA);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xAB, 0xB3, 0xC5);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x92, 0x9B, 0xAF);
const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x80, 0xB3);
const ACCENT_SOFT: Color32 = Color32::from_rgb(0x35, 0x20, 0x32);
const SUCCESS: Color32 = Color32::from_rgb(0x7B, 0xDF, 0xC0);
const WARNING: Color32 = Color32::from_rgb(0xEF, 0xD1, 0x97);
const DANGER_BG: Color32 = Color32::from_rgb(0x43, 0x23, 0x32);
const DANGER_FG: Color32 = Color32::from_rgb(0xFF, 0xB3, 0xC8);
const ROW_SELECTED: Color32 = Color32::from_rgb(0x24, 0x1D, 0x2C);

const ICON_PNG: &[u8] = include_bytes!("../../../assets/OsuRecoverLibrary.png");

enum AppEvent {
    Status(String),
    LocalScanProgress(String),
    DiscoverDone(Result<(Vec<BeatmapSet>, String), String>),
    LocalScanDone(Result<(Vec<BeatmapSet>, usize, usize), String>),
    ArtefactsDone(Result<(Vec<BeatmapSet>, String), String>),
    RecoveryProgress(QueueProgress),
    RecoveryDone(Result<(String, PathBuf, Vec<BeatmapSet>), String>),
    VerifyImportsDone(Result<(Vec<BeatmapSet>, String), String>),
}

struct RecoveryApp {
    rt: tokio::runtime::Runtime,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    settings_store: WorkspaceSettingsStore,
    thumbnails: ThumbnailManager,
    logo_texture: Option<egui::TextureHandle>,

    // Account & API
    username: String,
    client_id: String,
    client_secret: String,

    // Target game & local storage
    target_client: TargetClient,
    osu_storage_path: String,
    local_scan_status: String,
    has_compared_library: bool,

    // Download settings
    selected_provider_index: usize, // 0=Mino, 1=Custom HTTPS mirror
    custom_mirror_url: String,
    custom_mirror_novideo_url: String,
    max_concurrent_downloads: usize,

    // Filters & sorting
    search_text: String,
    selected_ruleset_index: usize, // 0=All, 1=osu!, 2=Taiko, 3=Catch, 4=Mania
    selected_status: String,
    min_play_count: i64,
    library_filter_index: usize,  // 0=All, 1=Already in osu!, 2=Not yet in osu!
    recovery_filter_index: usize, // 0=All, 1=Recovered, 2=Failed/unavailable
    sort_index: usize,
    show_more_filters: bool,

    // Output settings
    output_mode: OutputMode,
    destination_path: String,
    global_variant: DownloadVariant,

    // Data & display
    raw_sets: Vec<BeatmapSet>,
    displayed_indices: Vec<usize>,
    staging_bytes: u64,
    last_report_dir: Option<PathBuf>,

    // Activity state
    is_discovering: bool,
    is_scanning: bool,
    is_recovering: bool,
    status_message: String,
    recovery_progress: f64,
    recovery_progress_text: String,
    recovery_speed_display: String,
    op_cancel: Option<CancellationToken>,
    recovery_cancel: Option<CancellationToken>,
}

impl RecoveryApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_visuals(&cc.egui_ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (tx, rx) = mpsc::channel();
        let settings_store = WorkspaceSettingsStore::default_store();

        let logo_texture = image::load_from_memory(ICON_PNG).ok().map(|img| {
            let rgba = img.resize(96, 96, image::imageops::FilterType::Lanczos3).to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            cc.egui_ctx.load_texture(
                "app_logo",
                egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        });

        let default_lazer = OsuStorageLocator::try_find_lazer_storage_directory()
            .unwrap_or_else(OsuStorageLocator::default_lazer_directory)
            .to_string_lossy()
            .to_string();

        let mut app = Self {
            rt,
            tx,
            rx,
            settings_store,
            thumbnails: ThumbnailManager::new(),
            logo_texture,
            username: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            target_client: TargetClient::Lazer,
            osu_storage_path: default_lazer,
            local_scan_status: "Not scanned yet".to_string(),
            has_compared_library: false,
            selected_provider_index: 0,
            custom_mirror_url: String::new(),
            custom_mirror_novideo_url: String::new(),
            max_concurrent_downloads: 3,
            search_text: String::new(),
            selected_ruleset_index: 0,
            selected_status: "All".to_string(),
            min_play_count: 0,
            library_filter_index: 0,
            recovery_filter_index: 0,
            sort_index: 0,
            show_more_filters: false,
            output_mode: OutputMode::DownloadFolder,
            destination_path: default_destination_path(OutputMode::DownloadFolder),
            global_variant: DownloadVariant::Full,
            raw_sets: Vec::new(),
            displayed_indices: Vec::new(),
            staging_bytes: 0,
            last_report_dir: None,
            is_discovering: false,
            is_scanning: false,
            is_recovering: false,
            status_message: "Ready. Enter an account username and click Discover.".to_string(),
            recovery_progress: 0.0,
            recovery_progress_text: "Ready for recovery.".to_string(),
            recovery_speed_display: String::new(),
            op_cancel: None,
            recovery_cancel: None,
        };

        app.load_settings();
        app.refresh_staging_size();
        app
    }

    fn load_settings(&mut self) {
        if let Some(s) = self.settings_store.load() {
            self.target_client = if s.target_client_index == 1 {
                TargetClient::Stable
            } else {
                TargetClient::Lazer
            };
            if !s.osu_storage_path.trim().is_empty() {
                self.osu_storage_path = s.osu_storage_path;
            }
            self.output_mode = match s.output_mode_index {
                1 => OutputMode::ZipBundle,
                2 => OutputMode::AutoImport,
                3 => OutputMode::ManifestOnly,
                _ => OutputMode::DownloadFolder,
            };
            if !s.destination_path.trim().is_empty() && self.output_mode != OutputMode::AutoImport {
                self.destination_path = s.destination_path;
            } else {
                self.destination_path = default_destination_path(self.output_mode);
            }
            self.global_variant = if s.global_variant_index == 1 {
                DownloadVariant::NoVideo
            } else {
                DownloadVariant::Full
            };
            self.selected_provider_index = s.selected_provider_index.min(1);
            self.custom_mirror_url = s.custom_mirror_url_template;
            self.custom_mirror_novideo_url = s.custom_mirror_no_video_template;
            self.max_concurrent_downloads = s.max_concurrent_downloads.clamp(1, 6);
            self.username = s.last_username;
        }
    }

    fn save_settings(&self) {
        let mode_idx = match self.output_mode {
            OutputMode::DownloadFolder => 0,
            OutputMode::ZipBundle => 1,
            OutputMode::AutoImport => 2,
            OutputMode::ManifestOnly => 3,
        };
        self.settings_store.save(&WorkspaceSettings {
            target_client_index: usize::from(self.target_client == TargetClient::Stable),
            osu_storage_path: self.osu_storage_path.clone(),
            output_mode_index: mode_idx,
            destination_path: if self.output_mode == OutputMode::AutoImport {
                String::new()
            } else {
                self.destination_path.clone()
            },
            global_variant_index: usize::from(self.global_variant == DownloadVariant::NoVideo),
            selected_provider_index: self.selected_provider_index,
            custom_mirror_url_template: self.custom_mirror_url.clone(),
            custom_mirror_no_video_template: self.custom_mirror_novideo_url.clone(),
            max_concurrent_downloads: self.max_concurrent_downloads.clamp(1, 6),
            last_username: self.username.clone(),
        });
    }

    fn can_edit(&self) -> bool {
        !self.is_discovering && !self.is_scanning && !self.is_recovering
    }

    fn is_activity_running(&self) -> bool {
        self.is_discovering || self.is_scanning
    }

    fn needs_game_file_check(&self) -> bool {
        !self.has_compared_library && matches!(self.library_filter_index, 1 | 2)
    }

    fn selected_count(&self) -> usize {
        self.raw_sets.iter().filter(|s| s.is_selected).count()
    }

    fn game_files_count(&self) -> usize {
        self.raw_sets.iter().filter(|s| s.has_game_files).count()
    }

    fn can_start_recovery(&self) -> bool {
        self.can_edit() && self.selected_count() > 0 && !self.needs_game_file_check()
    }

    fn refresh_staging_size(&mut self) {
        if let Ok(dl) = BeatmapDownloader::new() {
            let mgr = RecoveryQueueManager::new(dl, self.max_concurrent_downloads, None, None);
            self.staging_bytes = mgr.get_staging_size_bytes();
        }
    }

    fn rebuild_display_indices(&mut self) {
        if self.needs_game_file_check() {
            self.displayed_indices.clear();
            return;
        }
        let ruleset = match self.selected_ruleset_index {
            1 => Some(Ruleset::Osu),
            2 => Some(Ruleset::Taiko),
            3 => Some(Ruleset::Catch),
            4 => Some(Ruleset::Mania),
            _ => None,
        };
        let lib_filter = match self.library_filter_index {
            1 => LibraryFilterMode::GameFilesFound,
            2 => LibraryFilterMode::NotInGame,
            _ => LibraryFilterMode::All,
        };
        let criteria = FilterCriteria {
            search_text: Some(self.search_text.clone()),
            selected_ruleset: ruleset,
            status: Some(self.selected_status.clone()),
            min_play_count: (self.min_play_count > 0).then_some(self.min_play_count),
            library_filter: lib_filter,
            ..Default::default()
        };
        let filtered = apply_filter(&self.raw_sets, &criteria);
        let rec_filter = match self.recovery_filter_index {
            1 => LibraryFilterMode::Recovered,
            2 => LibraryFilterMode::Failed,
            _ => LibraryFilterMode::All,
        };
        let filtered = apply_filter(
            &filtered,
            &FilterCriteria {
                library_filter: rec_filter,
                ..Default::default()
            },
        );
        let sort_mode = match self.sort_index {
            1 => BeatmapSortMode::LocalAddedOldest,
            2 => BeatmapSortMode::LocalAddedNewest,
            3 => BeatmapSortMode::MostPlayed,
            4 => BeatmapSortMode::Title,
            _ => BeatmapSortMode::Default,
        };
        let sorted = apply_sort(filtered, sort_mode);

        let key_to_idx: HashMap<String, usize> = self
            .raw_sets
            .iter()
            .enumerate()
            .map(|(i, s)| (s.recovery_key(), i))
            .collect();
        self.displayed_indices = sorted
            .iter()
            .filter_map(|s| key_to_idx.get(&s.recovery_key()).copied())
            .collect();

        if self.library_filter_index > 0 || self.recovery_filter_index > 0 {
            let visible: HashSet<usize> = self.displayed_indices.iter().copied().collect();
            for (idx, set) in self.raw_sets.iter_mut().enumerate() {
                if !visible.contains(&idx) {
                    set.is_selected = false;
                }
            }
        }
    }

    fn build_downloader(&self) -> Result<BeatmapDownloader, String> {
        let http = reqwest::Client::builder()
            .user_agent("BeatmapLibraryRecovery/3.0")
            .connect_timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        let mut providers: Vec<Arc<dyn BeatmapDownloadProvider>> = Vec::new();
        if self.selected_provider_index == 1 {
            let nv = if self.custom_mirror_novideo_url.trim().is_empty() {
                None
            } else {
                Some(self.custom_mirror_novideo_url.as_str())
            };
            let custom = CustomUrlDownloadProvider::new(&self.custom_mirror_url, nv, None)?;
            providers.push(Arc::new(custom));
        }
        providers.push(Arc::new(MinoDownloadProvider));
        Ok(BeatmapDownloader::with_providers(http, providers))
    }

    fn start_discover(&mut self, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        if self.username.trim().is_empty() {
            self.status_message = "Please enter an osu! username or user ID.".to_string();
            return;
        }
        self.is_discovering = true;
        self.status_message = "Starting discovery...".to_string();
        let ct = CancellationToken::new();
        self.op_cancel = Some(ct.clone());

        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let username = self.username.clone();
        let cid = self.client_id.trim().parse::<i32>().ok();
        let secret = self.client_secret.clone();
        let rulesets = match self.selected_ruleset_index {
            1 => vec![Ruleset::Osu],
            2 => vec![Ruleset::Taiko],
            3 => vec![Ruleset::Catch],
            4 => vec![Ruleset::Mania],
            _ => vec![Ruleset::Osu, Ruleset::Taiko, Ruleset::Catch, Ruleset::Mania],
        };

        self.rt.spawn(async move {
            let res = async {
                let client = OsuApiClient::new().map_err(|e| e.to_string())?;
                if let (Some(id), false) = (cid, secret.trim().is_empty()) {
                    let _ = tx.send(AppEvent::Status("Authenticating with osu! API v2...".to_string()));
                    ctx_c.request_repaint();
                    if let Ok(false) = client.authenticate(id, &secret, &ct).await {
                        let _ = tx.send(AppEvent::Status(
                            "Failed to authenticate with osu! API v2. Falling back to public web resolution...".to_string(),
                        ));
                        ctx_c.request_repaint();
                    }
                }
                let tx_p = tx.clone();
                let ctx_p = ctx_c.clone();
                let disc = client
                    .discover_player_library(
                        &username,
                        &rulesets,
                        move |msg| {
                            let _ = tx_p.send(AppEvent::Status(msg));
                            ctx_p.request_repaint();
                        },
                        &ct,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((disc.sets, disc.notice))
            }
            .await;
            let _ = tx.send(AppEvent::DiscoverDone(res));
            ctx_c.request_repaint();
        });
    }

    fn start_local_scan(&mut self, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        self.has_compared_library = false;
        for s in &mut self.raw_sets {
            s.has_game_files = false;
        }
        self.rebuild_display_indices();

        let storage = PathBuf::from(&self.osu_storage_path);
        if self.osu_storage_path.trim().is_empty() || !storage.is_dir() {
            self.local_scan_status = "Directory not found. Please verify the storage folder path.".to_string();
            self.status_message = self.local_scan_status.clone();
            return;
        }

        self.is_scanning = true;
        let client_name = if self.target_client == TargetClient::Stable {
            "osu! (Stable)"
        } else {
            "osu!lazer"
        };
        self.local_scan_status = format!("Scanning local {client_name} library (read-only)...");
        self.status_message = self.local_scan_status.clone();

        let ct = CancellationToken::new();
        self.op_cancel = Some(ct.clone());
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let is_stable = self.target_client == TargetClient::Stable;
        let existing_catalog: Vec<BeatmapSet> = self.raw_sets.clone();

        self.rt.spawn(async move {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let ct_scan = ct.clone();
            let scan_res = tokio::task::spawn_blocking(move || {
                let progress = move |msg: String| {
                    let _ = tx_p.send(AppEvent::LocalScanProgress(msg));
                    ctx_p.request_repaint();
                };
                if is_stable {
                    scan_stable_library(&storage, progress, &ct_scan)
                } else {
                    scan_installed_library(&storage, progress, &ct_scan)
                }
            })
            .await
            .map_err(|e| format!("Scan task error: {e}"))
            .and_then(|r| r);

            let final_res = match scan_res {
                Ok(mut scan) => {
                    // Match legacy ID-less game files to catalog candidates via official checksums
                    if let Ok(dl) = BeatmapDownloader::new() {
                        for local in scan
                            .recovery_candidates
                            .iter_mut()
                            .filter(|s| s.has_game_files && s.set_id <= 0 && s.beatmap_checksum.is_some())
                        {
                            if ct.is_cancelled() {
                                break;
                            }
                            let l_title = local.title.trim().to_ascii_lowercase();
                            let l_artist = local.artist.trim().to_ascii_lowercase();
                            let l_hash = local.beatmap_checksum.as_deref().unwrap_or_default().to_ascii_lowercase();
                            for cand in existing_catalog.iter().filter(|c| {
                                c.set_id > 0
                                    && !c.title.trim().is_empty()
                                    && !c.artist.trim().is_empty()
                                    && c.title.trim().to_ascii_lowercase() == l_title
                                    && c.artist.trim().to_ascii_lowercase() == l_artist
                            }) {
                                let _ = tx.send(AppEvent::LocalScanProgress(format!(
                                    "Checking legacy beatmap checksum: {}",
                                    cand.title
                                )));
                                ctx_c.request_repaint();
                                match dl.get_official_beatmap_checksums(cand.set_id, &ct).await {
                                    Ok(checksums) if checksums.contains(&l_hash) => {
                                        local.set_id = cand.set_id;
                                        break;
                                    }
                                    Ok(_) => {}
                                    Err(e) => scan.warnings.push(format!("Legacy set {}: {e}", cand.set_id)),
                                }
                            }
                        }
                    }
                    let found_count = scan
                        .recovery_candidates
                        .iter()
                        .filter(|s| s.has_game_files)
                        .map(|s| s.recovery_key())
                        .collect::<HashSet<_>>()
                        .len();
                    let warn_count = scan.warnings.len();
                    Ok((scan.recovery_candidates, found_count, warn_count))
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(AppEvent::LocalScanDone(final_res));
            ctx_c.request_repaint();
        });
    }

    fn start_log_scan(&mut self, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        let logs_dir = PathBuf::from(&self.osu_storage_path).join("logs");
        if !logs_dir.is_dir() {
            self.local_scan_status = "Logs directory not found inside the selected storage path.".to_string();
            self.status_message = self.local_scan_status.clone();
            return;
        }
        self.is_scanning = true;
        self.local_scan_status = "Scanning logs & artefacts...".to_string();
        self.status_message = self.local_scan_status.clone();
        let ct = CancellationToken::new();
        self.op_cancel = Some(ct.clone());
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();

        self.rt.spawn(async move {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = tokio::task::spawn_blocking(move || {
                scan_logs(
                    &logs_dir,
                    move |msg| {
                        let _ = tx_p.send(AppEvent::LocalScanProgress(msg));
                        ctx_p.request_repaint();
                    },
                    &ct,
                )
            })
            .await
            .map_err(|e| format!("Log scan failed: {e}"))
            .and_then(|r| r)
            .map(|sets| {
                let msg = format!("Artefacts scan: merged {} sets from logs.", sets.len());
                (sets, msg)
            });
            let _ = tx.send(AppEvent::ArtefactsDone(res));
            ctx_c.request_repaint();
        });
    }

    fn import_artefacts(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if !self.can_edit() || paths.is_empty() {
            return;
        }
        self.is_scanning = true;
        self.local_scan_status = "Importing local recovery files...".to_string();
        self.status_message = self.local_scan_status.clone();
        let ct = CancellationToken::new();
        self.op_cancel = Some(ct.clone());
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let cid = self.client_id.trim().parse::<i32>().ok();
        let secret = self.client_secret.clone();

        self.rt.spawn(async move {
            let mut candidates: Vec<BeatmapSet> = Vec::new();
            let mut errors: Vec<String> = Vec::new();
            let api = OsuApiClient::new().ok();
            let has_osr = paths.iter().any(|p| {
                p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("osr"))
            });
            if has_osr {
                if let (Some(client), Some(id), false) = (&api, cid, secret.trim().is_empty()) {
                    let _ = client.authenticate(id, &secret, &ct).await;
                }
            }

            for path in paths {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let fname = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                match ext.as_str() {
                    "json" => match scan_manifest_json(&path) {
                        Ok(sets) => candidates.extend(sets),
                        Err(e) => errors.push(format!("{fname}: {e}")),
                    },
                    "log" => match scan_logs(&path, |_| {}, &ct) {
                        Ok(sets) => candidates.extend(sets),
                        Err(e) => errors.push(format!("{fname}: {e}")),
                    },
                    "osr" => match scan_replays(&path, &ct) {
                        Ok(replays) => {
                            for rep in replays {
                                let hash = rep.md5_hash.clone().unwrap_or_default();
                                let mut resolved = None;
                                if let Some(ref client) = api {
                                    if let Ok(found) = client.lookup_beatmap_by_checksum(&hash, &ct).await {
                                        resolved = found;
                                    }
                                }
                                let mut set = resolved.unwrap_or_else(|| BeatmapSet {
                                    local_id: hash.clone(),
                                    beatmap_checksum: Some(hash),
                                    title: rep.title.clone(),
                                    artist: rep.artist.clone(),
                                    status: "unresolved".to_string(),
                                    local_issue: Some(
                                        "Replay hash is unresolved. API credentials can enable lookup.".to_string(),
                                    ),
                                    ..Default::default()
                                });
                                set.evidence.push(EvidenceRecord {
                                    level: EvidenceLevel::ProbableLocal,
                                    source_type: "replay".to_string(),
                                    source_reference: path.to_string_lossy().to_string(),
                                    play_count: None,
                                    discovered_at: chrono::Utc::now(),
                                });
                                candidates.push(set);
                            }
                        }
                        Err(e) => errors.push(format!("{fname}: {e}")),
                    },
                    "osz" => {
                        let val = ArchiveValidator::validate_osz(&path, None, false, None);
                        if !val.is_valid {
                            errors.push(format!(
                                "{fname}: {}",
                                val.error_message.unwrap_or_else(|| "Invalid .osz".to_string())
                            ));
                        } else if let Ok(f) = std::fs::File::open(&path) {
                            if let Ok(mut zip) = zip::ZipArchive::new(f) {
                                for i in 0..zip.len() {
                                    if let Ok(mut entry) = zip.by_index(i) {
                                        if entry.name().to_ascii_lowercase().ends_with(".osu") {
                                            let mut text = String::new();
                                            if std::io::Read::read_to_string(&mut entry, &mut text).is_ok() {
                                                if let Ok(meta) = BeatmapMetadata::parse(&text) {
                                                    candidates.push(BeatmapSet {
                                                        set_id: meta.set_id.max(0),
                                                        local_id: val.sha256_hash.clone().unwrap_or_default(),
                                                        title: meta.title,
                                                        artist: meta.artist,
                                                        mapper: meta.mapper,
                                                        status: "local".to_string(),
                                                        local_package_path: Some(path.to_string_lossy().to_string()),
                                                        local_state: LocalFileState::PackageAvailable,
                                                        difficulties: vec![BeatmapDifficulty {
                                                            beatmap_id: meta.beatmap_id,
                                                            version: meta.version,
                                                            star_rating: 0.0,
                                                            ruleset_id: meta.ruleset_id,
                                                        }],
                                                        evidence: vec![EvidenceRecord {
                                                            level: EvidenceLevel::ConfirmedLocal,
                                                            source_type: "osz-file".to_string(),
                                                            source_reference: path.to_string_lossy().to_string(),
                                                            play_count: None,
                                                            discovered_at: chrono::Utc::now(),
                                                        }],
                                                        ..Default::default()
                                                    });
                                                }
                                            }
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            let summary = if errors.is_empty() {
                format!("Merged {} artefact candidates. Import is not verified.", candidates.len())
            } else {
                format!("Merged {} artefact candidates. {}", candidates.len(), errors.join("; "))
            };
            let _ = tx.send(AppEvent::ArtefactsDone(Ok((candidates, summary))));
            ctx_c.request_repaint();
        });
    }

    fn start_recovery(&mut self, resume_job_id: Option<String>, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        if self.needs_game_file_check() {
            self.status_message = "Click Refresh library before recovering this filtered selection.".to_string();
            return;
        }
        let selected: Vec<BeatmapSet> = self
            .raw_sets
            .iter()
            .filter(|s| s.is_selected)
            .cloned()
            .collect();
        if selected.is_empty() {
            self.status_message = "No beatmaps selected. Please select at least one set.".to_string();
            return;
        }

        if self.output_mode != OutputMode::AutoImport && self.destination_path.trim().is_empty() {
            self.status_message = "Please specify a destination folder or file path.".to_string();
            return;
        }

        // Pre-flight check for Auto-Import target before downloading
        if self.output_mode == OutputMode::AutoImport {
            if let Some(issue) = validate_auto_import_target(self.target_client, &self.osu_storage_path) {
                self.status_message = issue;
                return;
            }
        }

        let downloader = match self.build_downloader() {
            Ok(d) => d,
            Err(e) => {
                self.status_message = format!("Download mirror configuration error: {e}");
                return;
            }
        };

        self.is_recovering = true;
        self.recovery_progress = 0.0;
        self.recovery_speed_display.clear();
        self.recovery_progress_text = format!("Starting recovery for {} sets...", selected.len());
        self.status_message = self.recovery_progress_text.clone();

        let ct = CancellationToken::new();
        self.recovery_cancel = Some(ct.clone());

        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let mode = self.output_mode;
        let dest = self.destination_path.clone();
        let username = self.username.clone();
        let variant = self.global_variant;
        let target_client = self.target_client;
        let storage = (!self.osu_storage_path.trim().is_empty()).then(|| self.osu_storage_path.clone());
        let concurrency = self.max_concurrent_downloads.clamp(1, 6);

        self.rt.spawn(async move {
            let mgr = RecoveryQueueManager::new(downloader, concurrency, None, None);
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = mgr
                .run_recovery(
                    selected,
                    mode,
                    dest,
                    username,
                    variant,
                    target_client,
                    storage,
                    resume_job_id,
                    Some(concurrency),
                    move |prog| {
                        let _ = tx_p.send(AppEvent::RecoveryProgress(prog));
                        ctx_p.request_repaint();
                    },
                    ct,
                )
                .await
                .map(|out| (out.summary, out.report_directory, out.sets));

            let _ = tx.send(AppEvent::RecoveryDone(res));
            ctx_c.request_repaint();
        });
    }

    fn resume_last_job(&mut self, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        let Ok(dl) = BeatmapDownloader::new() else {
            return;
        };
        let mgr = RecoveryQueueManager::new(dl, self.max_concurrent_downloads, None, None);
        match mgr.get_pending_job() {
            Ok(Some(job)) => self.apply_and_resume_job(job, ctx),
            Ok(None) => self.status_message = "No unfinished recovery job found.".to_string(),
            Err(e) => self.status_message = format!("Could not load saved job: {e}"),
        }
    }

    fn apply_and_resume_job(&mut self, mut job: RecoveryJob, ctx: &egui::Context) {
        self.library_filter_index = 0;
        self.recovery_filter_index = 0;
        self.has_compared_library = false;
        self.target_client = job.client;
        self.output_mode = job.mode;
        self.username = job.username;
        self.osu_storage_path = job.source_path.unwrap_or_default();
        self.destination_path = job.destination;
        self.global_variant = job.variant;
        for s in &mut job.sets {
            s.is_selected = true;
        }
        self.raw_sets = job.sets;
        self.rebuild_display_indices();
        self.start_recovery(Some(job.id), ctx);
    }

    fn start_verify_imports(&mut self, ctx: &egui::Context) {
        if !self.can_edit() {
            return;
        }
        self.is_scanning = true;
        self.status_message = "Verifying submitted imports (read-only)...".to_string();
        let ct = CancellationToken::new();
        self.op_cancel = Some(ct.clone());
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let mut sets_clone = self.raw_sets.clone();
        let client = self.target_client;
        let storage = PathBuf::from(&self.osu_storage_path);

        self.rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                let summary = verify_submitted_sets(&mut sets_clone, client, Some(&storage), &ct)?;
                Ok::<_, String>((sets_clone, summary.details))
            })
            .await
            .map_err(|e| format!("Verification task failed: {e}"))
            .and_then(|r| r);
            let _ = tx.send(AppEvent::VerifyImportsDone(res));
            ctx_c.request_repaint();
        });
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        self.thumbnails.poll(ctx);
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::Status(msg) => self.status_message = msg,
                AppEvent::LocalScanProgress(msg) => {
                    self.local_scan_status = msg.clone();
                    self.status_message = msg;
                }
                AppEvent::DiscoverDone(res) => {
                    self.is_discovering = false;
                    self.op_cancel = None;
                    match res {
                        Ok((online, notice)) => {
                            let count = online.len();
                            let combined = self.raw_sets.iter().cloned().chain(online);
                            self.raw_sets = deduplicate(combined);
                            self.rebuild_display_indices();
                            self.status_message = format!(
                                "Found {count} online candidates; this is not a complete inventory of your original library. {notice}"
                            );
                        }
                        Err(e) => self.status_message = format!("Discovery: {e}"),
                    }
                }
                AppEvent::LocalScanDone(res) => {
                    self.is_scanning = false;
                    self.op_cancel = None;
                    match res {
                        Ok((candidates, found, warnings)) => {
                            let combined = self.raw_sets.iter().cloned().chain(candidates);
                            self.raw_sets = deduplicate(combined);
                            self.has_compared_library = true;
                            self.rebuild_display_indices();
                            self.local_scan_status = format!(
                                "Scan complete. Sets found: {found}. Warnings: {warnings}. File presence does not verify import."
                            );
                            self.status_message = self.local_scan_status.clone();
                        }
                        Err(e) => {
                            self.local_scan_status = e.clone();
                            self.status_message = e;
                        }
                    }
                }
                AppEvent::ArtefactsDone(res) => {
                    self.is_scanning = false;
                    self.op_cancel = None;
                    match res {
                        Ok((candidates, msg)) => {
                            let combined = self.raw_sets.iter().cloned().chain(candidates);
                            self.raw_sets = deduplicate(combined);
                            self.rebuild_display_indices();
                            self.local_scan_status = msg.clone();
                            self.status_message = msg;
                        }
                        Err(e) => {
                            self.local_scan_status = e.clone();
                            self.status_message = e;
                        }
                    }
                }
                AppEvent::RecoveryProgress(prog) => {
                    self.recovery_progress = prog.percentage;
                    self.recovery_speed_display = if prog.bytes_per_second > 0.0 {
                        format_speed(prog.bytes_per_second)
                    } else {
                        String::new()
                    };
                    self.recovery_progress_text = format!(
                        "{} ({}/{})",
                        prog.status_message, prog.completed_count, prog.total_count
                    );
                    self.status_message = prog.status_message;
                    if let Some(updated) = prog.updated_set {
                        let key = updated.recovery_key();
                        if let Some(existing) = self.raw_sets.iter_mut().find(|s| s.recovery_key() == key) {
                            existing.recovery_status = updated.recovery_status;
                            existing.failure_reason = updated.failure_reason;
                            existing.sha256_hash = updated.sha256_hash;
                            existing.file_size_bytes = updated.file_size_bytes;
                        }
                    }
                }
                AppEvent::RecoveryDone(res) => {
                    self.is_recovering = false;
                    self.recovery_cancel = None;
                    self.recovery_speed_display.clear();
                    match res {
                        Ok((summary, report_dir, updated_sets)) => {
                            let map: HashMap<String, BeatmapSet> = updated_sets
                                .into_iter()
                                .map(|s| (s.recovery_key(), s))
                                .collect();
                            for existing in &mut self.raw_sets {
                                if let Some(u) = map.get(&existing.recovery_key()) {
                                    existing.recovery_status = u.recovery_status;
                                    existing.failure_reason = u.failure_reason.clone();
                                    existing.sha256_hash = u.sha256_hash.clone();
                                    existing.file_size_bytes = u.file_size_bytes;
                                }
                            }
                            self.last_report_dir = report_dir.is_dir().then_some(report_dir);
                            self.status_message = summary;
                        }
                        Err(e) => self.status_message = format!("Recovery error: {e}"),
                    }
                    self.refresh_staging_size();
                    self.rebuild_display_indices();
                }
                AppEvent::VerifyImportsDone(res) => {
                    self.is_scanning = false;
                    self.op_cancel = None;
                    match res {
                        Ok((updated, details)) => {
                            self.raw_sets = updated;
                            self.rebuild_display_indices();
                            self.status_message = details;
                        }
                        Err(e) => self.status_message = format!("Verification failed: {e}"),
                    }
                }
            }
        }
    }

    fn export_manifest_dialog(&mut self, is_json: bool) {
        let selected: Vec<BeatmapSet> = self
            .raw_sets
            .iter()
            .filter(|s| s.is_selected)
            .cloned()
            .collect();
        if selected.is_empty() {
            self.status_message = "No sets selected for manifest export.".to_string();
            return;
        }
        let ext = if is_json { "json" } else { "csv" };
        let label = if is_json { "JSON Manifest" } else { "CSV Manifest" };
        let safe_user = if self.username.trim().is_empty() {
            "library"
        } else {
            self.username.trim()
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title(format!("Save {label}"))
            .set_file_name(format!("manifest_{safe_user}.{ext}"))
            .add_filter(label, &[ext])
            .save_file()
        {
            let mut sources: Vec<PathBuf> = selected
                .iter()
                .filter_map(|s| s.local_source_directory.as_ref().map(PathBuf::from))
                .collect();
            if !self.osu_storage_path.trim().is_empty() {
                sources.push(PathBuf::from(&self.osu_storage_path));
            }
            if let Err(e) = RecoveryPaths::require_outside(&path, &sources) {
                self.status_message = format!("Manifest export failed: {e}");
                return;
            }
            let content = if is_json {
                ManifestGenerator::generate_json_manifest(&selected, &self.username)
            } else {
                ManifestGenerator::generate_csv_manifest(&selected)
            };
            match std::fs::write(&path, content) {
                Ok(()) => self.status_message = format!("Saved manifest: {}", path.display()),
                Err(e) => self.status_message = format!("Manifest export failed: {e}"),
            }
        }
    }
}

impl eframe::App for RecoveryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events(ctx);

        // Left Sidebar
        egui::SidePanel::left("sidebar")
            .exact_width(280.0)
            .frame(egui::Frame::new().fill(SIDEBAR_BG).stroke(Stroke::new(1.0_f32, STROKE_COL)).inner_margin(16.0))
            .show(ctx, |ui| {
                // Header logo
                ui.horizontal(|ui| {
                    if let Some(ref tex) = self.logo_texture {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(42.0))).corner_radius(CornerRadius::same(11)));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("osu! library").size(18.0).strong().color(TEXT_PRIMARY));
                        ui.label(RichText::new("RECOVERY  ·  RUST").size(10.0).strong().color(ACCENT));
                    });
                });
                ui.add_space(14.0);

                // Bottom pinned safety card
                egui::TopBottomPanel::bottom("safety_footer")
                    .frame(egui::Frame::new().fill(SIDEBAR_BG).inner_margin(egui::Margin::symmetric(0, 8)))
                    .show_inside(ui, |ui| {
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(RichText::new("RECOVER WITH CARE").size(10.0).strong().color(SUCCESS));
                        let safe_text = if self.target_client == TargetClient::Stable {
                            "Packages are copied to Songs; client import is not verified."
                        } else {
                            "Safe mode: no direct writes to client.realm or hashed storage."
                        };
                        ui.label(RichText::new(safe_text).size(11.0).color(TEXT_SECONDARY));
                    });

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let editable = self.can_edit();

                    // 01 / Find your maps
                    ui.label(RichText::new("01 / FIND YOUR MAPS").size(10.0).strong().color(TEXT_MUTED));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Start with an account").size(16.0).strong().color(TEXT_PRIMARY));
                    ui.label(RichText::new("Find beatmaps from your online play records.").size(11.5).color(TEXT_SECONDARY));
                    ui.add_space(8.0);

                    ui.label(RichText::new("Username or user ID").size(11.0).color(TEXT_SECONDARY));
                    let user_changed = ui
                        .add_enabled(
                            editable,
                            egui::TextEdit::singleline(&mut self.username)
                                .hint_text("Enter osu! username or ID")
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                    if user_changed {
                        self.save_settings();
                    }
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if self.is_discovering {
                            if danger_button(ui, "Cancel discovery", 180.0).clicked() {
                                if let Some(ref ct) = self.op_cancel {
                                    ct.cancel();
                                    self.status_message = "Cancelling discovery...".to_string();
                                }
                            }
                        } else if ui
                            .add_enabled(editable, primary_button("Discover library", if self.raw_sets.is_empty() { 242.0 } else { 180.0 }))
                            .clicked()
                        {
                            self.start_discover(ctx);
                        }
                        if !self.raw_sets.is_empty()
                            && ui.add_enabled(editable, secondary_button("Reset")).clicked()
                        {
                            self.raw_sets.clear();
                            self.displayed_indices.clear();
                            self.has_compared_library = false;
                            self.status_message = "Library cleared. Discover an account or scan local files to start fresh.".to_string();
                        }
                    });

                    ui.add_space(8.0);
                    egui::CollapsingHeader::new(RichText::new("API credentials (optional)").color(TEXT_SECONDARY))
                        .show(ui, |ui| {
                            ui.add_enabled(
                                editable,
                                egui::TextEdit::singleline(&mut self.client_id)
                                    .hint_text("Client ID")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(4.0);
                            ui.add_enabled(
                                editable,
                                egui::TextEdit::singleline(&mut self.client_secret)
                                    .hint_text("Client secret")
                                    .password(true)
                                    .desired_width(f32::INFINITY),
                            );
                        });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // Target Game & Local Files
                    ui.label(RichText::new("GAME & LOCAL FILES").size(10.0).strong().color(TEXT_MUTED));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Target game").size(11.0).color(TEXT_SECONDARY));
                    let prev_client = self.target_client;
                    ui.add_enabled_ui(editable, |ui| {
                        egui::ComboBox::from_id_salt("target_client")
                            .width(240.0)
                            .selected_text(if self.target_client == TargetClient::Stable {
                                "osu! (Stable)"
                            } else {
                                "osu!lazer"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.target_client, TargetClient::Lazer, "osu!lazer");
                                ui.selectable_value(&mut self.target_client, TargetClient::Stable, "osu! (Stable)");
                            });
                    });
                    if self.target_client != prev_client {
                        self.osu_storage_path = if self.target_client == TargetClient::Stable {
                            OsuStorageLocator::try_find_stable_directory()
                                .unwrap_or_else(OsuStorageLocator::default_stable_directory)
                        } else {
                            OsuStorageLocator::try_find_lazer_storage_directory()
                                .unwrap_or_else(OsuStorageLocator::default_lazer_directory)
                        }
                        .to_string_lossy()
                        .to_string();
                        self.has_compared_library = false;
                        for s in &mut self.raw_sets {
                            s.has_game_files = false;
                        }
                        self.rebuild_display_indices();
                        self.save_settings();
                    }

                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(RichText::new("Local recovery (optional)").color(TEXT_SECONDARY))
                        .show(ui, |ui| {
                            ui.label(RichText::new("Use maps, packages or logs still on this PC.").size(11.0).color(TEXT_SECONDARY));
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let changed = ui
                                    .add_enabled(
                                        editable,
                                        egui::TextEdit::singleline(&mut self.osu_storage_path)
                                            .hint_text("Storage folder path")
                                            .desired_width(188.0),
                                    )
                                    .changed();
                                if changed {
                                    self.has_compared_library = false;
                                    for s in &mut self.raw_sets {
                                        s.has_game_files = false;
                                    }
                                    self.rebuild_display_indices();
                                    self.save_settings();
                                }
                                if ui.add_enabled(editable, secondary_button("...")).clicked() {
                                    if let Some(dir) = rfd::FileDialog::new().set_title("Select osu! storage folder").pick_folder() {
                                        self.osu_storage_path = dir.to_string_lossy().to_string();
                                        self.has_compared_library = false;
                                        self.rebuild_display_indices();
                                        self.save_settings();
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.add_enabled(editable, secondary_button("Find local maps")).clicked() {
                                    self.start_local_scan(ctx);
                                }
                                if ui.add_enabled(editable, secondary_button("Scan logs")).clicked() {
                                    self.start_log_scan(ctx);
                                }
                            });
                            ui.add_space(4.0);
                            if ui
                                .add_enabled(editable, secondary_button("Open manifest, replay or package"))
                                .clicked()
                            {
                                if let Some(files) = rfd::FileDialog::new()
                                    .set_title("Select recovery evidence")
                                    .add_filter("Recovery files", &["json", "osr", "log", "osz"])
                                    .pick_files()
                                {
                                    self.import_artefacts(files, ctx);
                                }
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(&self.local_scan_status).size(10.5).color(TEXT_MUTED));
                        });

                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(RichText::new("Download settings (optional)").color(TEXT_SECONDARY))
                        .show(ui, |ui| {
                            ui.label(RichText::new("Mirror source").size(11.0).color(TEXT_SECONDARY));
                            let prev_prov = self.selected_provider_index;
                            ui.add_enabled_ui(editable, |ui| {
                                egui::ComboBox::from_id_salt("provider_combo")
                                    .width(220.0)
                                    .selected_text(if self.selected_provider_index == 1 {
                                        "Custom HTTPS mirror"
                                    } else {
                                        "Mino (catboy.best)"
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.selected_provider_index, 0, "Mino (catboy.best)");
                                        ui.selectable_value(&mut self.selected_provider_index, 1, "Custom HTTPS mirror");
                                    });
                            });
                            if self.selected_provider_index != prev_prov {
                                self.save_settings();
                            }
                            if self.selected_provider_index == 1 {
                                ui.add_space(4.0);
                                if ui
                                    .add_enabled(
                                        editable,
                                        egui::TextEdit::singleline(&mut self.custom_mirror_url)
                                            .hint_text("https://mirror.example/d/{id}")
                                            .desired_width(f32::INFINITY),
                                    )
                                    .changed()
                                {
                                    self.save_settings();
                                }
                                ui.add_space(4.0);
                                if ui
                                    .add_enabled(
                                        editable,
                                        egui::TextEdit::singleline(&mut self.custom_mirror_novideo_url)
                                            .hint_text("Optional No Video: https://.../d/{id}n")
                                            .desired_width(f32::INFINITY),
                                    )
                                    .changed()
                                {
                                    self.save_settings();
                                }
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new("Parallel downloads (1–6)").size(11.0).color(TEXT_SECONDARY));
                            let prev_conc = self.max_concurrent_downloads;
                            ui.add_enabled_ui(editable, |ui| {
                                egui::ComboBox::from_id_salt("concurrency_combo")
                                    .width(220.0)
                                    .selected_text(format!("{}", self.max_concurrent_downloads))
                                    .show_ui(ui, |ui| {
                                        for n in 1..=6usize {
                                            ui.selectable_value(&mut self.max_concurrent_downloads, n, format!("{n}"));
                                        }
                                    });
                            });
                            if self.max_concurrent_downloads != prev_conc {
                                self.save_settings();
                            }
                        });

                    ui.add_space(12.0);
                    // Jobs & Staging card
                    card_frame().show(ui, |ui| {
                        ui.label(RichText::new("JOBS & STAGING").size(10.0).strong().color(TEXT_MUTED));
                        ui.label(RichText::new("Resume unfinished work or clean finished staging files.").size(11.0).color(TEXT_SECONDARY));
                        ui.label(RichText::new(format!("Staging cache: {}", format_bytes(self.staging_bytes))).size(10.5).color(TEXT_MUTED));
                        ui.add_space(6.0);
                        if ui.add_enabled(editable, secondary_button_full("Resume recovery")).clicked() {
                            self.resume_last_job(ctx);
                        }
                        ui.add_space(4.0);
                        if ui.add_enabled(editable, secondary_button_full("Clean finished staging")).clicked() {
                            if let Ok(dl) = BeatmapDownloader::new() {
                                let mgr = RecoveryQueueManager::new(dl, self.max_concurrent_downloads, None, None);
                                match mgr.cleanup_finished_staging() {
                                    Ok(res) => {
                                        self.refresh_staging_size();
                                        self.status_message = if res.removed_jobs > 0 {
                                            format!(
                                                "Cleaned {} finished staging job(s), freed {}.",
                                                res.removed_jobs,
                                                format_bytes(res.freed_bytes)
                                            )
                                        } else {
                                            "No finished staging folders to clean up (unfinished jobs are preserved).".to_string()
                                        };
                                    }
                                    Err(e) => self.status_message = format!("Staging cleanup failed: {e}"),
                                }
                            }
                        }
                    });
                });
            });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(egui::Frame::new().fill(SIDEBAR_BG).stroke(Stroke::new(1.0_f32, STROKE_COL)).inner_margin(egui::Margin::symmetric(20, 8)))
            .show(ctx, |ui| {
                if self.is_activity_running() {
                    let t = ctx.input(|i| i.time) as f32;
                    let pulse = (t * 0.7).fract();
                    ui.add(egui::ProgressBar::new(pulse).desired_height(3.0).fill(ACCENT));
                    ctx.request_repaint();
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status_message).size(11.5).color(TEXT_SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let editable = self.can_edit();
                        if ui.add_enabled(editable, secondary_button("Export CSV")).clicked() {
                            self.export_manifest_dialog(false);
                        }
                        if ui.add_enabled(editable, secondary_button("Export JSON")).clicked() {
                            self.export_manifest_dialog(true);
                        }
                        if self.is_activity_running() {
                            if danger_button(ui, "Cancel", 70.0).clicked() {
                                if let Some(ref ct) = self.op_cancel {
                                    ct.cancel();
                                    self.status_message = "Cancelling current operation...".to_string();
                                }
                            }
                        }
                    });
                });
            });

        // Bottom Recovery Footer
        egui::TopBottomPanel::bottom("recovery_footer")
            .frame(egui::Frame::new().fill(Color32::from_rgb(0x18, 0x19, 0x23)).stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x49, 0x30, 0x44))).inner_margin(egui::Margin::symmetric(24, 12)))
            .show(ctx, |ui| {
                let editable = self.can_edit();
                let selected = self.selected_count();
                let est_mb: f64 = self
                    .raw_sets
                    .iter()
                    .filter(|s| s.is_selected)
                    .map(|s| if s.resolve_variant(self.global_variant) == DownloadVariant::NoVideo { 8.0 } else { 15.0 })
                    .sum();

                ui.horizontal(|ui| {
                    ui.label(RichText::new("03 / RECOVER YOUR SELECTION").size(10.0).strong().color(ACCENT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(if selected > 0 {
                                format!("Est. Size: ~{est_mb:.0} MB ({selected} sets)")
                            } else {
                                "Est. Size: 0 MB".to_string()
                            })
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Save as").size(11.0).color(TEXT_SECONDARY));
                        let prev = self.output_mode;
                        let auto_label = if self.target_client == TargetClient::Stable {
                            "Auto-import to osu! (Stable)"
                        } else {
                            "Auto-import to osu!lazer"
                        };
                        let cur_label = match self.output_mode {
                            OutputMode::DownloadFolder => "Download to folder",
                            OutputMode::ZipBundle => "ZIP recovery bundle",
                            OutputMode::AutoImport => auto_label,
                            OutputMode::ManifestOnly => "Manifest only (no downloads)",
                        };
                        ui.add_enabled_ui(editable, |ui| {
                            egui::ComboBox::from_id_salt("output_mode")
                                .width(205.0)
                                .selected_text(cur_label)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.output_mode, OutputMode::DownloadFolder, "Download to folder");
                                    ui.selectable_value(&mut self.output_mode, OutputMode::ZipBundle, "ZIP recovery bundle");
                                    ui.selectable_value(&mut self.output_mode, OutputMode::AutoImport, auto_label);
                                    ui.selectable_value(&mut self.output_mode, OutputMode::ManifestOnly, "Manifest only (no downloads)");
                                });
                        });
                        if self.output_mode != prev {
                            self.destination_path = default_destination_path(self.output_mode);
                            self.save_settings();
                        }
                    });

                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Package").size(11.0).color(TEXT_SECONDARY));
                        let prev = self.global_variant;
                        ui.add_enabled_ui(editable, |ui| {
                            egui::ComboBox::from_id_salt("global_variant")
                                .width(140.0)
                                .selected_text(if self.global_variant == DownloadVariant::NoVideo {
                                    "No Video"
                                } else {
                                    "Full (with Video)"
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.global_variant, DownloadVariant::Full, "Full (with Video)");
                                    ui.selectable_value(&mut self.global_variant, DownloadVariant::NoVideo, "No Video");
                                });
                        });
                        if self.global_variant != prev {
                            self.save_settings();
                        }
                    });

                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Destination").size(11.0).color(TEXT_SECONDARY));
                        let dest_editable = editable && self.output_mode != OutputMode::AutoImport;
                        ui.horizontal(|ui| {
                            let avail = (ui.available_width() - 82.0).max(160.0);
                            if self.output_mode == OutputMode::AutoImport {
                                let mut display = if self.target_client == TargetClient::Stable {
                                    "(osu! (Stable) Auto-Import -> Songs/ folder)".to_string()
                                } else {
                                    "(osu!lazer Auto-Import -> lazer client)".to_string()
                                };
                                ui.add_enabled(false, egui::TextEdit::singleline(&mut display).desired_width(avail));
                            } else if ui
                                .add_enabled(dest_editable, egui::TextEdit::singleline(&mut self.destination_path).desired_width(avail))
                                .changed()
                            {
                                self.save_settings();
                            }
                            if ui.add_enabled(dest_editable, secondary_button("Browse")).clicked() {
                                if self.output_mode == OutputMode::ZipBundle {
                                    if let Some(f) = rfd::FileDialog::new()
                                        .set_title("Save ZIP recovery bundle")
                                        .set_file_name("osu_recovery_bundle.zip")
                                        .add_filter("ZIP Archive", &["zip"])
                                        .save_file()
                                    {
                                        self.destination_path = f.to_string_lossy().to_string();
                                        self.save_settings();
                                    }
                                } else if let Some(dir) = rfd::FileDialog::new()
                                    .set_title("Select recovery destination folder")
                                    .pick_folder()
                                {
                                    self.destination_path = dir.to_string_lossy().to_string();
                                    self.save_settings();
                                }
                            }
                        });
                    });
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let source_label = if self.selected_provider_index == 1 {
                            if self.custom_mirror_url.trim().is_empty() {
                                "Download source: Custom HTTPS mirror (enter URL template)".to_string()
                            } else {
                                format!("Download source: Custom mirror ({})", self.custom_mirror_url.trim())
                            }
                        } else {
                            "Download source: Mino (catboy.best)".to_string()
                        };
                        ui.label(RichText::new(source_label).size(11.0).color(TEXT_SECONDARY));
                        ui.label(RichText::new(format!("{selected} maps selected  ·  {} parallel", self.max_concurrent_downloads)).size(10.5).color(TEXT_MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.is_recovering {
                            if danger_button(ui, "Cancel recovery", 170.0).clicked() {
                                if let Some(ref ct) = self.recovery_cancel {
                                    ct.cancel();
                                    self.status_message = "Cancelling recovery...".to_string();
                                }
                            }
                        } else if ui
                            .add_enabled(self.can_start_recovery(), primary_button("Start recovery  ->", 170.0))
                            .clicked()
                        {
                            self.start_recovery(None, ctx);
                        }
                    });
                });

                if self.is_recovering {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.recovery_progress_text).size(11.0).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}%", self.recovery_progress)).size(11.5).strong().color(ACCENT));
                            if !self.recovery_speed_display.is_empty() {
                                ui.add_space(8.0);
                                ui.label(RichText::new(&self.recovery_speed_display).size(11.5).strong().color(SUCCESS));
                            }
                        });
                    });
                    ui.add(
                        egui::ProgressBar::new((self.recovery_progress / 100.0) as f32)
                            .desired_height(5.0)
                            .fill(ACCENT),
                    );
                }
            });

        // Central Main Library Panel
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_DARK).inner_margin(egui::Margin::symmetric(24, 18)))
            .show(ctx, |ui| {
                let editable = self.can_edit();

                // Header + post-recovery action buttons
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("02 / REVIEW & SELECT").size(10.0).strong().color(TEXT_MUTED));
                        ui.label(RichText::new("Your beatmap library").size(24.0).strong().color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!(
                                "Showing {} of {} maps",
                                self.displayed_indices.len(),
                                self.raw_sets.len()
                            ))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if let Some(ref dir) = self.last_report_dir {
                            if ui.add(secondary_button("Open output")).clicked() {
                                let _ = open::that(dir);
                            }
                        }
                        let has_failed = self.raw_sets.iter().any(|s| s.recovery_status == RecoveryItemStatus::Failed);
                        if has_failed && ui.add_enabled(editable, secondary_button("Retry failed")).clicked() {
                            for s in &mut self.raw_sets {
                                s.is_selected = s.recovery_status == RecoveryItemStatus::Failed;
                            }
                            self.rebuild_display_indices();
                            self.start_recovery(None, ctx);
                        }
                        let has_submitted = self
                            .raw_sets
                            .iter()
                            .any(|s| s.recovery_status == RecoveryItemStatus::SubmittedToClient);
                        if has_submitted && ui.add_enabled(editable, secondary_button("Verify imports")).clicked() {
                            self.start_verify_imports(ctx);
                        }
                    });
                });

                ui.add_space(12.0);

                // 4 Stat Cards
                let total = self.raw_sets.len();
                let game_files = self.game_files_count();
                let not_confirmed = total.saturating_sub(game_files);
                let selected = self.selected_count();
                ui.columns(4, |cols| {
                    stat_card(&mut cols[0], "DISCOVERED", &total.to_string(), TEXT_PRIMARY, false);
                    stat_card(&mut cols[1], "GAME FILES", &game_files.to_string(), SUCCESS, false);
                    stat_card(&mut cols[2], "NOT CONFIRMED", &not_confirmed.to_string(), TEXT_PRIMARY, false);
                    stat_card(&mut cols[3], "SELECTED", &selected.to_string(), ACCENT, true);
                });

                ui.add_space(12.0);

                // Search, Sort, Refresh / Cancel scan
                ui.horizontal(|ui| {
                    let search_w = (ui.available_width() - 320.0).max(160.0);
                    if ui
                        .add_enabled(
                            editable,
                            egui::TextEdit::singleline(&mut self.search_text)
                                .hint_text("Search title, artist, mapper or set ID...")
                                .desired_width(search_w),
                        )
                        .changed()
                    {
                        self.rebuild_display_indices();
                    }

                    let sort_labels = [
                        "Default order",
                        "Date added: oldest first",
                        "Date added: newest first",
                        "Most played",
                        "Name A-Z",
                    ];
                    let prev_sort = self.sort_index;
                    ui.add_enabled_ui(editable, |ui| {
                        egui::ComboBox::from_id_salt("sort_combo")
                            .width(175.0)
                            .selected_text(sort_labels[self.sort_index])
                            .show_ui(ui, |ui| {
                                for (i, lbl) in sort_labels.iter().enumerate() {
                                    ui.selectable_value(&mut self.sort_index, i, *lbl);
                                }
                            });
                    });
                    if self.sort_index != prev_sort {
                        self.rebuild_display_indices();
                    }

                    if self.is_scanning {
                        if danger_button(ui, "Cancel scan", 115.0).clicked() {
                            if let Some(ref ct) = self.op_cancel {
                                ct.cancel();
                                self.status_message = "Cancelling scan...".to_string();
                            }
                        }
                    } else if ui.add_enabled(editable, secondary_button("Refresh library")).clicked() {
                        self.start_local_scan(ctx);
                    }
                });

                ui.add_space(6.0);

                // Presence filter, More filters toggle, Selection actions
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(editable, secondary_button(if self.show_more_filters { "Hide filters" } else { "More filters" }))
                        .clicked()
                    {
                        self.show_more_filters = !self.show_more_filters;
                    }

                    let presence_labels = ["All maps", "Already in osu!", "Not yet in osu!"];
                    let prev_presence = self.library_filter_index;
                    ui.add_enabled_ui(editable, |ui| {
                        egui::ComboBox::from_id_salt("presence_combo")
                            .width(170.0)
                            .selected_text(presence_labels[self.library_filter_index])
                            .show_ui(ui, |ui| {
                                for (i, lbl) in presence_labels.iter().enumerate() {
                                    ui.selectable_value(&mut self.library_filter_index, i, *lbl);
                                }
                            });
                    });
                    if self.library_filter_index != prev_presence {
                        self.rebuild_display_indices();
                        if matches!(self.library_filter_index, 1 | 2) && self.can_edit() {
                            self.start_local_scan(ctx);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(editable, ghost_button("Clear")).clicked() {
                            for s in &mut self.raw_sets {
                                s.is_selected = false;
                            }
                        }
                        if ui.add_enabled(editable, ghost_button("Invert")).clicked() {
                            for &idx in &self.displayed_indices {
                                if let Some(s) = self.raw_sets.get_mut(idx) {
                                    s.is_selected = !s.is_selected;
                                }
                            }
                        }
                        if ui.add_enabled(editable, ghost_button("Select missing")).clicked() {
                            if !self.has_compared_library {
                                self.status_message = "Click Refresh library before selecting maps not found in osu!.".to_string();
                            } else {
                                let visible: HashSet<usize> = self.displayed_indices.iter().copied().collect();
                                for (i, s) in self.raw_sets.iter_mut().enumerate() {
                                    s.is_selected = visible.contains(&i) && !s.has_game_files;
                                }
                            }
                        }
                        if ui.add_enabled(editable, ghost_button("Select visible")).clicked() {
                            let visible: HashSet<usize> = self.displayed_indices.iter().copied().collect();
                            for (i, s) in self.raw_sets.iter_mut().enumerate() {
                                s.is_selected = visible.contains(&i);
                            }
                        }
                    });
                });

                if self.show_more_filters {
                    ui.add_space(6.0);
                    card_frame().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let rulesets = ["All Rulesets", "osu!", "osu!taiko", "osu!catch", "osu!mania"];
                            let prev_r = self.selected_ruleset_index;
                            egui::ComboBox::from_id_salt("filter_ruleset")
                                .selected_text(rulesets[self.selected_ruleset_index])
                                .show_ui(ui, |ui| {
                                    for (i, r) in rulesets.iter().enumerate() {
                                        ui.selectable_value(&mut self.selected_ruleset_index, i, *r);
                                    }
                                });
                            if self.selected_ruleset_index != prev_r {
                                self.rebuild_display_indices();
                            }

                            let statuses = [
                                "All", "ranked", "loved", "qualified", "approved", "pending",
                                "wip", "graveyard", "local", "unresolved",
                            ];
                            let prev_st = self.selected_status.clone();
                            egui::ComboBox::from_id_salt("filter_status")
                                .selected_text(&self.selected_status)
                                .show_ui(ui, |ui| {
                                    for st in statuses {
                                        ui.selectable_value(&mut self.selected_status, st.to_string(), st);
                                    }
                                });
                            if self.selected_status != prev_st {
                                self.rebuild_display_indices();
                            }

                            ui.label(RichText::new("Min plays:").size(11.0).color(TEXT_SECONDARY));
                            if ui
                                .add(egui::DragValue::new(&mut self.min_play_count).range(0..=10000))
                                .changed()
                            {
                                self.rebuild_display_indices();
                            }

                            let rec_opts = ["All recovery states", "Recovered packages", "Failed / unavailable"];
                            let prev_rec = self.recovery_filter_index;
                            egui::ComboBox::from_id_salt("filter_rec")
                                .selected_text(rec_opts[self.recovery_filter_index])
                                .show_ui(ui, |ui| {
                                    for (i, lbl) in rec_opts.iter().enumerate() {
                                        ui.selectable_value(&mut self.recovery_filter_index, i, *lbl);
                                    }
                                });
                            if self.recovery_filter_index != prev_rec {
                                self.rebuild_display_indices();
                            }

                            if ui.add(ghost_button("Reset filters")).clicked() {
                                self.search_text.clear();
                                self.selected_ruleset_index = 0;
                                self.selected_status = "All".to_string();
                                self.min_play_count = 0;
                                self.library_filter_index = 0;
                                self.recovery_filter_index = 0;
                                self.sort_index = 0;
                                self.rebuild_display_indices();
                            }
                        });
                    });
                }

                ui.add_space(10.0);

                // Beatmap list card
                card_frame().show(ui, |ui| {
                    // Shared exact column geometry computed once so header and every row align mathematically.
                    const ROW_PAD_X: f32 = 8.0;
                    const ROW_PAD_Y: f32 = 6.0;
                    const COL_GAP: f32 = 8.0;
                    const SCROLLBAR_GUTTER: f32 = 16.0;
                    const COL_CHECK: f32 = 24.0;
                    const COL_THUMB: f32 = 66.0;
                    const COL_PLAYS: f32 = 60.0;
                    const COL_VARIANT: f32 = 78.0;
                    const COL_SOURCE: f32 = 108.0;
                    const COL_RECOVERY: f32 = 114.0;

                    let row_outer_w = (ui.available_width() - SCROLLBAR_GUTTER).max(560.0);
                    let inner_w = (row_outer_w - ROW_PAD_X * 2.0).max(520.0);
                    let fixed_cols_w = COL_CHECK + COL_THUMB + COL_PLAYS + COL_VARIANT + COL_SOURCE + COL_RECOVERY + COL_GAP * 6.0;
                    let col_beatmap = (inner_w - fixed_cols_w).max(160.0);

                    let x_check = 0.0_f32;
                    let x_thumb = x_check + COL_CHECK + COL_GAP;
                    let x_beatmap = x_thumb + COL_THUMB + COL_GAP;
                    let x_plays = x_beatmap + col_beatmap + COL_GAP;
                    let x_variant = x_plays + COL_PLAYS + COL_GAP;
                    let x_source = x_variant + COL_VARIANT + COL_GAP;
                    let x_recovery = x_source + COL_SOURCE + COL_GAP;

                    // Column headers (uses exact same x_* coordinates as every row below)
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, 2))
                        .show(ui, |ui| {
                            let (_id, row_rect) = ui.allocate_space(Vec2::new(inner_w, 18.0));
                            let header_font = FontId::proportional(10.0);
                            let painter = ui.painter();

                            let r_beatmap = col_rect(row_rect, x_beatmap, col_beatmap);
                            painter.text(
                                egui::pos2(r_beatmap.min.x, r_beatmap.center().y),
                                egui::Align2::LEFT_CENTER,
                                "BEATMAP",
                                header_font.clone(),
                                TEXT_MUTED,
                            );

                            let r_plays = col_rect(row_rect, x_plays, COL_PLAYS);
                            painter.text(
                                r_plays.center(),
                                egui::Align2::CENTER_CENTER,
                                "PLAYS",
                                header_font.clone(),
                                TEXT_MUTED,
                            );

                            let r_variant = col_rect(row_rect, x_variant, COL_VARIANT);
                            painter.text(
                                r_variant.center(),
                                egui::Align2::CENTER_CENTER,
                                "VARIANT",
                                header_font.clone(),
                                TEXT_MUTED,
                            );

                            let r_source = col_rect(row_rect, x_source, COL_SOURCE);
                            painter.text(
                                egui::pos2(r_source.min.x, r_source.center().y),
                                egui::Align2::LEFT_CENTER,
                                "SOURCE",
                                header_font.clone(),
                                TEXT_MUTED,
                            );

                            let r_recovery = col_rect(row_rect, x_recovery, COL_RECOVERY);
                            painter.text(
                                r_recovery.center(),
                                egui::Align2::CENTER_CENTER,
                                "RECOVERY",
                                header_font,
                                TEXT_MUTED,
                            );
                        });
                    ui.separator();

                    if self.displayed_indices.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(40.0);
                                let (title, desc) = if self.needs_game_file_check() {
                                    (
                                        "Check your game files first",
                                        "Choose the target game and storage folder, then click Refresh library.",
                                    )
                                } else if !self.raw_sets.is_empty() {
                                    (
                                        "No matching beatmaps",
                                        "Try another search or reset your filters to see your maps again.",
                                    )
                                } else {
                                    (
                                        "Your library starts here",
                                        "Discover an account on the left, or open local recovery to find files already on this PC.",
                                    )
                                };
                                ui.label(RichText::new(title).size(18.0).strong().color(TEXT_PRIMARY));
                                ui.add_space(4.0);
                                ui.label(RichText::new(desc).size(12.0).color(TEXT_SECONDARY));
                            });
                        });
                    } else {
                        let inner_h = 54.0_f32;
                        let row_height = inner_h + ROW_PAD_Y * 2.0;
                        let num_rows = self.displayed_indices.len();
                        let has_compared = self.has_compared_library;
                        let indices_snapshot = self.displayed_indices.clone();

                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show_rows(ui, row_height, num_rows, |ui, row_range| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                for row_idx in row_range {
                                    let set_idx = indices_snapshot[row_idx];
                                    let set = &mut self.raw_sets[set_idx];
                                    let bg = if set.is_selected { ROW_SELECTED } else { SURFACE };

                                    egui::Frame::new()
                                        .fill(bg)
                                        .stroke(Stroke::new(0.5_f32, STROKE_COL))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
                                        .show(ui, |ui| {
                                            let (_id, row_rect) = ui.allocate_space(Vec2::new(inner_w, inner_h));

                                            // 1. Checkbox (exact center of COL_CHECK)
                                            let r_check = col_rect(row_rect, x_check, COL_CHECK);
                                            let cb_rect = egui::Rect::from_center_size(r_check.center(), Vec2::splat(18.0));
                                            ui.put(cb_rect, egui::Checkbox::without_text(&mut set.is_selected));

                                            // 2. Cover thumbnail (exact center of COL_THUMB)
                                            let r_thumb = col_rect(row_rect, x_thumb, COL_THUMB);
                                            let img_rect = egui::Rect::from_center_size(r_thumb.center(), Vec2::new(66.0, 50.0));
                                            let thumb = self.thumbnails.get_or_request(set.set_id, &self.rt, ctx);
                                            if let Some(tex) = thumb {
                                                ui.put(
                                                    img_rect,
                                                    egui::Image::new((tex.id(), Vec2::new(66.0, 50.0)))
                                                        .corner_radius(CornerRadius::same(6)),
                                                );
                                            } else {
                                                ui.painter().rect_filled(img_rect, CornerRadius::same(6), Color32::from_rgb(0x25, 0x2C, 0x3C));
                                                ui.painter().text(
                                                    img_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "♪",
                                                    FontId::proportional(20.0),
                                                    ACCENT,
                                                );
                                            }

                                            // 3. Beatmap metadata (exact [x_beatmap .. x_beatmap + col_beatmap])
                                            let r_beatmap = col_rect(row_rect, x_beatmap, col_beatmap);
                                            cell_ui(ui, r_beatmap, egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                                ui.spacing_mut().item_spacing.y = 2.0;
                                                ui.add(
                                                    egui::Label::new(RichText::new(&set.title).size(13.0).strong().color(TEXT_PRIMARY))
                                                        .truncate(),
                                                )
                                                .on_hover_text(format!(
                                                    "{}\n{} · {} difficulties\nStatus: {}",
                                                    set.title,
                                                    set.ruleset_display(),
                                                    set.difficulties.len(),
                                                    set.status
                                                ));
                                                ui.add(
                                                    egui::Label::new(RichText::new(&set.artist).size(11.5).color(TEXT_SECONDARY))
                                                        .truncate(),
                                                );
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    let id_label = if set.set_id > 0 {
                                                        format!("#{}", set.set_id)
                                                    } else {
                                                        "Local".to_string()
                                                    };
                                                    ui.label(RichText::new(id_label).size(10.0).color(ACCENT));
                                                    if set.recovery_status.is_error() {
                                                        let err = set.failure_reason.as_deref().unwrap_or("Failed");
                                                        ui.add(egui::Label::new(RichText::new(err).size(10.0).color(DANGER_FG)).truncate())
                                                            .on_hover_text(err);
                                                    } else {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!("mapped by {}", set.mapper))
                                                                    .size(10.0)
                                                                    .color(TEXT_MUTED),
                                                            )
                                                            .truncate(),
                                                        );
                                                    }
                                                });
                                            });

                                            // 4. Plays (dead-center under PLAYS header)
                                            let r_plays = col_rect(row_rect, x_plays, COL_PLAYS);
                                            ui.painter().text(
                                                r_plays.center(),
                                                egui::Align2::CENTER_CENTER,
                                                set.total_play_count().to_string(),
                                                FontId::proportional(11.5),
                                                TEXT_PRIMARY,
                                            );

                                            // 5. Per-map Variant override pill (dead-center under VARIANT header)
                                            let r_variant = col_rect(row_rect, x_variant, COL_VARIANT);
                                            let btn_rect = egui::Rect::from_center_size(r_variant.center(), Vec2::new(68.0, 24.0));
                                            let (v_label, v_bg, v_fg) = match set.requested_variant_override {
                                                Some(DownloadVariant::NoVideo) => ("No Video", ACCENT_SOFT, ACCENT),
                                                Some(DownloadVariant::Full) => ("Full", ACCENT_SOFT, ACCENT),
                                                None => ("Auto", Color32::from_rgb(0x20, 0x26, 0x36), TEXT_SECONDARY),
                                            };
                                            let v_btn = egui::Button::new(RichText::new(v_label).size(10.0).color(v_fg))
                                                .fill(v_bg)
                                                .corner_radius(CornerRadius::same(5))
                                                .min_size(Vec2::new(68.0, 24.0));
                                            if ui
                                                .put(btn_rect, v_btn)
                                                .on_hover_text("Click to toggle per-map variant: Auto, No Video, or Full")
                                                .clicked()
                                            {
                                                set.requested_variant_override = match set.requested_variant_override {
                                                    None => Some(DownloadVariant::NoVideo),
                                                    Some(DownloadVariant::NoVideo) => Some(DownloadVariant::Full),
                                                    Some(DownloadVariant::Full) => None,
                                                };
                                                if let Some(ov) = set.requested_variant_override {
                                                    set.requested_variant = ov;
                                                }
                                            }

                                            // 6. Evidence + Game Presence (exact left-aligned under SOURCE header)
                                            let r_source = col_rect(row_rect, x_source, COL_SOURCE);
                                            cell_ui(ui, r_source, egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                                ui.add_space(10.0);
                                                ui.spacing_mut().item_spacing.y = 2.0;
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(set.overall_evidence_level().display_name())
                                                            .size(11.0)
                                                            .color(WARNING),
                                                    )
                                                    .truncate(),
                                                );
                                                let presence = if set.has_game_files {
                                                    "Found in osu!"
                                                } else if has_compared {
                                                    "Not found in osu!"
                                                } else {
                                                    "Not checked"
                                                };
                                                ui.add(
                                                    egui::Label::new(RichText::new(presence).size(9.5).color(TEXT_MUTED))
                                                        .truncate(),
                                                );
                                            });

                                            // 7. Recovery status pill (dead-center under RECOVERY header)
                                            let r_recovery = col_rect(row_rect, x_recovery, COL_RECOVERY);
                                            let pill_rect = egui::Rect::from_center_size(r_recovery.center(), Vec2::new(104.0, 26.0));
                                            let (badge_bg, badge_fg) = if set.recovery_status.is_completed() {
                                                (Color32::from_rgb(0x19, 0x3A, 0x33), SUCCESS)
                                            } else if set.recovery_status.is_error() {
                                                (Color32::from_rgb(0x49, 0x27, 0x37), DANGER_FG)
                                            } else {
                                                (Color32::from_rgb(0x25, 0x2A, 0x38), TEXT_PRIMARY)
                                            };
                                            ui.painter().rect_filled(pill_rect, CornerRadius::same(6), badge_bg);
                                            ui.painter().text(
                                                pill_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                set.recovery_status.display_label(),
                                                FontId::proportional(10.5),
                                                badge_fg,
                                            );
                                            if let Some(ref reason) = set.failure_reason {
                                                ui.interact(pill_rect, ui.id().with(("status_tip", row_idx)), egui::Sense::hover())
                                                    .on_hover_text(reason);
                                            }
                                        });
                                }
                            });
                    }
                });
            });
    }
}

fn validate_auto_import_target(target: TargetClient, storage_path: &str) -> Option<String> {
    let custom = (!storage_path.trim().is_empty()).then(|| Path::new(storage_path));
    match target {
        TargetClient::Stable => {
            let s = StablePathDetector::detect(custom);
            if !s.is_installed
                || (s.songs_directory.is_none()
                    && !s.executable_path.as_ref().is_some_and(|p| p.is_file()))
            {
                Some("osu! (Stable) target not found. Choose your osu! Stable or Songs folder under Local recovery, or switch Save as to 'Download to folder'.".to_string())
            } else {
                None
            }
        }
        TargetClient::Lazer => {
            let l = LazerPathDetector::detect(custom);
            if !l.is_installed || !l.executable_path.as_ref().is_some_and(|p| p.is_file()) {
                Some("osu!lazer executable not found. Install osu!lazer or switch Save as to 'Download to folder' and import manually.".to_string())
            } else {
                None
            }
        }
    }
}

fn default_destination_path(mode: OutputMode) -> String {
    let base = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    match mode {
        OutputMode::ZipBundle => base.join("osu_recovery_bundle.zip").to_string_lossy().to_string(),
        OutputMode::AutoImport => String::new(),
        OutputMode::DownloadFolder | OutputMode::ManifestOnly => {
            base.join("OsuRecovered").to_string_lossy().to_string()
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn col_rect(row_rect: egui::Rect, offset_x: f32, width: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(row_rect.min.x + offset_x, row_rect.min.y),
        Vec2::new(width, row_rect.height()),
    )
}

fn cell_ui(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    layout: egui::Layout,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add_contents(&mut child);
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, STROKE_COL))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(12.0)
}

fn stat_card(ui: &mut egui::Ui, label: &str, value: &str, color: Color32, accent_border: bool) {
    let frame = egui::Frame::new()
        .fill(if accent_border { Color32::from_rgb(0x21, 0x1A, 0x29) } else { SURFACE })
        .stroke(Stroke::new(
            1.0_f32,
            if accent_border { Color32::from_rgb(0x64, 0x40, 0x5A) } else { STROKE_COL },
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(12.0);
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(label).size(10.0).strong().color(if accent_border { ACCENT } else { TEXT_MUTED }));
        ui.label(RichText::new(value).size(24.0).strong().color(color));
    });
}

fn primary_button(label: &str, width: f32) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(Color32::from_rgb(0x26, 0x11, 0x1D)).strong())
        .fill(ACCENT)
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(width, 34.0))
}

fn secondary_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(TEXT_PRIMARY).size(11.5))
        .fill(Color32::from_rgb(0x24, 0x2B, 0x3A))
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(0.0, 30.0))
}

fn secondary_button_full(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(TEXT_PRIMARY).size(11.5))
        .fill(Color32::from_rgb(0x24, 0x2B, 0x3A))
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(220.0, 30.0))
}

fn ghost_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(TEXT_SECONDARY).size(11.5))
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 28.0))
}

fn danger_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(DANGER_FG).strong())
            .fill(DANGER_BG)
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(width, 34.0)),
    )
}

fn apply_visuals(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_DARK;
    v.window_fill = SURFACE;
    v.extreme_bg_color = INPUT_BG;
    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, STROKE_COL);
    v.widgets.inactive.bg_fill = INPUT_BG;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, STROKE_COL);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(v);
}

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("osu! Library Recovery")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([1100.0, 720.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "osu! Library Recovery",
        options,
        Box::new(|cc| Ok(Box::new(RecoveryApp::new(cc)))),
    )
}
