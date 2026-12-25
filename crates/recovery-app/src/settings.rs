#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSettings {
    pub target_client_index: usize,
    pub osu_storage_path: String,
    pub output_mode_index: usize,
    pub destination_path: String,
    pub global_variant_index: usize,
    pub selected_provider_index: usize,
    pub custom_mirror_url_template: String,
    pub custom_mirror_no_video_template: String,
    pub max_concurrent_downloads: usize,
    pub last_username: String,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            target_client_index: 0,
            osu_storage_path: String::new(),
            output_mode_index: 0,
            destination_path: String::new(),
            global_variant_index: 0,
            selected_provider_index: 0,
            custom_mirror_url_template: String::new(),
            custom_mirror_no_video_template: String::new(),
            max_concurrent_downloads: 3,
            last_username: String::new(),
        }
    }
}

/// Persists non-secret workspace preferences between sessions.
/// Never stores OAuth client secrets, tokens, or session cookies.
#[derive(Debug, Clone)]
pub struct WorkspaceSettingsStore {
    file_path: PathBuf,
}

impl WorkspaceSettingsStore {
    pub fn default_store() -> Self {
        let dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OsuLibraryRecovery");
        Self {
            file_path: dir.join("settings.json"),
        }
    }

    #[cfg(test)]
    pub fn with_path(path: impl AsRef<Path>) -> Self {
        Self {
            file_path: path.as_ref().to_path_buf(),
        }
    }

    pub fn load(&self) -> Option<WorkspaceSettings> {
        let json = std::fs::read_to_string(&self.file_path).ok()?;
        serde_json::from_str(&json).ok()
    }

    pub fn save(&self, settings: &WorkspaceSettings) {
        if let Some(parent) = self.file_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(settings) else {
            return;
        };
        let temp = self
            .file_path
            .with_extension(format!("json.{}.tmp", Uuid::new_v4().simple()));
        if std::fs::write(&temp, json).is_ok() {
            if std::fs::rename(&temp, &self.file_path).is_err() {
                let _ = std::fs::remove_file(&temp);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_store_roundtrips_without_storing_secrets() {
        let dir = std::env::temp_dir().join(format!("rec_settings_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let store = WorkspaceSettingsStore::with_path(&path);
        store.save(&WorkspaceSettings {
            target_client_index: 1,
            osu_storage_path: "D:/osu!".into(),
            output_mode_index: 1,
            destination_path: "D:/out.zip".into(),
            global_variant_index: 1,
            selected_provider_index: 0,
            custom_mirror_url_template: String::new(),
            custom_mirror_no_video_template: String::new(),
            max_concurrent_downloads: 5,
            last_username: "TestPlayer".into(),
        });
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("client_secret"));
        let loaded = store.load().unwrap();
        assert_eq!(loaded.last_username, "TestPlayer");
        assert_eq!(loaded.max_concurrent_downloads, 5);
        assert_eq!(loaded.target_client_index, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
