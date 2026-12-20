use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{
    AppSettings, CompletedPhaseKind, Preset, SessionHistoryRecord, TimerConfig, TimerMode,
    TimerSnapshot,
};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum StateStoreError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    Serialization(serde_json::Error),
}

impl fmt::Display for StateStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(err) => write!(f, "SQLite error: {err}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Serialization(err) => write!(f, "Serialization error: {err}"),
        }
    }
}

impl std::error::Error for StateStoreError {}

impl From<rusqlite::Error> for StateStoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

impl From<std::io::Error> for StateStoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for StateStoreError {
    fn from(value: serde_json::Error) -> Self {
        Self::Serialization(value)
    }
}

fn mode_to_str(mode: TimerMode) -> &'static str {
    match mode {
        TimerMode::Work => "work",
        TimerMode::Study => "study",
        TimerMode::Custom => "custom",
    }
}

fn str_to_mode(raw: &str) -> TimerMode {
    match raw {
        "study" => TimerMode::Study,
        "custom" => TimerMode::Custom,
        _ => TimerMode::Work,
    }
}

fn completed_kind_to_str(kind: CompletedPhaseKind) -> &'static str {
    match kind {
        CompletedPhaseKind::Focus => "focus",
        CompletedPhaseKind::ShortBreak => "shortBreak",
        CompletedPhaseKind::LongBreak => "longBreak",
        CompletedPhaseKind::EyeBreak => "eyeBreak",
    }
}

fn str_to_completed_kind(raw: &str) -> CompletedPhaseKind {
    match raw {
        "shortBreak" => CompletedPhaseKind::ShortBreak,
        "longBreak" => CompletedPhaseKind::LongBreak,
        "eyeBreak" => CompletedPhaseKind::EyeBreak,
        _ => CompletedPhaseKind::Focus,
    }
}

/// Crash-safe local persistence backed by bundled SQLite (WAL mode, 100% parameterized queries)
/// and atomic temp-file-and-rename `active_timer.json` checkpointing.
pub struct StateStore {
    conn: Connection,
    checkpoint_path: PathBuf,
}

impl StateStore {
    /// Opens or creates the SQLite database at `db_path` and configures `checkpoint_path`
    /// for atomic `active_timer.json` writes.
    pub fn open(db_path: &Path, checkpoint_path: &Path) -> Result<Self, StateStoreError> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if let Some(parent) = checkpoint_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;

