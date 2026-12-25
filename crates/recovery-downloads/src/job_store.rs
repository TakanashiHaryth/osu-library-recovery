use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use recovery_core::{BeatmapSet, DownloadVariant, OutputMode, TargetClient};
use redb::{Database, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

const META_TABLE: TableDefinition<&str, u32> = TableDefinition::new("meta");
const JOBS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("jobs");
const ITEMS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("job_items");
const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryJob {
    pub id: String,
    pub mode: OutputMode,
    pub destination: String,
    pub username: String,
    pub variant: DownloadVariant,
    pub client: TargetClient,
    pub source_path: Option<String>,
    pub sets: Vec<BeatmapSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredJobRow {
    job: RecoveryJob,
    updated_at: DateTime<Utc>,
    finished: bool,
}

#[derive(Debug, Clone)]
pub struct RecoveryJobSummary {
    pub id: String,
    pub mode: OutputMode,
    pub username: String,
    pub destination: String,
    pub total_sets: usize,
    pub finished: bool,
    pub updated_at: DateTime<Utc>,
}

pub struct RecoveryJobStore {
    db_path: PathBuf,
}

impl RecoveryJobStore {
    pub fn new(directory: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(directory).map_err(|e| format!("Cannot create jobs dir: {e}"))?;
        let db_path = directory.join("jobs.redb");
        let store = Self { db_path };
        store.ensure_schema()?;
        Ok(store)
    }

    fn open_db(&self) -> Result<Database, String> {
        if self.db_path.exists() {
            Database::open(&self.db_path).map_err(|e| format!("Cannot open job DB: {e}"))
        } else {
            Database::create(&self.db_path).map_err(|e| format!("Cannot create job DB: {e}"))
        }
    }

    fn ensure_schema(&self) -> Result<(), String> {
        let db = self.open_db()?;
        let write_txn = db.begin_write().map_err(|e| format!("DB write error: {e}"))?;
        {
            let mut meta = write_txn.open_table(META_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            if let Some(ver) = meta.get("schema_version").map_err(|e| format!("DB read error: {e}"))? {
                if ver.value() > SCHEMA_VERSION {
                    return Err("Recovery job database is newer than this application.".to_string());
                }
            }
            meta.insert("schema_version", SCHEMA_VERSION)
                .map_err(|e| format!("DB write error: {e}"))?;
            let _ = write_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            let _ = write_txn.open_table(ITEMS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
        }
        write_txn.commit().map_err(|e| format!("DB commit error: {e}"))?;
        Ok(())
    }

    pub fn save(&self, job: &RecoveryJob, finished: bool) -> Result<(), String> {
        let db = self.open_db()?;
        let write_txn = db.begin_write().map_err(|e| format!("DB write error: {e}"))?;
        {
            let row = StoredJobRow {
                job: job.clone(),
                updated_at: Utc::now(),
                finished,
            };
            let json = serde_json::to_string(&row).map_err(|e| format!("Serialize error: {e}"))?;
            let mut jobs = write_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            jobs.insert(job.id.as_str(), json.as_str())
                .map_err(|e| format!("DB insert error: {e}"))?;

            let prefix = format!("{}:", job.id);
            let mut items = write_txn.open_table(ITEMS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            let to_remove: Vec<String> = items
                .iter()
                .map_err(|e| format!("DB iter error: {e}"))?
                .filter_map(Result::ok)
                .map(|(k, _)| k.value().to_string())
                .filter(|k| k.starts_with(&prefix))
                .collect();
            for k in to_remove {
                let _ = items.remove(k.as_str());
            }
        }
        write_txn.commit().map_err(|e| format!("DB commit error: {e}"))?;
        Ok(())
    }

    pub fn save_item(&self, job_id: &str, set: &BeatmapSet) -> Result<(), String> {
        let db = self.open_db()?;
        let write_txn = db.begin_write().map_err(|e| format!("DB write error: {e}"))?;
        {
            let compound_key = format!("{job_id}:{}", set.recovery_key());
            let item_json = serde_json::to_string(set).map_err(|e| format!("Serialize error: {e}"))?;
            let mut items = write_txn.open_table(ITEMS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            items
                .insert(compound_key.as_str(), item_json.as_str())
                .map_err(|e| format!("DB insert error: {e}"))?;

            let mut jobs = write_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            let existing_json = jobs
                .get(job_id)
                .map_err(|e| format!("DB get error: {e}"))?
                .map(|v| v.value().to_string());
            if let Some(raw) = existing_json {
                if let Ok(mut row) = serde_json::from_str::<StoredJobRow>(&raw) {
                    row.updated_at = Utc::now();
                    if let Ok(updated) = serde_json::to_string(&row) {
                        let _ = jobs.insert(job_id, updated.as_str());
                    }
                }
            }
        }
        write_txn.commit().map_err(|e| format!("DB commit error: {e}"))?;
        Ok(())
    }

    pub fn complete(&self, job_id: &str, finished: bool) -> Result<(), String> {
        let db = self.open_db()?;
        let write_txn = db.begin_write().map_err(|e| format!("DB write error: {e}"))?;
        {
            let mut jobs = write_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
            let existing_json = jobs
                .get(job_id)
                .map_err(|e| format!("DB get error: {e}"))?
                .map(|v| v.value().to_string());
            if let Some(raw) = existing_json {
                if let Ok(mut row) = serde_json::from_str::<StoredJobRow>(&raw) {
                    row.finished = finished;
                    row.updated_at = Utc::now();
                    if let Ok(updated) = serde_json::to_string(&row) {
                        let _ = jobs.insert(job_id, updated.as_str());
                    }
                }
            }
        }
        write_txn.commit().map_err(|e| format!("DB commit error: {e}"))?;
        Ok(())
    }

    pub fn load(&self, id: Option<&str>) -> Result<Option<RecoveryJob>, String> {
        if !self.db_path.exists() {
            return Ok(None);
        }
        let db = self.open_db()?;
        let read_txn = db.begin_read().map_err(|e| format!("DB read error: {e}"))?;
        let jobs = read_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
        let items = read_txn.open_table(ITEMS_TABLE).map_err(|e| format!("DB table error: {e}"))?;

        let selected_row: Option<StoredJobRow> = match id {
            Some(target_id) => jobs
                .get(target_id)
                .map_err(|e| format!("DB get error: {e}"))?
                .and_then(|v| serde_json::from_str::<StoredJobRow>(v.value()).ok()),
            None => jobs
                .iter()
                .map_err(|e| format!("DB iter error: {e}"))?
                .filter_map(Result::ok)
                .filter_map(|(_, v)| serde_json::from_str::<StoredJobRow>(v.value()).ok())
                .filter(|row| !row.finished)
                .max_by_key(|row| row.updated_at),
        };

        let Some(mut row) = selected_row else {
            return Ok(None);
        };

        let prefix = format!("{}:", row.job.id);
        let mut state_map: HashMap<String, BeatmapSet> = HashMap::new();
        for entry in items.iter().map_err(|e| format!("DB iter error: {e}"))?.filter_map(Result::ok) {
            if let Some(item_key) = entry.0.value().strip_prefix(&prefix) {
                if let Ok(set) = serde_json::from_str::<BeatmapSet>(entry.1.value()) {
                    state_map.insert(item_key.to_string(), set);
                }
            }
        }

        row.job.sets = row
            .job
            .sets
            .into_iter()
            .map(|s| {
                let key = s.recovery_key();
                state_map.remove(&key).unwrap_or(s)
            })
            .collect();

        Ok(Some(row.job))
    }

    pub fn list_jobs(&self, limit: usize) -> Result<Vec<RecoveryJobSummary>, String> {
        if !self.db_path.exists() {
            return Ok(Vec::new());
        }
        let db = self.open_db()?;
        let read_txn = db.begin_read().map_err(|e| format!("DB read error: {e}"))?;
        let jobs = read_txn.open_table(JOBS_TABLE).map_err(|e| format!("DB table error: {e}"))?;
        let mut rows: Vec<StoredJobRow> = jobs
            .iter()
            .map_err(|e| format!("DB iter error: {e}"))?
            .filter_map(Result::ok)
            .filter_map(|(_, v)| serde_json::from_str::<StoredJobRow>(v.value()).ok())
            .collect();
        rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        rows.truncate(limit.max(1));
        Ok(rows
            .into_iter()
            .map(|r| RecoveryJobSummary {
                id: r.job.id,
                mode: r.job.mode,
                username: r.job.username,
                destination: r.job.destination,
                total_sets: r.job.sets.len(),
                finished: r.finished,
                updated_at: r.updated_at,
            })
            .collect())
    }
}
