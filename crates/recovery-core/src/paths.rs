use std::path::{Component, Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PathSafetyError {
    #[error("Choose a recovery destination outside the source osu! folders.")]
    DestinationInsideSource,
    #[error("Archive contains an unsafe file path.")]
    UnsafeArchivePath,
    #[error("Cannot resolve path: {0}")]
    Io(#[from] std::io::Error),
}

pub struct RecoveryPaths;

impl RecoveryPaths {
    /// Resolves a path cleanly including existing symlinks/junctions while tolerating
    /// non-existent tail segments (e.g. an output directory not yet created).
    pub fn resolve(path: &Path) -> Result<PathBuf, PathSafetyError> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };

        let mut normalized = PathBuf::new();
        for comp in abs.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                other => normalized.push(other.as_os_str()),
            }
        }

        let mut existing = normalized.as_path();
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        while !existing.exists() {
            if let Some(name) = existing.file_name() {
                tail.push(name.to_os_string());
                if let Some(parent) = existing.parent() {
                    existing = parent;
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        let mut resolved = if existing.exists() {
            std::fs::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf())
        } else {
            normalized
        };

        for seg in tail.into_iter().rev() {
            resolved.push(seg);
        }

        Ok(strip_windows_verbatim(resolved))
    }

    pub fn is_within(path: &Path, directory: &Path) -> Result<bool, PathSafetyError> {
        let resolved_path = Self::resolve(path)?;
        let resolved_dir = Self::resolve(directory)?;

        let p = normalize_for_compare(&resolved_path);
        let d = normalize_for_compare(&resolved_dir);
        let d_trimmed = d.trim_end_matches(['/', '\\']);
        let p_trimmed = p.trim_end_matches(['/', '\\']);

        if p_trimmed == d_trimmed {
            return Ok(true);
        }

        let sep = std::path::MAIN_SEPARATOR;
        let prefix = format!("{d_trimmed}{sep}");
        Ok(p_trimmed.starts_with(&prefix))
    }

    pub fn require_outside<P: AsRef<Path>>(
        destination: &Path,
        sources: &[P],
    ) -> Result<(), PathSafetyError> {
        for source in sources {
            let s = source.as_ref();
            if s.as_os_str().is_empty() {
                continue;
            }
            if Self::is_within(destination, s)? || Self::is_within(s, destination)? {
                return Err(PathSafetyError::DestinationInsideSource);
            }
        }
        Ok(())
    }

    pub fn archive_name(name: &str) -> Result<String, PathSafetyError> {
        let normalized = name.replace('\\', "/");
        if normalized.trim().is_empty()
            || normalized.starts_with('/')
            || normalized.contains(':')
            || normalized.split('/').any(|part| {
                part == ".." || part == "." || part.chars().any(char::is_control)
            })
        {
            return Err(PathSafetyError::UnsafeArchivePath);
        }
        Ok(normalized)
    }
}

fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            if !stripped.starts_with("UNC\\") {
                return PathBuf::from(stripped);
            }
        }
    }
    path
}

fn normalize_for_compare(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.to_string_lossy().to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_name_rejects_traversal_and_drive_letters() {
        assert!(RecoveryPaths::archive_name("../audio.mp3").is_err());
        assert!(RecoveryPaths::archive_name("/etc/passwd").is_err());
        assert!(RecoveryPaths::archive_name("C:/windows/win.ini").is_err());
        assert_eq!(RecoveryPaths::archive_name(r"sub\audio.mp3").unwrap(), "sub/audio.mp3");
    }
}