        let store = Self {
            conn,
            checkpoint_path: checkpoint_path.to_path_buf(),
        };
        store.init_schema()?;
        store.seed_default_presets()?;
        Ok(store)
    }

    pub fn checkpoint_path(&self) -> &Path {
        &self.checkpoint_path
    }

    fn init_schema(&self) -> Result<(), StateStoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS presets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                mode TEXT NOT NULL,
                config_json TEXT NOT NULL,
                is_default INTEGER NOT NULL DEFAULT 0,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                singleton_id INTEGER PRIMARY KEY CHECK (singleton_id = 1),
                sound_enabled INTEGER NOT NULL,
                notifications_enabled INTEGER NOT NULL,
                eye_break_sound_enabled INTEGER NOT NULL,
                eye_break_notifications_enabled INTEGER NOT NULL,
                selected_preset_id TEXT NOT NULL,
                theme TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS session_history (
                id TEXT PRIMARY KEY,
                preset_id TEXT NOT NULL,
                mode TEXT NOT NULL,
                phase TEXT NOT NULL,
                cycle INTEGER NOT NULL,
                started_at_ms INTEGER NOT NULL,
                completed_at_ms INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL,
                was_skipped INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_session_history_completed_at
                ON session_history (completed_at_ms DESC);

            CREATE TABLE IF NOT EXISTS timer_snapshot (
                singleton_id INTEGER PRIMARY KEY CHECK (singleton_id = 1),
                revision INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                snapshot_json TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    fn seed_default_presets(&self) -> Result<(), StateStoreError> {
        let work_cfg = serde_json::to_string(&TimerConfig::default())?;
        let study_cfg = serde_json::to_string(&TimerConfig::study_default())?;

        self.conn.execute(
            "INSERT OR IGNORE INTO presets
             (id, name, mode, config_json, is_default, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params!["work-default", "Work (25/5)", "work", work_cfg, 1i64, 0i64, 0i64],
        )?;

        self.conn.execute(
            "INSERT OR IGNORE INTO presets
             (id, name, mode, config_json, is_default, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                "study-default",
                "Study (50/10)",
                "study",
                study_cfg,
                1i64,
                0i64,
                0i64
            ],
        )?;

        Ok(())
    }

    // --- Presets CRUD ---

    pub fn list_presets(&self) -> Result<Vec<Preset>, StateStoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, mode, config_json, is_default, created_at_ms, updated_at_ms
             FROM presets
             ORDER BY is_default DESC, created_at_ms ASC, id ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let mode_raw: String = row.get(2)?;
            let config_json: String = row.get(3)?;
            let is_default_int: i64 = row.get(4)?;
            let created_at_ms: i64 = row.get(5)?;
            let updated_at_ms: i64 = row.get(6)?;
            Ok((
                id,
                name,
                mode_raw,
                config_json,
                is_default_int,
                created_at_ms,
                updated_at_ms,
            ))
        })?;

        let mut presets = Vec::new();
        for row in rows {
            let (id, name, mode_raw, config_json, is_default_int, created_at_ms, updated_at_ms) =
                row?;
            let config: TimerConfig = serde_json::from_str(&config_json)?;
            presets.push(Preset {
                id,
                name,
                mode: str_to_mode(&mode_raw),
                config,
                is_default: is_default_int != 0,
                created_at_ms,
                updated_at_ms,
            });
        }
        Ok(presets)
    }

    pub fn get_preset(&self, id: &str) -> Result<Option<Preset>, StateStoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, mode, config_json, is_default, created_at_ms, updated_at_ms
                 FROM presets
                 WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                    ))
                },
            )
            .optional()?;

        match row {
            None => Ok(None),
            Some((id, name, mode_raw, config_json, is_default_int, created_at_ms, updated_at_ms)) => {
                let config: TimerConfig = serde_json::from_str(&config_json)?;
                Ok(Some(Preset {
                    id,
                    name,
                    mode: str_to_mode(&mode_raw),
                    config,
                    is_default: is_default_int != 0,
                    created_at_ms,
                    updated_at_ms,
                }))
            }
        }
    }

    pub fn upsert_preset(&self, preset: &Preset) -> Result<(), StateStoreError> {
        let config_json = serde_json::to_string(&preset.config)?;
        self.conn.execute(
            "INSERT INTO presets
             (id, name, mode, config_json, is_default, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               mode = excluded.mode,
               config_json = excluded.config_json,
               is_default = excluded.is_default,
               updated_at_ms = excluded.updated_at_ms",
            params![
                preset.id,
                preset.name,
                mode_to_str(preset.mode),
                config_json,
                if preset.is_default { 1i64 } else { 0i64 },
                preset.created_at_ms,
                preset.updated_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn delete_preset(&self, id: &str) -> Result<bool, StateStoreError> {
        let affected = self
            .conn
            .execute("DELETE FROM presets WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // --- App Settings ---

    pub fn get_settings(&self) -> Result<AppSettings, StateStoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT sound_enabled, notifications_enabled, eye_break_sound_enabled,
                        eye_break_notifications_enabled, selected_preset_id, theme, updated_at_ms
                 FROM app_settings
                 WHERE singleton_id = 1",
                [],
                |row| {
                    Ok(AppSettings {
                        sound_enabled: row.get::<_, i64>(0)? != 0,
                        notifications_enabled: row.get::<_, i64>(1)? != 0,
                        eye_break_sound_enabled: row.get::<_, i64>(2)? != 0,
                        eye_break_notifications_enabled: row.get::<_, i64>(3)? != 0,
                        selected_preset_id: row.get(4)?,
                        theme: row.get(5)?,
                        updated_at_ms: row.get(6)?,
                    })
                },
            )
            .optional()?;

        Ok(row.unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StateStoreError> {
        self.conn.execute(
            "INSERT INTO app_settings
             (singleton_id, sound_enabled, notifications_enabled, eye_break_sound_enabled,
              eye_break_notifications_enabled, selected_preset_id, theme, updated_at_ms)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(singleton_id) DO UPDATE SET
               sound_enabled = excluded.sound_enabled,
               notifications_enabled = excluded.notifications_enabled,
               eye_break_sound_enabled = excluded.eye_break_sound_enabled,
               eye_break_notifications_enabled = excluded.eye_break_notifications_enabled,
               selected_preset_id = excluded.selected_preset_id,
               theme = excluded.theme,
               updated_at_ms = excluded.updated_at_ms",
            params![
                if settings.sound_enabled { 1i64 } else { 0i64 },
                if settings.notifications_enabled { 1i64 } else { 0i64 },
                if settings.eye_break_sound_enabled { 1i64 } else { 0i64 },
                if settings.eye_break_notifications_enabled { 1i64 } else { 0i64 },
                settings.selected_preset_id,
                settings.theme,
                settings.updated_at_ms
            ],
        )?;
        Ok(())
    }

    // --- Session History ---

    pub fn append_history(&self, record: &SessionHistoryRecord) -> Result<(), StateStoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO session_history
             (id, preset_id, mode, phase, cycle, started_at_ms, completed_at_ms, duration_ms, was_skipped)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                record.id,
                record.preset_id,
                mode_to_str(record.mode),
                completed_kind_to_str(record.phase),
                record.cycle as i64,
                record.started_at_ms,
                record.completed_at_ms,
                record.duration_ms as i64,
                if record.was_skipped { 1i64 } else { 0i64 }
            ],
        )?;
        Ok(())
    }

    pub fn list_history(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<SessionHistoryRecord>, StateStoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, preset_id, mode, phase, cycle, started_at_ms, completed_at_ms, duration_ms, was_skipped
             FROM session_history
             ORDER BY completed_at_ms DESC, id ASC
             LIMIT ?1 OFFSET ?2",
        )?;

        let rows = stmt.query_map(params![limit as i64, offset as i64], |row| {
            let mode_raw: String = row.get(2)?;
            let phase_raw: String = row.get(3)?;
            Ok(SessionHistoryRecord {
                id: row.get(0)?,
                preset_id: row.get(1)?,
                mode: str_to_mode(&mode_raw),
                phase: str_to_completed_kind(&phase_raw),
                cycle: row.get::<_, i64>(4)? as u32,
                started_at_ms: row.get(5)?,
                completed_at_ms: row.get(6)?,
                duration_ms: row.get::<_, i64>(7)? as u64,
                was_skipped: row.get::<_, i64>(8)? != 0,
            })
        })?;

        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn clear_history(&self) -> Result<(), StateStoreError> {
        self.conn.execute("DELETE FROM session_history", [])?;
        Ok(())
    }

    // --- Timer Snapshot & Atomic Checkpoint ---

    pub fn save_snapshot_to_db(&self, snapshot: &TimerSnapshot) -> Result<(), StateStoreError> {
        let json = serde_json::to_string(snapshot)?;
        self.conn.execute(
            "INSERT INTO timer_snapshot (singleton_id, revision, updated_at_ms, snapshot_json)
             VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(singleton_id) DO UPDATE SET
               revision = excluded.revision,
               updated_at_ms = excluded.updated_at_ms,
               snapshot_json = excluded.snapshot_json",
            params![snapshot.revision as i64, snapshot.updated_at_ms, json],
        )?;
        Ok(())
    }

    pub fn load_snapshot_from_db(&self) -> Result<Option<TimerSnapshot>, StateStoreError> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT snapshot_json FROM timer_snapshot WHERE singleton_id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;

        match json {
            None => Ok(None),
            Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
        }
    }

    /// Saves snapshot to SQLite and atomically writes `active_timer.json` via temp-file + fsync + rename.
    pub fn save_snapshot_and_checkpoint(
        &self,
        snapshot: &TimerSnapshot,
    ) -> Result<(), StateStoreError> {
        self.save_snapshot_to_db(snapshot)?;
        write_active_timer_checkpoint(&self.checkpoint_path, snapshot)?;
        Ok(())
    }

    /// Loads the newest valid snapshot between `active_timer.json` and SQLite.
    /// If the checkpoint file is missing or corrupted, falls back gracefully to SQLite.
    pub fn load_best_snapshot(&self) -> Result<Option<TimerSnapshot>, StateStoreError> {
        let checkpoint_snap = read_active_timer_checkpoint(&self.checkpoint_path).ok().flatten();
        let db_snap = self.load_snapshot_from_db()?;

        match (checkpoint_snap, db_snap) {
            (Some(cp), Some(db)) => {
                if cp.revision > db.revision
                    || (cp.revision == db.revision && cp.updated_at_ms >= db.updated_at_ms)
                {
                    Ok(Some(cp))
                } else {
                    Ok(Some(db))
                }
            }
            (Some(cp), None) => Ok(Some(cp)),
            (None, Some(db)) => Ok(Some(db)),
            (None, None) => Ok(None),
        }
    }
}

/// Atomically writes `snapshot` to `checkpoint_path` using a sibling temp file, `sync_all`, and `rename`.
pub fn write_active_timer_checkpoint(
    checkpoint_path: &Path,
    snapshot: &TimerSnapshot,
) -> Result<(), StateStoreError> {
    if let Some(parent) = checkpoint_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = checkpoint_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("active_timer.json");
    let tmp_name = format!("{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = checkpoint_path.with_file_name(tmp_name);

    let payload = serde_json::to_vec_pretty(snapshot)?;
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&payload)?;
        file.sync_all()?;
    }

    fs::rename(&tmp_path, checkpoint_path)?;
    Ok(())
}

