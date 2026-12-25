use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use chrono::{DateTime, Datelike, Utc};
use md5::{Digest, Md5};
use recovery_core::{
    deduplicate, BeatmapDifficulty, BeatmapMetadata, BeatmapSet, EvidenceLevel, EvidenceRecord,
    LocalFileState, RecoveryPaths,
};
use regex::Regex;
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

use crate::artefacts::LocalBeatmapRecord;

#[derive(Debug, Default)]
pub struct LocalLibraryScanResult {
    pub discovered_beatmaps: Vec<LocalBeatmapRecord>,
    pub recovery_candidates: Vec<BeatmapSet>,
    pub estimated_added_at_by_set_id: HashMap<i32, DateTime<Utc>>,
    pub warnings: Vec<String>,
    pub files_scanned: usize,
    pub beatmap_files_found: usize,
}

pub fn scan_installed_library<F>(
    storage_path: &Path,
    on_progress: F,
    ct: &CancellationToken,
) -> Result<LocalLibraryScanResult, String>
where
    F: FnMut(String),
{
    scan_internal(storage_path, false, on_progress, ct)
}

pub fn scan_stable_library<F>(
    stable_path: &Path,
    on_progress: F,
    ct: &CancellationToken,
) -> Result<LocalLibraryScanResult, String>
where
    F: FnMut(String),
{
    scan_internal(stable_path, true, on_progress, ct)
}

