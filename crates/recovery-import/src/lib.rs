use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

use md5::{Digest, Md5};
use recovery_core::{BeatmapMetadata, BeatmapSet, RecoveryItemStatus, RecoveryPaths, TargetClient};
use sha2::Sha256;
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub success: bool,
    pub message: String,
    pub client_invoked: bool,
}

#[derive(Debug, Clone)]
pub struct LazerInstallation {
    pub executable_path: Option<PathBuf>,
    pub data_directory: Option<PathBuf>,
    pub is_installed: bool,
}

#[derive(Debug, Clone)]
pub struct StableInstallation {
    pub executable_path: Option<PathBuf>,
    pub songs_directory: Option<PathBuf>,
    pub is_installed: bool,
}

pub trait ClientImportHandoff: Send + Sync {
    fn handoff_osz(&self, osz_path: &Path) -> ImportResult;
}

pub struct LazerPathDetector;

impl LazerPathDetector {
    pub fn detect(custom_data_dir: Option<&Path>) -> LazerInstallation {
        let exe = Self::find_executable();
        let data = Self::find_data_directory(custom_data_dir);
        let is_installed = exe.as_ref().is_some_and(|p| p.is_file()) || data.is_some();
        LazerInstallation {
            executable_path: exe,
            data_directory: data,
            is_installed,
        }
    }

