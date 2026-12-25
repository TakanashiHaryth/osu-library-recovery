use std::collections::{HashMap, HashSet};
use crate::models::{BeatmapDifficulty, BeatmapSet, EvidenceLevel, EvidenceRecord, LocalFileState, RecoveryItemStatus, Ruleset};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BeatmapSortMode {
    #[default]
    Default,
    LocalAddedOldest,
    LocalAddedNewest,
    MostPlayed,
    Title,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryFilterMode {
    #[default]
    All,
    NotInGame,
    GameFilesFound,
    Recovered,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct FilterCriteria {
    pub search_text: Option<String>,
    pub selected_ruleset: Option<Ruleset>,
    pub status: Option<String>,
    pub min_play_count: Option<i64>,
    pub has_video: Option<bool>,
    pub min_evidence_level: Option<EvidenceLevel>,
    pub hide_installed: Option<bool>,
    pub library_filter: LibraryFilterMode,
}

pub fn apply_filter(sets: &[BeatmapSet], criteria: &FilterCriteria) -> Vec<BeatmapSet> {
    let search_lower = criteria
        .search_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    sets.iter()
        .filter(|s| {
            if let Some(ref term) = search_lower {
                let id_str = s.set_id.to_string();
                let matched = id_str.contains(term.as_str())
                    || s.title.to_ascii_lowercase().contains(term.as_str())
                    || s.artist.to_ascii_lowercase().contains(term.as_str())
                    || s.mapper.to_ascii_lowercase().contains(term.as_str());
                if !matched {
                    return false;
                }
            }

            if let Some(ruleset) = criteria.selected_ruleset {
                let target = ruleset as i32;
                if !s.difficulties.iter().any(|d| d.ruleset_id == target) {
                    return false;
                }
            }

            if let Some(ref status) = criteria.status {
                if !status.is_empty() && !status.eq_ignore_ascii_case("all") {
                    if !s.status.eq_ignore_ascii_case(status) {
                        return false;
                    }
                }
            }

            if let Some(min_plays) = criteria.min_play_count {
                if min_plays > 0 && s.total_play_count() < min_plays {
                    return false;
                }
            }

            if let Some(has_video) = criteria.has_video {
                if s.has_video != has_video {
                    return false;
                }
            }

            if let Some(min_ev) = criteria.min_evidence_level {
                if s.overall_evidence_level() < min_ev {
                    return false;
                }
            }

            if criteria.hide_installed == Some(true) && s.is_installed {
                return false;
            }

            match criteria.library_filter {
                LibraryFilterMode::All => true,
                LibraryFilterMode::NotInGame => !s.has_game_files,
                LibraryFilterMode::GameFilesFound => s.has_game_files,
                LibraryFilterMode::Recovered => s.has_recovered_package(),
                LibraryFilterMode::Failed => matches!(
                    s.recovery_status,
                    RecoveryItemStatus::Failed | RecoveryItemStatus::Unavailable
                ),
            }
        })
        .cloned()
        .collect()
}

pub fn apply_sort(mut sets: Vec<BeatmapSet>, sort_mode: BeatmapSortMode) -> Vec<BeatmapSet> {
    match sort_mode {
        BeatmapSortMode::Default => sets,
        BeatmapSortMode::LocalAddedOldest => {
            sets.sort_by(|a, b| {
                let a_has = a.estimated_local_added_at.is_none();
                let b_has = b.estimated_local_added_at.is_none();
                a_has
                    .cmp(&b_has)
                    .then_with(|| a.estimated_local_added_at.cmp(&b.estimated_local_added_at))
                    .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
            });
            sets
        }
        BeatmapSortMode::LocalAddedNewest => {
            sets.sort_by(|a, b| {
                let a_has = a.estimated_local_added_at.is_none();
                let b_has = b.estimated_local_added_at.is_none();
                a_has
                    .cmp(&b_has)
                    .then_with(|| b.estimated_local_added_at.cmp(&a.estimated_local_added_at))
                    .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
            });
            sets
        }
        BeatmapSortMode::MostPlayed => {
            sets.sort_by(|a, b| {
                b.total_play_count()
                    .cmp(&a.total_play_count())
                    .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()))
            });
            sets
        }
        BeatmapSortMode::Title => {
            sets.sort_by(|a, b| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
                    .then_with(|| a.artist.to_ascii_lowercase().cmp(&b.artist.to_ascii_lowercase()))
            });
            sets
        }
    }
}