fn scan_internal<F>(
    storage_path: &Path,
    stable: bool,
    mut on_progress: F,
    ct: &CancellationToken,
) -> Result<LocalLibraryScanResult, String>
where
    F: FnMut(String),
{
    let mut result = LocalLibraryScanResult::default();
    if !storage_path.is_dir() {
        return Ok(result);
    }

    let source = if stable {
        let songs = storage_path.join("Songs");
        if songs.is_dir() {
            songs
        } else {
            storage_path.to_path_buf()
        }
    } else {
        storage_path.join("files")
    };

    if source.is_dir() {
        for entry in WalkDir::new(&source).follow_links(false).into_iter().filter_map(Result::ok) {
            if ct.is_cancelled() {
                return Err("Library scan cancelled.".to_string());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if stable {
                if !path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("osu"))
                {
                    continue;
                }
            }

            result.files_scanned += 1;
            if result.files_scanned % 200 == 0 {
                on_progress(format!(
                    "Checked {} files; found {} beatmaps.",
                    result.files_scanned, result.beatmap_files_found
                ));
            }

            let file_len = match entry.metadata() {
                Ok(m) => m.len(),
                Err(e) => {
                    result.warnings.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
                    continue;
                }
            };
            if !stable && (file_len < 18 || file_len > 16 * 1024 * 1024) {
                continue;
            }
            if file_len > 16 * 1024 * 1024 {
                result.warnings.push(format!(
                    "{}: Beatmap metadata exceeds the 16 MiB scan limit.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
                continue;
            }

            let mut file = match File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    result.warnings.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
                    continue;
                }
            };

            let mut header = [0u8; 64];
            let read = match file.read(&mut header) {
                Ok(n) => n,
                Err(e) => {
                    result.warnings.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
                    continue;
                }
            };
            let header_text = String::from_utf8_lossy(&header[..read]);
            if !header_text
                .trim_start_matches('\u{feff}')
                .to_ascii_lowercase()
                .starts_with("osu file format v")
            {
                continue;
            }

            if file.seek(SeekFrom::Start(0)).is_err() {
                continue;
            }
            let mut raw_bytes = Vec::with_capacity(file_len as usize);
            if let Err(e) = file.read_to_end(&mut raw_bytes) {
                result.warnings.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
                continue;
            }
            let content = String::from_utf8_lossy(&raw_bytes);
            let metadata = match BeatmapMetadata::parse(&content) {
                Ok(m) => m,
                Err(e) => {
                    result.warnings.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy()));
                    continue;
                }
            };
            let hash = hex::encode(Md5::digest(&raw_bytes));
            let added = estimated_added_at(path);
            let dir = path.parent().unwrap_or(storage_path);
            let issue = if stable {
                check_audio(dir, &metadata.audio_filename)
            } else {
                Some("Files found in hashed storage; asset mapping and client import are not verified.".to_string())
            };

            let set_id = metadata.set_id.max(0);
            let can_package = stable && issue.is_none();
            let candidate = BeatmapSet {
                set_id,
                local_id: hash.clone(),
                beatmap_checksum: Some(hash.clone()),
                has_game_files: true,
                title: metadata.title.clone(),
                artist: metadata.artist.clone(),
                mapper: metadata.mapper.clone(),
                status: "local".to_string(),
                estimated_local_added_at: added,
                local_state: if can_package {
                    LocalFileState::PackageAvailable
                } else {
                    LocalFileState::LocalFilesFound
                },
                local_source_directory: can_package.then(|| dir.to_string_lossy().to_string()),
                local_issue: issue,
                difficulties: vec![BeatmapDifficulty {
                    beatmap_id: metadata.beatmap_id,
                    version: metadata.version.clone(),
                    star_rating: 0.0,
                    ruleset_id: metadata.ruleset_id,
                }],
                evidence: vec![EvidenceRecord {
                    level: EvidenceLevel::ConfirmedLocal,
                    source_type: "osu-file".to_string(),
                    source_reference: path.to_string_lossy().to_string(),
                    play_count: None,
                    discovered_at: Utc::now(),
                }],
                ..Default::default()
            };

            result.recovery_candidates.push(candidate);
            result.beatmap_files_found += 1;
            result.discovered_beatmaps.push(LocalBeatmapRecord {
                set_id,
                beatmap_id: metadata.beatmap_id,
                title: metadata.title,
                artist: metadata.artist,
                version: metadata.version,
                md5_hash: Some(hash),
                source_file: path.to_string_lossy().to_string(),
                estimated_added_at: added,
            });
            if set_id > 0 {
                if let Some(ts) = added {
                    result
                        .estimated_added_at_by_set_id
                        .entry(set_id)
                        .and_modify(|existing| {
                            if ts < *existing {
                                *existing = ts;
                            }
                        })
                        .or_insert(ts);
                }
            }
        }
    }

    // Read-only URL reference scan in client.realm (evidence only, never proves installed)
    let realm_path = storage_path.join("client.realm");
    if !stable && realm_path.is_file() {
        if let Ok(mut file) = File::open(&realm_path) {
            let re = Regex::new(r"beatmapsets/(\d{1,10})").expect("valid regex");
            let mut buf = vec![0u8; 64 * 1024];
            let mut carry = String::new();
            let mut ids: HashSet<i32> = HashSet::new();
            loop {
                if ct.is_cancelled() {
                    return Err("Library scan cancelled.".to_string());
                }
                let read = match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) => {
                        result.warnings.push(format!("Realm references: {e}"));
                        break;
                    }
                };
                let chunk: String = buf[..read]
                    .iter()
                    .map(|&b| if b.is_ascii() { b as char } else { ' ' })
                    .collect();
                let text = format!("{carry}{chunk}");
                for cap in re.captures_iter(&text) {
                    let m = cap.get(0).unwrap();
                    if m.end() < text.len() {
                        if let Ok(id) = cap[1].parse::<i32>() {
                            if id > 0 {
                                ids.insert(id);
                            }
                        }
                    }
                }
                let keep = text.len().min(40);
                carry = text[text.len() - keep..].to_string();
            }
            for cap in re.captures_iter(&carry) {
                if let Ok(id) = cap[1].parse::<i32>() {
                    if id > 0 {
                        ids.insert(id);
                    }
                }
            }
            let realm_str = realm_path.to_string_lossy().to_string();
            for id in ids {
                result.recovery_candidates.push(BeatmapSet {
                    set_id: id,
                    title: format!("Referenced set {id}"),
                    local_issue: Some("Reference found in Realm; package and import not verified.".to_string()),
                    evidence: vec![EvidenceRecord {
                        level: EvidenceLevel::ProbableLocal,
                        source_type: "realm-reference".to_string(),
                        source_reference: realm_str.clone(),
                        play_count: None,
                        discovered_at: Utc::now(),
                    }],
                    ..Default::default()
                });
            }
        }
    }

    let merged = deduplicate(std::mem::take(&mut result.recovery_candidates));
    let count = merged.len();
    result.recovery_candidates = merged;
    on_progress(format!(
        "Found {count} recovery candidates ({} warnings). Import is not verified.",
        result.warnings.len()
    ));
    Ok(result)
}

fn check_audio(directory: &Path, audio: &str) -> Option<String> {
    if audio.trim().is_empty() {
        return Some("Audio filename is missing from the beatmap.".to_string());
    }
    if RecoveryPaths::archive_name(audio).is_err() {
        return Some("Audio path is unsafe.".to_string());
    }
    let rel = audio.replace('\\', std::path::MAIN_SEPARATOR_STR);
    let candidate = directory.join(rel);
    match RecoveryPaths::is_within(&candidate, directory) {
        Ok(true) => {}
        _ => return Some("Audio path points outside the beatmap folder.".to_string()),
    }
    if candidate.is_file() && std::fs::metadata(&candidate).map(|m| m.len() > 0).unwrap_or(false) {
        None
    } else {
        Some("Required audio file is missing or empty.".to_string())
    }
}

fn estimated_added_at(path: &Path) -> Option<DateTime<Utc>> {
    let meta = std::fs::metadata(path).ok()?;
    let created = meta.created().or_else(|_| meta.modified()).ok()?;
    let dt: DateTime<Utc> = created.into();
    if dt.year() >= 2000 && dt <= Utc::now() + chrono::Duration::days(1) {
        Some(dt)
    } else {
        None
    }
}
