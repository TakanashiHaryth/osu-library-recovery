use std::path::{Path, PathBuf};

pub struct OsuStorageLocator;

impl OsuStorageLocator {
    pub fn try_find_lazer_storage_directory() -> Option<PathBuf> {
        for candidate in Self::candidate_lazer_directories() {
            if !candidate.is_dir() {
                continue;
            }
            let storage_ini = candidate.join("storage.ini");
            if storage_ini.is_file() {
                if let Ok(content) = std::fs::read_to_string(&storage_ini) {
                    for line in content.lines() {
                        if let Some(rest) = strip_prefix_ignore_ascii_case(line.trim(), "FullPath") {
                            if let Some((_, val)) = rest.split_once('=') {
                                let custom = PathBuf::from(val.trim());
                                if custom.is_dir() {
                                    return Some(custom);
                                }
                            }
                        }
                    }
                }
            }
            if Self::is_valid_lazer_storage_directory(&candidate) {
                return Some(candidate);
            }
        }
        let default = Self::default_lazer_directory();
        default.is_dir().then_some(default)
    }

    pub fn candidate_lazer_directories() -> Vec<PathBuf> {
        let mut out = Vec::new();
        #[cfg(windows)]
        {
            if let Some(roaming) = dirs::config_dir() {
                out.push(roaming.join("osu"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = dirs::home_dir() {
                out.push(home.join("Library/Application Support/osu"));
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Some(home) = dirs::home_dir() {
                out.push(home.join(".var/app/sh.ppy.osu/data/osu"));
                out.push(home.join(".local/share/osu"));
            }
        }
        out
    }

    pub fn default_lazer_directory() -> PathBuf {
        Self::candidate_lazer_directories()
            .into_iter()
            .last()
            .unwrap_or_else(|| PathBuf::from("osu"))
    }

    pub fn is_valid_lazer_storage_directory(path: &Path) -> bool {
        if !path.is_dir() {
            return false;
        }
        let has_files = path.join("files").is_dir();
        let has_realm = path.join("client.realm").is_file();
        let has_ini = path.join("storage.ini").is_file();
        let has_logs = path.join("logs").is_dir();
        (has_files && has_realm) || has_ini || (has_files && has_logs)
    }

    pub fn candidate_stable_directories() -> Vec<PathBuf> {
        let mut out = Vec::new();
        #[cfg(windows)]
        {
            if let Some(local) = dirs::data_local_dir() {
                out.push(local.join("osu!"));
            }
            out.push(PathBuf::from(r"C:\osu!"));
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(home) = dirs::home_dir() {
                let user = std::env::var("USER").unwrap_or_default();
                out.push(home.join(".wine/drive_c/osu!"));
                if !user.is_empty() {
                    out.push(home.join(format!(".wine/drive_c/users/{user}/AppData/Local/osu!")));
                }
                out.push(home.join(".local/share/osu-wine/osu!"));
                out.push(home.join(".var/app/com.usebottles.bottles/data/bottles/bottles/osu/drive_c/osu!"));
                out.push(home.join(".local/share/bottles/bottles/osu/drive_c/osu!"));
                out.push(home.join("Games/osu-stable/drive_c/osu!"));
                out.push(home.join("Games/osu/drive_c/osu!"));
            }
        }
        out
    }

    pub fn default_stable_directory() -> PathBuf {
        Self::candidate_stable_directories()
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    pub fn try_find_stable_directory() -> Option<PathBuf> {
        for candidate in Self::candidate_stable_directories() {
            if Self::is_valid_stable_directory(&candidate) {
                return Some(candidate);
            }
        }
        let def = Self::default_stable_directory();
        Self::is_valid_stable_directory(&def).then_some(def)
    }

    pub fn is_valid_stable_directory(path: &Path) -> bool {
        if !path.is_dir() {
            return false;
        }
        path.join("Songs").is_dir() || path.join("osu!.db").is_file() || path.join("osu!.exe").is_file()
    }
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}
