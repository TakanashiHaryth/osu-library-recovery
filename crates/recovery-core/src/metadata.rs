use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("Invalid .osu file header.")]
    InvalidHeader,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeatmapMetadata {
    pub set_id: i32,
    pub beatmap_id: i32,
    pub title: String,
    pub artist: String,
    pub mapper: String,
    pub version: String,
    pub ruleset_id: i32,
    pub audio_filename: String,
}

impl BeatmapMetadata {
    pub fn parse(text: &str) -> Result<Self, MetadataError> {
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default().trim_start_matches('\u{feff}');
        if !first
            .to_ascii_lowercase()
            .starts_with("osu file format v")
        {
            return Err(MetadataError::InvalidHeader);
        }

        let mut values: HashMap<String, String> = HashMap::new();
        let mut section = String::new();
        for raw in lines {
            let line = raw.trim();
            if line.starts_with('[') {
                section = line.to_string();
                continue;
            }
            if section != "[General]" && section != "[Metadata]" {
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    values.insert(key, v.trim().to_string());
                }
            }
        }

        let get = |k: &str| values.get(k).cloned().unwrap_or_default();
        let num = |k: &str| get(k).parse::<i32>().unwrap_or(0);

        Ok(Self {
            set_id: num("beatmapsetid"),
            beatmap_id: num("beatmapid"),
            title: get("title"),
            artist: get("artist"),
            mapper: get("creator"),
            version: get("version"),
            ruleset_id: num("mode"),
            audio_filename: get("audiofilename"),
        })
    }
}
