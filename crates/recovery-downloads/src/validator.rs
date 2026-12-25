use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crc32fast::Hasher as Crc32Hasher;
use md5::{Digest, Md5};
use recovery_core::{BeatmapMetadata, RecoveryPaths};
use sha2::Sha256;
use zip::ZipArchive;

pub const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_EXPANDED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub const MISSING_SET_ID_MESSAGE: &str = "Archive does not contain the requested Beatmap Set ID.";
pub const MISMATCHED_SET_ID_MESSAGE: &str = "Beatmap Set ID does not match the requested set.";
pub const TRUNCATED_ENTRY_MESSAGE: &str = "Archive contains a truncated entry.";

const VIDEO_EXTENSIONS: &[&str] = &[
    "avi", "flv", "mpg", "mp4", "wmv", "m4v", "mpeg", "mov", "webm", "mkv", "m2v", "ogv",
];

#[derive(Debug, Clone)]
pub struct ValidationResult {
    pub is_valid: bool,
    pub error_message: Option<String>,
    pub sha256_hash: Option<String>,
    pub file_size_bytes: u64,
}

impl ValidationResult {
    fn invalid(size: u64, msg: impl Into<String>) -> Self {
        Self {
            is_valid: false,
            error_message: Some(msg.into()),
            sha256_hash: None,
            file_size_bytes: size,
        }
    }
}

pub struct ArchiveValidator;

impl ArchiveValidator {
    pub fn is_video_extension(ext: &str) -> bool {
        let clean = ext.trim_start_matches('.').to_ascii_lowercase();
        VIDEO_EXTENSIONS.iter().any(|&v| v == clean)
    }

    pub fn validate_osz(
        file_path: &Path,
        expected_set_id: Option<i32>,
        require_no_video: bool,
        official_beatmap_checksums: Option<&HashSet<String>>,
    ) -> ValidationResult {
        if !file_path.is_file() {
            return ValidationResult::invalid(0, "File does not exist.");
        }
        let size = match std::fs::metadata(file_path) {
            Ok(m) => m.len(),
            Err(e) => return ValidationResult::invalid(0, format!("Cannot read file metadata: {e}")),
        };
        if size == 0 {
            return ValidationResult::invalid(0, "File is empty (0 bytes).");
        }
        if size > MAX_PACKAGE_BYTES {
            return ValidationResult::invalid(size, "Package exceeds the 1 GiB recovery size limit.");
        }

        let mut file = match File::open(file_path) {
            Ok(f) => f,
            Err(e) => return ValidationResult::invalid(size, format!("Archive is unreadable: {e}")),
        };

        let mut header = vec![0u8; size.min(512) as usize];
        let read = match file.read(&mut header) {
            Ok(n) => n,
            Err(e) => return ValidationResult::invalid(size, format!("Archive is unreadable: {e}")),
        };
        let header_text = String::from_utf8_lossy(&header[..read]);
        let trimmed = header_text.trim_start();
        let low = trimmed.to_ascii_lowercase();
        if low.starts_with("<!doctype html") || low.starts_with("<html") || low.contains("<head>") {
            return ValidationResult::invalid(size, "Response is an HTML error page, not a valid .osz archive.");
        }
        if read < 4 || header[0] != 0x50 || header[1] != 0x4b || header[2] != 0x03 || header[3] != 0x04 {
            return ValidationResult::invalid(size, "File does not have a valid ZIP magic header.");
        }
        if let Err(e) = file.seek(SeekFrom::Start(0)) {
            return ValidationResult::invalid(size, format!("Archive seek error: {e}"));
        }

        {
            let mut zip = match ZipArchive::new(&mut file) {
                Ok(z) => z,
                Err(e) => return ValidationResult::invalid(size, format!("Archive is corrupted or unreadable: {e}")),
            };
            if zip.len() > 20_000 {
                return ValidationResult::invalid(size, "Archive contains too many files.");
            }

            let mut entries_sizes: HashMap<String, u64> = HashMap::new();
            let mut beatmaps: Vec<(String, BeatmapMetadata, String)> = Vec::new();
            let mut total_expanded: u64 = 0;

            for i in 0..zip.len() {
                let mut entry = match zip.by_index(i) {
                    Ok(e) => e,
                    Err(e) => return ValidationResult::invalid(size, format!("Archive is corrupted or unreadable: {e}")),
                };
                let name = match RecoveryPaths::archive_name(entry.name()) {
                    Ok(n) => n,
                    Err(e) => return ValidationResult::invalid(size, e.to_string()),
                };
                if require_no_video {
                    if let Some(ext) = Path::new(&name).extension().and_then(|s| s.to_str()) {
                        if Self::is_video_extension(ext) {
                            return ValidationResult::invalid(
                                size,
                                "No Video was requested, but the package still contains a video file. Package was rejected.",
                            );
                        }
                    }
                }
                if entry.unix_mode().is_some_and(|m| (m & 0o170000) == 0o120000) {
                    return ValidationResult::invalid(size, "Archive contains a symbolic link.");
                }
                let key = name.to_ascii_lowercase();
                let declared_size = entry.size();
                if entries_sizes.insert(key, declared_size).is_some() {
                    return ValidationResult::invalid(size, "Archive contains duplicate file paths.");
                }
                total_expanded = total_expanded.saturating_add(declared_size);
                if declared_size > MAX_EXPANDED_BYTES || total_expanded > MAX_EXPANDED_BYTES {
                    return ValidationResult::invalid(size, "Archive exceeds the 4 GiB expanded size limit.");
                }
                if name.ends_with('/') {
                    continue;
                }

                let is_beatmap = name.to_ascii_lowercase().ends_with(".osu");
                if is_beatmap && declared_size > 16 * 1024 * 1024 {
                    return ValidationResult::invalid(size, "Beatmap exceeds the 16 MiB metadata limit.");
                }

                let mut metadata_buf = if is_beatmap {
                    Vec::with_capacity(declared_size as usize)
                } else {
                    Vec::new()
                };
                let mut buf = [0u8; 81920];
                let mut bytes_read: u64 = 0;
                let mut crc = Crc32Hasher::new();
                loop {
                    match entry.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            bytes_read += n as u64;
                            if bytes_read > declared_size || bytes_read > MAX_EXPANDED_BYTES {
                                return ValidationResult::invalid(size, "Archive entry exceeds its declared size.");
                            }
                            crc.update(&buf[..n]);
                            if is_beatmap {
                                metadata_buf.extend_from_slice(&buf[..n]);
                            }
                        }
                        Err(e) => {
                            return ValidationResult::invalid(
                                size,
                                format!("Archive is corrupted or unreadable: {e}"),
                            );
                        }
                    }
                }
                if bytes_read != declared_size {
                    return ValidationResult::invalid(size, TRUNCATED_ENTRY_MESSAGE);
                }
                if crc.finalize() != entry.crc32() {
                    return ValidationResult::invalid(size, "Archive entry checksum does not match its contents.");
                }
                if is_beatmap {
                    let meta = match BeatmapMetadata::parse(&String::from_utf8_lossy(&metadata_buf)) {
                        Ok(m) => m,
                        Err(e) => return ValidationResult::invalid(size, format!("Archive is corrupted or unreadable: {e}")),
                    };
                    let checksum = hex::encode(Md5::digest(&metadata_buf));
                    beatmaps.push((name, meta, checksum));
                }
            }

