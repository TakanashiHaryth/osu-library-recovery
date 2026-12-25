use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use recovery_core::{BeatmapDifficulty, BeatmapSet, EvidenceLevel, EvidenceRecord};
use regex::Regex;
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct LocalBeatmapRecord {
    pub set_id: i32,
    pub beatmap_id: i32,
    pub title: String,
    pub artist: String,
    pub version: String,
    pub md5_hash: Option<String>,
    pub source_file: String,
    pub estimated_added_at: Option<DateTime<Utc>>,
}

pub fn scan_logs<F>(
    logs_path: &Path,
    mut on_progress: F,
    ct: &CancellationToken,
) -> Result<Vec<BeatmapSet>, String>
where
    F: FnMut(String),
{
    let mut discovered: HashMap<i32, BeatmapSet> = HashMap::new();
    let files: Vec<PathBuf> = if logs_path.is_file() {
        vec![logs_path.to_path_buf()]
    } else if logs_path.is_dir() {
        WalkDir::new(logs_path)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_type().is_file()
                    && e.path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("log"))
            })
            .map(|e| e.into_path())
            .collect()
    } else {
        return Ok(Vec::new());
    };

    let url_re = Regex::new(r"(?i)beatmapsets/(\d+)").expect("valid regex");
    let kv_re = Regex::new(r"(?i)(?:beatmapset|set_id)\s*[:=]\s*(\d+)").expect("valid regex");

    for log_file in files {
        if ct.is_cancelled() {
            return Err("Log scan cancelled.".to_string());
        }
        let name = log_file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        on_progress(format!("Scanning log file: {name}"));

        let Ok(file) = File::open(&log_file) else {
            continue;
        };
        let reader = BufReader::new(file);
        for line in reader.lines().map_while(Result::ok) {
            if ct.is_cancelled() {
                return Err("Log scan cancelled.".to_string());
            }
            for re in [&url_re, &kv_re] {
                for cap in re.captures_iter(&line) {
                    if let Ok(id) = cap[1].parse::<i32>() {
                        if id > 0 {
                            discovered.entry(id).or_insert_with(|| BeatmapSet {
                                set_id: id,
                                title: format!("Discovered Set {id}"),
                                artist: "Local Evidence".to_string(),
                                mapper: "Unknown".to_string(),
                                status: "discovered".to_string(),
                                evidence: vec![EvidenceRecord {
                                    level: EvidenceLevel::ProbableLocal,
                                    source_type: "log".to_string(),
                                    source_reference: format!("Log: {name}"),
                                    play_count: None,
                                    discovered_at: Utc::now(),
                                }],
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }
    }

    on_progress(format!(
        "Log scan completed: found {} sets referenced in logs.",
        discovered.len()
    ));
    Ok(discovered.into_values().collect())
}

pub fn scan_replays(replays_path: &Path, ct: &CancellationToken) -> Result<Vec<LocalBeatmapRecord>, String> {
    let files: Vec<PathBuf> = if replays_path.is_file() {
        vec![replays_path.to_path_buf()]
    } else if replays_path.is_dir() {
        WalkDir::new(replays_path)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_type().is_file()
                    && e.path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("osr"))
            })
            .map(|e| e.into_path())
            .collect()
    } else {
        return Ok(Vec::new());
    };

    let mut results = Vec::new();
    for path in files {
        if ct.is_cancelled() {
            return Err("Replay scan cancelled.".to_string());
        }
        let Ok(mut f) = File::open(&path) else {
            continue;
        };
        let mut header = [0u8; 5];
        if f.read_exact(&mut header).is_err() {
            continue;
        }
        let Ok(beatmap_hash) = read_osu_string(&mut f) else {
            continue;
        };
        let player_name = read_osu_string(&mut f).unwrap_or_default();
        if beatmap_hash.len() == 32 && beatmap_hash.chars().all(|c| c.is_ascii_hexdigit()) {
            results.push(LocalBeatmapRecord {
                set_id: 0,
                beatmap_id: 0,
                title: format!("Replay ({player_name})"),
                artist: "Local Replay".to_string(),
                version: String::new(),
                md5_hash: Some(beatmap_hash.to_ascii_lowercase()),
                source_file: path.to_string_lossy().to_string(),
                estimated_added_at: None,
            });
        }
    }
    Ok(results)
}

pub fn scan_manifest_json(manifest_path: &Path) -> Result<Vec<BeatmapSet>, String> {
    if !manifest_path.is_file() {
        return Ok(Vec::new());
    }
    let len = std::fs::metadata(manifest_path)
        .map_err(|e| format!("Cannot stat manifest: {e}"))?
        .len();
    if len > 16 * 1024 * 1024 {
        return Err("Manifest exceeds the 16 MiB limit.".to_string());
    }
    let json = std::fs::read_to_string(manifest_path)
        .map_err(|e| format!("Cannot read recovery manifest: {e}"))?;
    let root: serde_json::Value =
        serde_json::from_str(&json).map_err(|e| format!("Cannot read recovery manifest: {e}"))?;

    if let Some(ver) = root.get("SchemaVersion").and_then(|v| v.as_i64()) {
        if ver != 1 {
            return Err("Unsupported manifest schema version.".to_string());
        }
    }

    let sets_arr = root
        .get("Sets")
        .or_else(|| root.get("requested_sets"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Manifest contains no supported set list.".to_string())?;

    let file_name = manifest_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let mut results = Vec::new();
    for item in sets_arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let is_current = obj.contains_key("SetId");
        let id_val = if is_current {
            obj.get("SetId")
        } else {
            obj.get("set_id")
        };
        let Some(set_id) = id_val.and_then(|v| v.as_i64()).and_then(|v| i32::try_from(v).ok()) else {
            continue;
        };
        if set_id < 0 {
            continue;
        }
        let text = |cur: &str, leg: &str| -> String {
            obj.get(if is_current { cur } else { leg })
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let local_id = text("LocalId", "local_id");
        if set_id == 0
            && (local_id.is_empty()
                || local_id.len() > 128
                || !local_id.chars().all(|c| c.is_ascii_alphanumeric()))
        {
            continue;
        }

        let mut set = BeatmapSet {
            set_id,
            artist: text("Artist", "artist"),
            title: text("Title", "title"),
            mapper: text("Mapper", "mapper"),
            status: text("Status", "status"),
            evidence: vec![EvidenceRecord {
                level: EvidenceLevel::ConfirmedLocal,
                source_type: "manifest".to_string(),
                source_reference: format!("Manifest: {file_name}"),
                play_count: None,
                discovered_at: Utc::now(),
            }],
            ..Default::default()
        };
        if !local_id.is_empty() {
            set.local_id = local_id;
        }
        let checksum = text("BeatmapChecksum", "beatmap_checksum");
        if !checksum.is_empty() {
            set.beatmap_checksum = Some(checksum);
        }

        if let Some(diffs) = obj.get("Difficulties").and_then(|v| v.as_array()) {
            for d in diffs {
                let bid = d.get("BeatmapId").or_else(|| d.get("beatmap_id")).and_then(|v| v.as_i64()).unwrap_or(-1);
                let mode = d.get("RulesetId").or_else(|| d.get("ruleset_id")).and_then(|v| v.as_i64()).unwrap_or(-1);
                if bid >= 0 && (0..=3).contains(&mode) {
                    set.difficulties.push(BeatmapDifficulty {
                        beatmap_id: bid as i32,
                        version: d.get("Version").or_else(|| d.get("version")).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                        star_rating: d.get("StarRating").or_else(|| d.get("star_rating")).and_then(|v| v.as_f64()).unwrap_or(0.0),
                        ruleset_id: mode as i32,
                    });
                }
            }
        }

        if let Some(evs) = obj.get("Evidence").and_then(|v| v.as_array()) {
            let mut parsed_evs = Vec::new();
            for e in evs {
                let src_type = e.get("SourceType").or_else(|| e.get("source_type")).and_then(|v| v.as_str());
                let src_ref = e.get("SourceReference").or_else(|| e.get("source_reference")).and_then(|v| v.as_str());
                let play_count = e.get("PlayCount").or_else(|| e.get("play_count")).and_then(|v| v.as_i64()).map(|v| v as i32);
                if let (Some(st), Some(sr)) = (src_type, src_ref) {
                    if play_count.is_none_or(|p| p >= 0) {
                        let level = parse_evidence_level(e.get("Level").or_else(|| e.get("level")));
                        let discovered_at = e
                            .get("DiscoveredAt")
                            .or_else(|| e.get("discovered_at"))
                            .and_then(|v| v.as_str())
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(Utc::now);
                        parsed_evs.push(EvidenceRecord {
                            level,
                            source_type: st.to_string(),
                            source_reference: sr.to_string(),
                            play_count,
                            discovered_at,
                        });
                    }
                }
            }
            if !parsed_evs.is_empty() {
                set.evidence = parsed_evs;
            }
        }
        // Imported manifests are evidence only; paths and installed/recovery state are never trusted.
        results.push(set);
    }

    Ok(results)
}

fn parse_evidence_level(val: Option<&serde_json::Value>) -> EvidenceLevel {
    match val {
        Some(serde_json::Value::Number(n)) => match n.as_i64() {
            Some(3) => EvidenceLevel::ConfirmedOnline,
            Some(2) => EvidenceLevel::ConfirmedLocal,
            Some(1) => EvidenceLevel::ProbableLocal,
            _ => EvidenceLevel::Unresolved,
        },
        Some(serde_json::Value::String(s)) => match s.as_str() {
            "ConfirmedOnline" => EvidenceLevel::ConfirmedOnline,
            "ConfirmedLocal" => EvidenceLevel::ConfirmedLocal,
            "ProbableLocal" => EvidenceLevel::ProbableLocal,
            _ => EvidenceLevel::Unresolved,
        },
        _ => EvidenceLevel::ConfirmedLocal,
    }
}

fn read_osu_string<R: Read>(reader: &mut R) -> Result<String, std::io::Error> {
    let mut flag = [0u8; 1];
    reader.read_exact(&mut flag)?;
    if flag[0] == 0 {
        return Ok(String::new());
    }
    if flag[0] != 0x0b {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid replay string marker.",
        ));
    }
    let mut len: usize = 0;
    let mut shift = 0u32;
    loop {
        let mut b = [0u8; 1];
        reader.read_exact(&mut b)?;
        len |= ((b[0] & 0x7f) as usize) << shift;
        if (b[0] & 0x80) == 0 {
            break;
        }
        shift += 7;
        if shift >= 28 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ULEB128 overflow.",
            ));
        }
    }
    if len > 4096 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Replay string exceeds limit.",
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}
