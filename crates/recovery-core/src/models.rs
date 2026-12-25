use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Ruleset {
    Osu = 0,
    Taiko = 1,
    Catch = 2,
    Mania = 3,
}

impl Ruleset {
    pub fn from_mode_int(mode: i32) -> Self {
        match mode {
            1 => Self::Taiko,
            2 => Self::Catch,
            3 => Self::Mania,
            _ => Self::Osu,
        }
    }

    pub fn from_mode_str(mode: &str) -> Self {
        match mode.to_ascii_lowercase().as_str() {
            "taiko" => Self::Taiko,
            "fruits" | "catch" => Self::Catch,
            "mania" => Self::Mania,
            _ => Self::Osu,
        }
    }

    pub fn api_name(self) -> &'static str {
        match self {
            Self::Osu => "osu",
            Self::Taiko => "taiko",
            Self::Catch => "fruits",
            Self::Mania => "mania",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Osu => "osu!",
            Self::Taiko => "Taiko",
            Self::Catch => "Catch",
            Self::Mania => "Mania",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TargetClient {
    #[default]
    Lazer,
    Stable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OutputMode {
    #[default]
    DownloadFolder,
    ZipBundle,
    AutoImport,
    ManifestOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DownloadVariant {
    #[default]
    Full,
    NoVideo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub enum EvidenceLevel {
    #[default]
    Unresolved = 0,
    ProbableLocal = 1,
    ConfirmedLocal = 2,
    ConfirmedOnline = 3,
}

impl EvidenceLevel {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ConfirmedOnline => "Online",
            Self::ConfirmedLocal => "Local",
            Self::ProbableLocal => "Probable",
            Self::Unresolved => "Unresolved",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub enum LocalFileState {
    #[default]
    EvidenceOnly = 0,
    LocalFilesFound = 1,
    PackageAvailable = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RecoveryItemStatus {
    #[default]
    Pending,
    Downloading,
    Validating,
    Staged,
    Importing,
    Completed,
    Skipped,
    Unavailable,
    Cancelled,
    Failed,
    SubmittedToClient,
    ImportVerified,
}

impl RecoveryItemStatus {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::Pending => "Ready",
            Self::Downloading => "Downloading",
            Self::Validating => "Validating",
            Self::Staged => "Ready to save",
            Self::Importing => "Importing",
            Self::Completed => "Completed",
            Self::Skipped => "Skipped",
            Self::Unavailable => "Unavailable",
            Self::Cancelled => "Cancelled",
            Self::Failed => "Failed",
            Self::SubmittedToClient => "Sent to game",
            Self::ImportVerified => "Import verified",
        }
    }

    pub fn is_error(self) -> bool {
        matches!(self, Self::Failed | Self::Unavailable)
    }

    pub fn is_completed(self) -> bool {
        matches!(self, Self::Completed | Self::ImportVerified)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeatmapDifficulty {
    pub beatmap_id: i32,
    pub version: String,
    pub star_rating: f64,
    pub ruleset_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub level: EvidenceLevel,
    pub source_type: String,
    pub source_reference: String,
    pub play_count: Option<i32>,
    pub discovered_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeatmapSet {
    pub set_id: i32,
    pub local_id: String,
    pub artist: String,
    pub title: String,
    pub mapper: String,
    pub status: String,
    pub has_video: bool,
    pub local_state: LocalFileState,
    pub local_source_directory: Option<String>,
    pub local_package_path: Option<String>,
    pub beatmap_checksum: Option<String>,
    pub local_issue: Option<String>,
    pub difficulties: Vec<BeatmapDifficulty>,
    pub evidence: Vec<EvidenceRecord>,
    pub is_selected: bool,
    pub is_installed: bool,
    #[serde(skip)]
    pub has_game_files: bool,
    pub estimated_local_added_at: Option<DateTime<Utc>>,
    pub requested_variant: DownloadVariant,
    pub requested_variant_override: Option<DownloadVariant>,
    pub recovery_status: RecoveryItemStatus,
    pub failure_reason: Option<String>,
    pub sha256_hash: Option<String>,
    pub file_size_bytes: Option<u64>,
}

impl Default for BeatmapSet {
    fn default() -> Self {
        Self {
            set_id: 0,
            local_id: Uuid::new_v4().simple().to_string(),
            artist: String::new(),
            title: String::new(),
            mapper: String::new(),
            status: String::new(),
            has_video: false,
            local_state: LocalFileState::EvidenceOnly,
            local_source_directory: None,
            local_package_path: None,
            beatmap_checksum: None,
            local_issue: None,
            difficulties: Vec::new(),
            evidence: Vec::new(),
            is_selected: true,
            is_installed: false,
            has_game_files: false,
            estimated_local_added_at: None,
            requested_variant: DownloadVariant::Full,
            requested_variant_override: None,
            recovery_status: RecoveryItemStatus::Pending,
            failure_reason: None,
            sha256_hash: None,
            file_size_bytes: None,
        }
    }
}

impl BeatmapSet {
    pub fn recovery_key(&self) -> String {
        if self.set_id > 0 {
            format!("set:{}", self.set_id)
        } else {
            format!("local:{}", self.local_id)
        }
    }

    pub fn official_url(&self) -> String {
        if self.set_id > 0 {
            format!("https://osu.ppy.sh/beatmapsets/{}", self.set_id)
        } else {
            String::new()
        }
    }

    pub fn total_play_count(&self) -> i64 {
        self.evidence
            .iter()
            .map(|e| i64::from(e.play_count.unwrap_or(0)))
            .sum()
    }

    pub fn overall_evidence_level(&self) -> EvidenceLevel {
        self.evidence
            .iter()
            .map(|e| e.level)
            .max()
            .unwrap_or(EvidenceLevel::Unresolved)
    }

    pub fn has_recovered_package(&self) -> bool {
        self.sha256_hash
            .as_deref()
            .is_some_and(|h| !h.trim().is_empty())
            && self.file_size_bytes.unwrap_or(0) > 0
            && matches!(
                self.recovery_status,
                RecoveryItemStatus::Completed
                    | RecoveryItemStatus::Staged
                    | RecoveryItemStatus::SubmittedToClient
                    | RecoveryItemStatus::ImportVerified
            )
    }

    pub fn resolve_variant(&self, default_variant: DownloadVariant) -> DownloadVariant {
        self.requested_variant_override.unwrap_or_else(|| {
            if self.requested_variant == DownloadVariant::NoVideo {
                DownloadVariant::NoVideo
            } else {
                default_variant
            }
        })
    }

    pub fn safe_package_file_name(&self) -> String {
        let safe_artist = sanitize_file_name(&self.artist);
        let safe_title = sanitize_file_name(&self.title);
        let identity = if self.set_id > 0 {
            self.set_id.to_string()
        } else {
            format!("local-{}", sanitize_file_name(&self.local_id))
        };
        format!("{identity} {safe_artist} - {safe_title}.osz")
    }

    pub fn ruleset_display(&self) -> String {
        let mut modes: Vec<i32> = self.difficulties.iter().map(|d| d.ruleset_id).collect();
        modes.sort_unstable();
        modes.dedup();
        modes
            .into_iter()
            .map(|m| Ruleset::from_mode_int(m).display_name())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn sanitize_file_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = sanitized.trim().trim_end_matches('.');
    trimmed.chars().take(70).collect()
}