            if beatmaps.is_empty() {
                return ValidationResult::invalid(size, "Archive contains no .osu beatmap files.");
            }

            let official_identity_matches = official_beatmap_checksums.is_some_and(|official| {
                beatmaps
                    .iter()
                    .all(|(_, _, cs)| official.contains(&cs.to_ascii_lowercase()))
            });

            for (name, meta, _) in &beatmaps {
                if let Some(exp) = expected_set_id {
                    if meta.set_id > 0 && meta.set_id != exp && !official_identity_matches {
                        return ValidationResult::invalid(size, MISMATCHED_SET_ID_MESSAGE);
                    }
                }
                if meta.audio_filename.trim().is_empty() {
                    return ValidationResult::invalid(size, "Beatmap has no audio filename.");
                }
                let parent = match name.rfind('/') {
                    Some(idx) => &name[..=idx],
                    None => "",
                };
                let audio_name = match RecoveryPaths::archive_name(&format!("{parent}{}", meta.audio_filename)) {
                    Ok(a) => a.to_ascii_lowercase(),
                    Err(e) => return ValidationResult::invalid(size, e.to_string()),
                };
                match entries_sizes.get(&audio_name) {
                    Some(&len) if len > 0 => {}
                    _ => return ValidationResult::invalid(size, "Required audio file is missing or empty."),
                }
            }

            if let Some(exp) = expected_set_id {
                if beatmaps.iter().all(|(_, m, _)| m.set_id != exp) && !official_identity_matches {
                    return ValidationResult::invalid(size, MISSING_SET_ID_MESSAGE);
                }
            }
        }

        if let Err(e) = file.seek(SeekFrom::Start(0)) {
            return ValidationResult::invalid(size, format!("SHA-256 seek error: {e}"));
        }
        let mut sha = Sha256::new();
        let mut buf = [0u8; 81920];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => sha.update(&buf[..n]),
                Err(e) => return ValidationResult::invalid(size, format!("SHA-256 read error: {e}")),
            }
        }

        ValidationResult {
            is_valid: true,
            error_message: None,
            sha256_hash: Some(hex::encode(sha.finalize())),
            file_size_bytes: size,
        }
    }
}