pub fn deduplicate(incoming: impl IntoIterator<Item = BeatmapSet>) -> Vec<BeatmapSet> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<BeatmapSet>> = HashMap::new();

    for set in incoming {
        let key = set.recovery_key();
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(set);
    }

    let mut result = Vec::with_capacity(order.len());
    for key in order {
        let group = groups.remove(&key).unwrap_or_default();
        if group.is_empty() {
            continue;
        }
        let primary = &group[0];
        let metadata = group
            .iter()
            .max_by_key(|s| s.overall_evidence_level())
            .unwrap_or(primary);

        let local_state = group
            .iter()
            .map(|g| g.local_state)
            .max()
            .unwrap_or(LocalFileState::EvidenceOnly);

        let artist = if !metadata.artist.trim().is_empty() {
            metadata.artist.clone()
        } else {
            group
                .iter()
                .find(|g| !g.artist.trim().is_empty())
                .map(|g| g.artist.clone())
                .unwrap_or_else(|| "Unknown Artist".to_string())
        };
        let title = if !metadata.title.trim().is_empty() {
            metadata.title.clone()
        } else {
            group
                .iter()
                .find(|g| !g.title.trim().is_empty())
                .map(|g| g.title.clone())
                .unwrap_or_else(|| "Unknown Title".to_string())
        };
        let mapper = if !metadata.mapper.trim().is_empty() {
            metadata.mapper.clone()
        } else {
            group
                .iter()
                .find(|g| !g.mapper.trim().is_empty())
                .map(|g| g.mapper.clone())
                .unwrap_or_else(|| "Unknown Mapper".to_string())
        };

        let mut seen_diffs: HashSet<(i32, String, i32)> = HashSet::new();
        let mut difficulties: Vec<BeatmapDifficulty> = Vec::new();
        for g in &group {
            for d in &g.difficulties {
                if seen_diffs.insert((d.beatmap_id, d.version.clone(), d.ruleset_id)) {
                    difficulties.push(d.clone());
                }
            }
        }

        let mut evidence_map: HashMap<(String, String), EvidenceRecord> = HashMap::new();
        for g in &group {
            for ev in &g.evidence {
                let k = (ev.source_type.clone(), ev.source_reference.clone());
                evidence_map
                    .entry(k)
                    .and_modify(|existing| {
                        if ev.discovered_at > existing.discovered_at {
                            *existing = ev.clone();
                        }
                    })
                    .or_insert_with(|| ev.clone());
            }
        }

        let merged = BeatmapSet {
            set_id: primary.set_id,
            local_id: primary.local_id.clone(),
            beatmap_checksum: group.iter().find_map(|g| g.beatmap_checksum.clone()),
            local_state,
            local_source_directory: group
                .iter()
                .find(|g| g.local_state == LocalFileState::PackageAvailable)
                .and_then(|g| g.local_source_directory.clone()),
            local_package_path: group.iter().find_map(|g| g.local_package_path.clone()),
            local_issue: group
                .iter()
                .max_by_key(|g| g.local_state)
                .and_then(|g| g.local_issue.clone()),
            artist,
            title,
            mapper,
            status: metadata.status.clone(),
            has_video: group.iter().any(|g| g.has_video),
            is_selected: primary.is_selected,
            is_installed: group.iter().any(|g| g.is_installed),
            has_game_files: group.iter().any(|g| g.has_game_files),
            estimated_local_added_at: group.iter().filter_map(|g| g.estimated_local_added_at).min(),
            requested_variant: primary.requested_variant,
            requested_variant_override: group.iter().find_map(|g| g.requested_variant_override),
            recovery_status: primary.recovery_status,
            failure_reason: primary.failure_reason.clone(),
            sha256_hash: primary.sha256_hash.clone(),
            file_size_bytes: primary.file_size_bytes,
            difficulties,
            evidence: evidence_map.into_values().collect(),
        };
        result.push(merged);
    }

    result
}
