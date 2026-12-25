use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use chrono::Utc;
use recovery_core::{BeatmapSet, RecoveryItemStatus};
use serde_json::json;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub struct ManifestGenerator;

impl ManifestGenerator {
    pub fn generate_json_manifest(sets: &[BeatmapSet], username: &str) -> String {
        let entries: Vec<serde_json::Value> = sets
            .iter()
            .map(|s| {
                let redacted_evidence: Vec<serde_json::Value> = s
                    .evidence
                    .iter()
                    .map(|e| {
                        let ref_path = Path::new(&e.source_reference);
                        let safe_ref = if ref_path.is_absolute() {
                            ref_path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string()
                        } else {
                            e.source_reference.clone()
                        };
                        json!({
                            "Level": e.level as u8,
                            "SourceType": e.source_type,
                            "SourceReference": safe_ref,
                            "PlayCount": e.play_count,
                            "DiscoveredAt": e.discovered_at.to_rfc3339(),
                        })
                    })
                    .collect();
                json!({
                    "SetId": s.set_id,
                    "LocalId": s.local_id,
                    "Artist": s.artist,
                    "Title": s.title,
                    "Mapper": s.mapper,
                    "Status": s.status,
                    "HasVideo": s.has_video,
                    "OfficialUrl": s.official_url(),
                    "TotalPlayCount": s.total_play_count(),
                    "BeatmapChecksum": s.beatmap_checksum,
                    "Difficulties": s.difficulties,
                    "Evidence": redacted_evidence,
                    "LocalState": format!("{:?}", s.local_state),
                    "EvidenceLevel": format!("{:?}", s.overall_evidence_level()),
                    "IsSelected": s.is_selected,
                    "RequestedVariant": format!("{:?}", s.requested_variant),
                    "RecoveryStatus": format!("{:?}", s.recovery_status),
                    "Sha256Hash": s.sha256_hash,
                    "PackageFile": s.safe_package_file_name(),
                })
            })
            .collect();

        let manifest = json!({
            "SchemaVersion": 1,
            "GeneratedAt": Utc::now().to_rfc3339(),
            "Username": username,
            "TotalSets": sets.len(),
            "Sets": entries,
        });
        serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn generate_csv_manifest(sets: &[BeatmapSet]) -> String {
        let mut out = String::from(
            "SetId,Artist,Title,Mapper,Status,HasVideo,OfficialUrl,TotalPlayCount,EvidenceLevel,Variant,RecoveryStatus,Sha256\n",
        );
        for s in sets {
            out.push_str(&format!(
                "{},\"{}\",\"{}\",\"{}\",{},{},\"{}\",{},{:?},{:?},{:?},{}\n",
                s.set_id,
                escape_csv(&s.artist),
                escape_csv(&s.title),
                escape_csv(&s.mapper),
                s.status,
                s.has_video,
                s.official_url(),
                s.total_play_count(),
                s.overall_evidence_level(),
                s.requested_variant,
                s.recovery_status,
                s.sha256_hash.as_deref().unwrap_or("")
            ));
        }
        out
    }

    pub fn generate_report(sets: &[BeatmapSet], username: &str) -> String {
        let count = |st: RecoveryItemStatus| sets.iter().filter(|s| s.recovery_status == st).count();
        let mut out = String::new();
        out.push_str("==================================================\n");
        out.push_str("        BEATMAP LIBRARY RECOVERY REPORT           \n");
        out.push_str("==================================================\n");
        out.push_str(&format!("Account: {username}\n"));
        out.push_str(&format!("Generated: {} UTC\n", Utc::now().format("%Y-%m-%d %H:%M:%S")));
        out.push_str(&format!("Total Discovered Sets: {}\n", sets.len()));
        out.push_str(&format!("Selected Sets: {}\n", sets.iter().filter(|s| s.is_selected).count()));
        out.push_str(&format!("Completed: {}\n", count(RecoveryItemStatus::Completed)));
        out.push_str(&format!(
            "Submitted to client (not verified): {}\n",
            count(RecoveryItemStatus::SubmittedToClient)
        ));
        out.push_str(&format!("Import verified: {}\n", count(RecoveryItemStatus::ImportVerified)));
        out.push_str(&format!("Cancelled: {}\n", count(RecoveryItemStatus::Cancelled)));
        out.push_str(&format!("Skipped: {}\n", count(RecoveryItemStatus::Skipped)));
        out.push_str(&format!("Unavailable: {}\n", count(RecoveryItemStatus::Unavailable)));
        out.push_str(&format!("Failed: {}\n", count(RecoveryItemStatus::Failed)));
        out.push_str("--------------------------------------------------\n\n");

        for s in sets {
            out.push_str(&format!(
                "[{:?}] ID: {} | {} - {} ({})\n",
                s.recovery_status, s.set_id, s.artist, s.title, s.mapper
            ));
            out.push_str(&format!(
                "  URL: {} | Evidence: {:?} | Plays: {}\n",
                s.official_url(),
                s.overall_evidence_level(),
                s.total_play_count()
            ));
            if let Some(ref reason) = s.failure_reason {
                if !reason.is_empty() {
                    out.push_str(&format!("  Reason: {reason}\n"));
                }
            }
            if let Some(ref hash) = s.sha256_hash {
                if !hash.is_empty() {
                    out.push_str(&format!("  SHA256: {hash}\n"));
                }
            }
            out.push('\n');
        }
        out
    }
}

pub struct ZipBundleGenerator;

impl ZipBundleGenerator {
    pub fn build_bundle(
        target_zip_path: &Path,
        username: &str,
        packages: &[(BeatmapSet, std::path::PathBuf)],
        all_sets: &[BeatmapSet],
    ) -> Result<(), String> {
        if target_zip_path.exists() {
            return Err("Bundle destination already exists; choose a new filename.".to_string());
        }
        if let Some(parent) = target_zip_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create bundle directory: {e}"))?;
        }
        let temp_path = target_zip_path.with_extension(format!("zip.{}.tmp", Uuid::new_v4().simple()));
        let res = (|| -> Result<(), String> {
            let file = File::create(&temp_path).map_err(|e| format!("Cannot create temp bundle: {e}"))?;
            let mut zip = ZipWriter::new(file);
            let store_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            let deflate_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            let mut checksums = String::new();
            for (set, local_path) in packages {
                if !local_path.is_file() {
                    continue;
                }
                let entry_name = format!("beatmaps/{}", set.safe_package_file_name());
                zip.start_file(&entry_name, store_opts)
                    .map_err(|e| format!("ZIP entry error: {e}"))?;
                let mut src = File::open(local_path).map_err(|e| format!("Cannot read staged package: {e}"))?;
                let mut buf = [0u8; 81920];
                loop {
                    let n = src.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    zip.write_all(&buf[..n]).map_err(|e| format!("ZIP write error: {e}"))?;
                }
                if let Some(ref hash) = set.sha256_hash {
                    if !hash.is_empty() {
                        checksums.push_str(&format!("{hash}  {entry_name}\n"));
                    }
                }
            }

            for (name, content) in [
                ("manifest.json", ManifestGenerator::generate_json_manifest(all_sets, username)),
                ("manifest.csv", ManifestGenerator::generate_csv_manifest(all_sets)),
                ("checksums.sha256", checksums),
                ("recovery-report.txt", ManifestGenerator::generate_report(all_sets, username)),
            ] {
                zip.start_file(name, deflate_opts)
                    .map_err(|e| format!("ZIP text entry error: {e}"))?;
                zip.write_all(content.as_bytes())
                    .map_err(|e| format!("ZIP text write error: {e}"))?;
            }

            zip.finish().map_err(|e| format!("ZIP finish error: {e}"))?;
            Ok(())
        })();

        match res {
            Ok(()) => {
                std::fs::rename(&temp_path, target_zip_path)
                    .map_err(|e| format!("Cannot finalize bundle: {e}"))?;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&temp_path);
                Err(e)
            }
        }
    }
}

fn escape_csv(text: &str) -> String {
    let mut s = text.to_string();
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        s.insert(0, '\'');
    }
    s.replace('"', "\"\"")
}