    fn find_executable() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            if let Some(local) = dirs::data_local_dir() {
                for p in [
                    local.join("osulazer").join("osu!.exe"),
                    local.join("osulazer").join("current").join("osu!.exe"),
                ] {
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let mut candidates = vec![
                PathBuf::from("/usr/bin/osu-lazer"),
                PathBuf::from("/usr/local/bin/osu-lazer"),
                PathBuf::from("/usr/bin/osu!"),
                PathBuf::from("/var/lib/flatpak/exports/bin/sh.ppy.osu"),
            ];
            if let Some(home) = dirs::home_dir() {
                candidates.push(home.join(".local/share/flatpak/exports/bin/sh.ppy.osu"));
                candidates.push(home.join("Applications/osu.AppImage"));
                candidates.push(home.join(".local/bin/osu.AppImage"));
                candidates.push(home.join("osu.AppImage"));
            }
            for c in candidates {
                if c.is_file() {
                    return Some(c);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let mac = PathBuf::from("/Applications/osu!.app/Contents/MacOS/osu!");
            if mac.is_file() {
                return Some(mac);
            }
        }
        None
    }

    fn find_data_directory(custom: Option<&Path>) -> Option<PathBuf> {
        if let Some(c) = custom {
            if c.is_dir() {
                return Some(c.to_path_buf());
            }
        }
        #[cfg(windows)]
        {
            if let Some(roaming) = dirs::config_dir() {
                let p = roaming.join("osu");
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = dirs::home_dir() {
                let p = home.join("Library/Application Support/osu");
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Some(home) = dirs::home_dir() {
                for p in [
                    home.join(".var/app/sh.ppy.osu/data/osu"),
                    home.join(".local/share/osu"),
                ] {
                    if p.is_dir() {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
}

pub struct StablePathDetector;

impl StablePathDetector {
    pub fn detect(custom_path: Option<&Path>) -> StableInstallation {
        if let Some(custom) = custom_path {
            if !custom.as_os_str().is_empty() {
                if !custom.is_dir() {
                    return StableInstallation {
                        executable_path: None,
                        songs_directory: None,
                        is_installed: false,
                    };
                }
                let songs_sub = custom.join("Songs");
                let custom_songs = if songs_sub.is_dir() {
                    Some(songs_sub)
                } else if custom
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("Songs"))
                {
                    Some(custom.to_path_buf())
                } else {
                    None
                };
                let exe = custom.join("osu!.exe");
                if exe.is_file() {
                    return StableInstallation {
                        executable_path: Some(exe),
                        songs_directory: Some(custom_songs.unwrap_or_else(|| custom.join("Songs"))),
                        is_installed: true,
                    };
                }
                if let Some(songs) = custom_songs {
                    return StableInstallation {
                        executable_path: None,
                        songs_directory: Some(songs),
                        is_installed: true,
                    };
                }
                return StableInstallation {
                    executable_path: None,
                    songs_directory: None,
                    is_installed: false,
                };
            }
        }

        #[cfg(windows)]
        {
            if let Some(local) = dirs::data_local_dir() {
                let default_dir = local.join("osu!");
                if default_dir.is_dir() {
                    let exe = default_dir.join("osu!.exe");
                    let songs = default_dir.join("Songs");
                    let has_exe = exe.is_file();
                    let has_songs = songs.is_dir();
                    return StableInstallation {
                        executable_path: has_exe.then_some(exe),
                        songs_directory: Some(songs),
                        is_installed: has_exe || has_songs,
                    };
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(home) = dirs::home_dir() {
                let user = std::env::var("USER").unwrap_or_default();
                let mut candidates = vec![
                    home.join(".wine/drive_c/osu!"),
                    home.join(".local/share/osu-wine/osu!"),
                    home.join("Games/osu-stable/drive_c/osu!"),
                    home.join("Games/osu/drive_c/osu!"),
                ];
                if !user.is_empty() {
                    candidates.push(home.join(format!(".wine/drive_c/users/{user}/AppData/Local/osu!")));
                }
                for dir in candidates {
                    if dir.is_dir() {
                        let exe = dir.join("osu!.exe");
                        let songs = dir.join("Songs");
                        if exe.is_file() || songs.is_dir() {
                            return StableInstallation {
                                executable_path: exe.is_file().then_some(exe),
                                songs_directory: Some(songs),
                                is_installed: true,
                            };
                        }
                    }
                }
            }
        }

        StableInstallation {
            executable_path: None,
            songs_directory: None,
            is_installed: false,
        }
    }
}

pub struct LazerImportHandoff {
    installation: LazerInstallation,
}

impl LazerImportHandoff {
    pub fn new(installation: LazerInstallation) -> Self {
        Self { installation }
    }

    pub fn is_path_safe_from_live_store(&self, target: &Path) -> bool {
        match &self.installation.data_directory {
            Some(dir) => !RecoveryPaths::is_within(target, dir).unwrap_or(true),
            None => true,
        }
    }
}

impl ClientImportHandoff for LazerImportHandoff {
    fn handoff_osz(&self, osz_path: &Path) -> ImportResult {
        if !osz_path.is_file() {
            return ImportResult {
                success: false,
                message: "Package file does not exist.".to_string(),
                client_invoked: false,
            };
        }
        if !self.is_path_safe_from_live_store(osz_path) {
            return ImportResult {
                success: false,
                message: "Safety violation: Target file path overlaps live osu!lazer database or files store.".to_string(),
                client_invoked: false,
            };
        }
        let Some(ref exe) = self.installation.executable_path else {
            return ImportResult {
                success: false,
                message: "osu!lazer executable not found. Use folder output and import the retained package manually.".to_string(),
                client_invoked: false,
            };
        };
        if !self.installation.is_installed || !exe.is_file() {
            return ImportResult {
                success: false,
                message: "osu!lazer executable not found. Use folder output and import the retained package manually.".to_string(),
                client_invoked: false,
            };
        }

        match Command::new(exe).arg(osz_path).spawn() {
            Ok(mut child) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                if let Ok(Some(status)) = child.try_wait() {
                    if !status.success() {
                        return ImportResult {
                            success: false,
                            message: format!(
                                "osu!lazer process exited with code {:?}; import was not submitted successfully.",
                                status.code()
                            ),
                            client_invoked: true,
                        };
                    }
                }
                ImportResult {
                    success: true,
                    message: "Package submitted to osu!lazer; import has not been verified.".to_string(),
                    client_invoked: true,
                }
            }
            Err(e) => ImportResult {
                success: false,
                message: format!("Error during osu!lazer handoff: {e}"),
                client_invoked: false,
            },
        }
    }
}

pub struct StableImportHandoff {
    installation: StableInstallation,
}

impl StableImportHandoff {
    pub fn new(installation: StableInstallation) -> Self {
        Self { installation }
    }
}

impl ClientImportHandoff for StableImportHandoff {
    fn handoff_osz(&self, osz_path: &Path) -> ImportResult {
        if !osz_path.is_file() {
            return ImportResult {
                success: false,
                message: "Package file does not exist.".to_string(),
                client_invoked: false,
            };
        }
        let file_name = osz_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        if let Some(ref songs) = self.installation.songs_directory {
            if let Err(e) = std::fs::create_dir_all(songs) {
                return ImportResult {
                    success: false,
                    message: format!("Failed creating Songs directory: {e}"),
                    client_invoked: false,
                };
            }
            let target = songs.join(&file_name);
            if target.exists() {
                match (sha256_file(osz_path), sha256_file(&target)) {
                    (Ok(a), Ok(b)) if a.eq_ignore_ascii_case(&b) => {}
                    _ => {
                        return ImportResult {
                            success: false,
                            message: format!(
                                "A different package already exists in Songs ({file_name}); it has been preserved."
                            ),
                            client_invoked: false,
                        };
                    }
                }
            } else if let Err(e) = std::fs::copy(osz_path, &target) {
                return ImportResult {
                    success: false,
                    message: format!("Failed copying package to Songs directory: {e}"),
                    client_invoked: false,
                };
            }
            return ImportResult {
                success: true,
                message: format!("Package placed in Songs; client import is not verified: {file_name}"),
                client_invoked: false,
            };
        }

        if let Some(ref exe) = self.installation.executable_path {
            if exe.is_file() {
                let mut cmd = if cfg!(target_os = "linux")
                    && exe
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                {
                    let mut c = Command::new("wine");
                    c.arg(exe);
                    c
                } else {
                    Command::new(exe)
                };
                match cmd.arg(osz_path).spawn() {
                    Ok(mut child) => {
                        std::thread::sleep(std::time::Duration::from_millis(350));
                        if let Ok(Some(status)) = child.try_wait() {
                            if !status.success() {
                                return ImportResult {
                                    success: false,
                                    message: format!("osu! Stable process exited with code {:?}.", status.code()),
                                    client_invoked: true,
                                };
                            }
                        }
                        return ImportResult {
                            success: true,
                            message: "Handed off to osu!.exe process.".to_string(),
                            client_invoked: true,
                        };
                    }
                    Err(e) => {
                        return ImportResult {
                            success: false,
                            message: format!("Failed to launch osu!.exe: {e}"),
                            client_invoked: false,
                        };
                    }
                }
            }
        }

        ImportResult {
            success: false,
            message: "osu! Stable target not found. Use folder output and import the retained package manually.".to_string(),
            client_invoked: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportVerificationSummary {
    pub checked_count: usize,
    pub verified_count: usize,
    pub still_unverified_count: usize,
    pub details: String,
}

pub fn verify_submitted_sets(
    sets: &mut [BeatmapSet],
    target_client: TargetClient,
    storage_path: Option<&Path>,
    ct: &CancellationToken,
) -> Result<ImportVerificationSummary, String> {
    let submitted_indices: Vec<usize> = sets
        .iter()
        .enumerate()
        .filter(|(_, s)| s.recovery_status == RecoveryItemStatus::SubmittedToClient)
        .map(|(i, _)| i)
        .collect();

    if submitted_indices.is_empty() {
        return Ok(ImportVerificationSummary {
            checked_count: 0,
            verified_count: 0,
            still_unverified_count: 0,
            details: "No submitted packages awaiting verification.".to_string(),
        });
    }

    let Some(storage) = storage_path.filter(|p| p.is_dir()) else {
        return Ok(ImportVerificationSummary {
            checked_count: submitted_indices.len(),
            verified_count: 0,
            still_unverified_count: submitted_indices.len(),
            details: "Client storage folder is not available for verification.".to_string(),
        });
    };

    let verified = match target_client {
        TargetClient::Stable => verify_stable(sets, &submitted_indices, storage, ct)?,
        TargetClient::Lazer => verify_lazer(sets, &submitted_indices, storage, ct)?,
    };

    let remaining = submitted_indices.len() - verified;
    let details = if verified > 0 {
        format!(
            "Verified {verified} of {} submitted set(s) from read-only client files.",
            submitted_indices.len()
        )
    } else {
        format!(
            "Could not confirm import for {} submitted set(s) yet. Ensure osu! finished importing and retry.",
            submitted_indices.len()
        )
    };
    Ok(ImportVerificationSummary {
        checked_count: submitted_indices.len(),
        verified_count: verified,
        still_unverified_count: remaining,
        details,
    })
}

fn verify_stable(
    sets: &mut [BeatmapSet],
    indices: &[usize],
    storage: &Path,
    ct: &CancellationToken,
) -> Result<usize, String> {
    let songs = if storage.join("Songs").is_dir() {
        storage.join("Songs")
    } else {
        storage.to_path_buf()
    };
    if !songs.is_dir() {
        return Ok(0);
    }

    let mut extracted_ids: HashSet<i32> = HashSet::new();
    let mut extracted_hashes: HashSet<String> = HashSet::new();

    for entry in WalkDir::new(&songs).follow_links(false).into_iter().filter_map(Result::ok) {
        if ct.is_cancelled() {
            return Err("Import verification cancelled.".to_string());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("osu"))
        {
            continue;
        }
        if entry.metadata().map(|m| m.len() > 16 * 1024 * 1024).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let Ok(meta) = BeatmapMetadata::parse(&String::from_utf8_lossy(&bytes)) else {
            continue;
        };
        let Some(folder) = path.parent() else {
            continue;
        };
        if !has_valid_audio(folder, &meta.audio_filename) {
            continue;
        }
        if meta.set_id > 0 {
            extracted_ids.insert(meta.set_id);
        }
        extracted_hashes.insert(hex::encode(Md5::digest(&bytes)));
    }

    let mut verified = 0;
    for &idx in indices {
        let s = &mut sets[idx];
        let matched = (s.set_id > 0 && extracted_ids.contains(&s.set_id))
            || s.beatmap_checksum
                .as_deref()
                .is_some_and(|h| extracted_hashes.contains(&h.to_ascii_lowercase()));
        if matched {
            s.recovery_status = RecoveryItemStatus::ImportVerified;
            s.has_game_files = true;
            s.failure_reason = None;
            verified += 1;
        }
    }
    Ok(verified)
}

fn verify_lazer(
    sets: &mut [BeatmapSet],
    indices: &[usize],
    storage: &Path,
    ct: &CancellationToken,
) -> Result<usize, String> {
    let files_dir = storage.join("files");
    let logs_dir = storage.join("logs");
    if !files_dir.is_dir() || !logs_dir.is_dir() {
        return Ok(0);
    }

    let mut imported_lines: Vec<String> = Vec::new();
    for entry in WalkDir::new(&logs_dir).follow_links(false).into_iter().filter_map(Result::ok) {
        if ct.is_cancelled() {
            return Err("Import verification cancelled.".to_string());
        }
        if !entry.file_type().is_file()
            || !entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("log"))
        {
            continue;
        }
        if let Ok(f) = File::open(entry.path()) {
            for line in BufReader::new(f).lines().map_while(Result::ok) {
                if line.to_ascii_lowercase().contains("imported ") {
                    imported_lines.push(line);
                }
            }
        }
    }
    if imported_lines.is_empty() {
        return Ok(0);
    }

    let mut present_ids: HashSet<i32> = HashSet::new();
    let mut present_hashes: HashSet<String> = HashSet::new();
    for entry in WalkDir::new(&files_dir).follow_links(false).into_iter().filter_map(Result::ok) {
        if ct.is_cancelled() {
            return Err("Import verification cancelled.".to_string());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if len < 18 || len > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(mut f) = File::open(entry.path()) else {
            continue;
        };
        let mut head = [0u8; 64];
        let Ok(n) = f.read(&mut head) else {
            continue;
        };
        if !String::from_utf8_lossy(&head[..n])
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase()
            .starts_with("osu file format v")
        {
            continue;
        }
        if f.seek(SeekFrom::Start(0)).is_err() {
            continue;
        }
        let mut bytes = Vec::with_capacity(len as usize);
        if f.read_to_end(&mut bytes).is_err() {
            continue;
        }
        if let Ok(meta) = BeatmapMetadata::parse(&String::from_utf8_lossy(&bytes)) {
            if meta.set_id > 0 {
                present_ids.insert(meta.set_id);
            }
            present_hashes.insert(hex::encode(Md5::digest(&bytes)));
        }
    }

    let mut verified = 0;
    for &idx in indices {
        let s = &mut sets[idx];
        let present = (s.set_id > 0 && present_ids.contains(&s.set_id))
            || s.beatmap_checksum
                .as_deref()
                .is_some_and(|h| present_hashes.contains(&h.to_ascii_lowercase()));
        if !present || s.title.trim().is_empty() {
            continue;
        }
        let title_low = s.title.to_ascii_lowercase();
        let artist_low = s.artist.to_ascii_lowercase();
        let logged = imported_lines.iter().any(|line| {
            let l = line.to_ascii_lowercase();
            l.contains(&title_low) && (artist_low.is_empty() || l.contains(&artist_low))
        });
        if logged {
            s.recovery_status = RecoveryItemStatus::ImportVerified;
            s.has_game_files = true;
            s.failure_reason = None;
            verified += 1;
        }
    }
    Ok(verified)
}

fn has_valid_audio(folder: &Path, audio: &str) -> bool {
    if audio.trim().is_empty() || RecoveryPaths::archive_name(audio).is_err() {
        return false;
    }
    let path = folder.join(audio.replace('\\', std::path::MAIN_SEPARATOR_STR));
    RecoveryPaths::is_within(&path, folder).unwrap_or(false)
        && path.is_file()
        && std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false)
}

fn sha256_file(path: &Path) -> Result<String, std::io::Error> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 81920];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
