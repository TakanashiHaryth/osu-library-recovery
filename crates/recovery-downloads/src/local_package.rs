use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use recovery_core::{BeatmapSet, RecoveryPaths};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::validator::{ArchiveValidator, MAX_EXPANDED_BYTES};

const ASSET_EXTENSIONS: &[&str] = &[
    "osu", "osb", "mp3", "ogg", "wav", "flac", "m4a", "aac", "jpg", "jpeg", "png", "bmp", "gif",
    "webp", "avi", "mp4", "mkv", "webm", "flv", "wmv", "m4v", "mov", "m2v", "mpeg", "mpg", "ogv",
];

pub struct LocalPackageBuilder;

impl LocalPackageBuilder {
    pub fn build_from_folder(
        set: &BeatmapSet,
        target_path: &Path,
        strip_video: bool,
        ct: &CancellationToken,
    ) -> Result<(), String> {
        let Some(ref src_str) = set.local_source_directory else {
            return Err("No complete local source is available.".to_string());
        };
        let source = Path::new(src_str);
        RecoveryPaths::require_outside(target_path, &[source]).map_err(|e| e.to_string())?;
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create staging directory: {e}"))?;
        }

        let temp = target_path.with_extension(format!("osz.{}.tmp", Uuid::new_v4().simple()));
        let res = (|| -> Result<(), String> {
            let out_file = File::create(&temp).map_err(|e| format!("Cannot create temp archive: {e}"))?;
            let mut zip = ZipWriter::new(out_file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut total: u64 = 0;

            for entry in WalkDir::new(source).follow_links(false).into_iter().filter_map(Result::ok) {
                if ct.is_cancelled() {
                    return Err("Cancelled.".to_string());
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !ASSET_EXTENSIONS.iter().any(|&a| a == ext) {
                    continue;
                }
                if strip_video && ArchiveValidator::is_video_extension(&ext) {
                    continue;
                }
                if !RecoveryPaths::is_within(path, source).unwrap_or(false) {
                    return Err("A local file points outside its source folder.".to_string());
                }
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                total = total.saturating_add(len);
                if total > MAX_EXPANDED_BYTES {
                    return Err("Local package exceeds the recovery size limit.".to_string());
                }
                let rel = path
                    .strip_prefix(source)
                    .map_err(|e| format!("Path strip error: {e}"))?;
                let archive_name =
                    RecoveryPaths::archive_name(&rel.to_string_lossy()).map_err(|e| e.to_string())?;
                zip.start_file(&archive_name, opts)
                    .map_err(|e| format!("ZIP entry error: {e}"))?;
                let mut src = File::open(path).map_err(|e| format!("Read error: {e}"))?;
                let mut buf = [0u8; 81920];
                loop {
                    let n = src.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    zip.write_all(&buf[..n]).map_err(|e| format!("Write error: {e}"))?;
                }
            }
            zip.finish().map_err(|e| format!("ZIP finish error: {e}"))?;
            let expected = (set.set_id > 0).then_some(set.set_id);
            let validation = ArchiveValidator::validate_osz(&temp, expected, strip_video, None);
            if !validation.is_valid {
                return Err(validation.error_message.unwrap_or_else(|| "Validation failed.".to_string()));
            }
            Ok(())
        })();

        match res {
            Ok(()) => {
                std::fs::rename(&temp, target_path).map_err(|e| format!("Finalize error: {e}"))?;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&temp);
                Err(e)
            }
        }
    }

    pub fn build_from_package(
        source_osz: &Path,
        target_path: &Path,
        expected_set_id: Option<i32>,
        strip_video: bool,
        ct: &CancellationToken,
    ) -> Result<(), String> {
        if let Some(src_dir) = source_osz.parent() {
            RecoveryPaths::require_outside(target_path, &[src_dir]).map_err(|e| e.to_string())?;
        }
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create staging directory: {e}"))?;
        }
        let temp = target_path.with_extension(format!("osz.{}.tmp", Uuid::new_v4().simple()));
        let res = (|| -> Result<(), String> {
            let src_file = File::open(source_osz).map_err(|e| format!("Cannot open local .osz: {e}"))?;
            let mut src_zip = ZipArchive::new(src_file).map_err(|e| format!("Invalid local .osz: {e}"))?;
            let out_file = File::create(&temp).map_err(|e| format!("Cannot create temp .osz: {e}"))?;
            let mut dst_zip = ZipWriter::new(out_file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut total: u64 = 0;

            for i in 0..src_zip.len() {
                if ct.is_cancelled() {
                    return Err("Cancelled.".to_string());
                }
                let mut entry = src_zip.by_index(i).map_err(|e| format!("ZIP read error: {e}"))?;
                let name = RecoveryPaths::archive_name(entry.name()).map_err(|e| e.to_string())?;
                if name.ends_with('/') {
                    continue;
                }
                if strip_video {
                    if let Some(ext) = Path::new(&name).extension().and_then(|s| s.to_str()) {
                        if ArchiveValidator::is_video_extension(ext) {
                            continue;
                        }
                    }
                }
                total = total.saturating_add(entry.size());
                if total > MAX_EXPANDED_BYTES {
                    return Err("Local package exceeds the recovery size limit.".to_string());
                }
                dst_zip.start_file(&name, opts).map_err(|e| format!("ZIP write error: {e}"))?;
                let mut buf = [0u8; 81920];
                loop {
                    let n = entry.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    dst_zip.write_all(&buf[..n]).map_err(|e| format!("Write error: {e}"))?;
                }
            }
            dst_zip.finish().map_err(|e| format!("ZIP finish error: {e}"))?;
            let validation = ArchiveValidator::validate_osz(&temp, expected_set_id, strip_video, None);
            if !validation.is_valid {
                return Err(validation.error_message.unwrap_or_else(|| "Validation failed.".to_string()));
            }
            Ok(())
        })();

        match res {
            Ok(()) => {
                std::fs::rename(&temp, target_path).map_err(|e| format!("Finalize error: {e}"))?;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&temp);
                Err(e)
            }
        }
    }
}