/// Reads `active_timer.json` checkpoint if it exists.
pub fn read_active_timer_checkpoint(
    checkpoint_path: &Path,
) -> Result<Option<TimerSnapshot>, StateStoreError> {
    if !checkpoint_path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(checkpoint_path)?;
    let snapshot: TimerSnapshot = serde_json::from_str(&raw)?;
    Ok(Some(snapshot))
}

/// Removes `active_timer.json` if present.
pub fn clear_active_timer_checkpoint(checkpoint_path: &Path) -> Result<(), StateStoreError> {
    if checkpoint_path.exists() {
        fs::remove_file(checkpoint_path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TimerStatus;
    use crate::timer_engine::start_timer;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pomodoro_state_store_test_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sqlite_wal_mode_and_parameterized_crud_work() {
        let dir = temp_dir("crud");
        let db_path = dir.join("pomodoro.db");
        let cp_path = dir.join("active_timer.json");

        let store = StateStore::open(&db_path, &cp_path).expect("open store");

        // Verify WAL mode
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");

        // Default presets seeded
        let presets = store.list_presets().unwrap();
        assert_eq!(presets.len(), 2);

        // Parameterized preset upsert/get/delete (including SQL-injection-like string)
        let custom = Preset {
            id: "custom'; DROP TABLE presets; --".to_string(),
            name: "Deep Work'; DELETE FROM presets;--".to_string(),
            mode: TimerMode::Custom,
            config: TimerConfig::default(),
            is_default: false,
            created_at_ms: 1000,
            updated_at_ms: 2000,
        };
        store.upsert_preset(&custom).unwrap();
        let fetched = store.get_preset(&custom.id).unwrap().expect("preset exists");
        assert_eq!(fetched.name, custom.name);
        assert!(store.delete_preset(&custom.id).unwrap());
        assert!(store.get_preset(&custom.id).unwrap().is_none());

        // Settings save/get
        let settings = AppSettings {
            sound_enabled: false,
            notifications_enabled: true,
            eye_break_sound_enabled: false,
            eye_break_notifications_enabled: true,
            selected_preset_id: "study-default".to_string(),
            theme: "dark".to_string(),
            updated_at_ms: 5000,
        };
        store.save_settings(&settings).unwrap();
        assert_eq!(store.get_settings().unwrap(), settings);

        // Session history append/list/clear
        let rec = SessionHistoryRecord {
            id: "hist-1".to_string(),
            preset_id: "work-default".to_string(),
            mode: TimerMode::Work,
            phase: CompletedPhaseKind::Focus,
            cycle: 1,
            started_at_ms: 1000,
            completed_at_ms: 1_501_000,
            duration_ms: 1_500_000,
            was_skipped: false,
        };
        store.append_history(&rec).unwrap();
        let list = store.list_history(10, 0).unwrap();
        assert_eq!(list, vec![rec]);
        store.clear_history().unwrap();
        assert!(store.list_history(10, 0).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_checkpoint_write_and_corruption_fallback_work() {
        let dir = temp_dir("checkpoint");
        let db_path = dir.join("pomodoro.db");
        let cp_path = dir.join("active_timer.json");

        let store = StateStore::open(&db_path, &cp_path).unwrap();
        let snap1 = start_timer(&TimerSnapshot::default(), 1_700_000_000_000);
        store.save_snapshot_and_checkpoint(&snap1).unwrap();

        let cp_loaded = read_active_timer_checkpoint(&cp_path).unwrap().unwrap();
        assert_eq!(cp_loaded, snap1);
        assert_eq!(cp_loaded.status, TimerStatus::Running);

        // Simulate native bridge writing a newer revision to active_timer.json
        let mut snap2 = snap1.clone();
        snap2.revision += 1;
        snap2.updated_at_ms += 5000;
        write_active_timer_checkpoint(&cp_path, &snap2).unwrap();
        assert_eq!(store.load_best_snapshot().unwrap().unwrap(), snap2);

        // Simulate corrupted active_timer.json: falls back cleanly to SQLite snapshot
        fs::write(&cp_path, b"{corrupted json").unwrap();
        assert_eq!(store.load_best_snapshot().unwrap().unwrap(), snap1);

        clear_active_timer_checkpoint(&cp_path).unwrap();
        assert!(read_active_timer_checkpoint(&cp_path).unwrap().is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
