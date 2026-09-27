use std::path::{Path, PathBuf};
use std::time::Instant;

use logic::{Difficulty, Input, InputKind, TestMetrics, TestRequirements};
use rusqlite::{params, Connection, Transaction};
use thiserror::Error;

pub fn default_history_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typetest")
        .join("history.sqlite3")
}

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("failed to create history directory at {}", path.display())]
    CreateDir {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to open history database at {}", path.display())]
    Open {
        path: PathBuf,
        source: rusqlite::Error,
    },

    #[error("failed to initialize history schema")]
    Migrate(#[source] rusqlite::Error),

    #[error("failed to record session")]
    RecordSession(#[source] rusqlite::Error),

    #[error("failed to record keystrokes")]
    RecordKeystrokes(#[source] rusqlite::Error),

    #[error("failed to record corrections")]
    RecordCorrections(#[source] rusqlite::Error),
}

/// Everything known about one completed test, handed to [`HistoryStore::record_session`].
///
/// `positions`/`kinds` are the frozen per-grapheme verdict from `TestRunner::correction()` at
/// record time (not re-derived later), so historical sessions keep what the correction
/// algorithm actually concluded even if that algorithm changes going forward.
pub struct SessionData<'a> {
    pub client: &'a str,
    pub difficulty: Difficulty,
    pub expected: &'a str,
    pub completed: bool,
    pub metrics: &'a TestMetrics,
    pub requirements: &'a TestRequirements,
    pub met_requirements: bool,
    pub started_at_ms: u64,
    pub timestamps: &'a [Instant],
    pub inputs: &'a [Input],
    pub positions: &'a [usize],
    pub kinds: &'a [InputKind],
}

/// What happened when recording the supplementary (non-essential) parts of a session.
///
/// The `sessions` row itself is all-or-nothing with the call to `record_session` (a failure
/// there returns `Err` and nothing is persisted). `keystrokes` and `corrections` are each
/// recorded in their own SAVEPOINT: a failure partway through one group discards only that
/// group's rows, but must not be silently swallowed, so it's reported back here instead of
/// failing the whole call.
#[derive(Debug, Default)]
#[must_use = "a Some(error) here means keystrokes or corrections were NOT recorded and should be surfaced, not ignored"]
pub struct RecordOutcome {
    pub keystrokes_error: Option<HistoryError>,
    pub corrections_error: Option<HistoryError>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sessions (
    id                       INTEGER PRIMARY KEY,
    started_at_ms            INTEGER NOT NULL,
    client                   TEXT    NOT NULL,
    difficulty               TEXT    NOT NULL,
    expected_text            TEXT    NOT NULL,
    completed                INTEGER NOT NULL,
    duration_ms              INTEGER NOT NULL,
    wpm                      REAL    NOT NULL,
    accuracy                 REAL    NOT NULL,
    consistency_raw          REAL    NOT NULL,
    consistency              REAL    NOT NULL,
    required_min_wpm         REAL    NOT NULL,
    required_min_accuracy    REAL    NOT NULL,
    required_min_consistency REAL    NOT NULL,
    met_requirements         INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS keystrokes (
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    seq         INTEGER NOT NULL,
    elapsed_ms  INTEGER NOT NULL,
    kind        TEXT    NOT NULL,
    character   TEXT
);

CREATE TABLE IF NOT EXISTS corrections (
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    position    INTEGER NOT NULL,
    kind        TEXT    NOT NULL
);
";

pub struct HistoryStore {
    conn: Connection,
}

impl Drop for HistoryStore {
    /// Best-effort: merges the WAL back into the main database file and truncates the
    /// sidecar `-wal`/`-shm` files on clean shutdown, so the on-disk state looks like a
    /// single file at rest. Not required for durability (WAL already fsyncs on commit;
    /// see `HistoryStore::open`), purely cosmetic cleanup, so errors here are ignored.
    fn drop(&mut self) {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
}

impl HistoryStore {
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|source| HistoryError::CreateDir {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }

        let conn = Connection::open(path).map_err(|source| HistoryError::Open {
            path: path.to_path_buf(),
            source,
        })?;

        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;")
            .map_err(HistoryError::Migrate)?;
        conn.execute_batch(SCHEMA).map_err(HistoryError::Migrate)?;

        Ok(Self { conn })
    }

    /// Records one completed test.
    ///
    /// Fails outright (nothing persisted) only if the `sessions` row itself can't be written.
    /// `keystrokes` and `corrections` are each attempted in their own SAVEPOINT; if either
    /// group hits an error partway through, only that group's rows are discarded (the
    /// SAVEPOINT rolls back on drop since it's never committed) while the `sessions` row and
    /// the other group still commit. Those per-group failures are returned in `RecordOutcome`
    /// rather than swallowed, so the caller can decide how to surface them.
    pub fn record_session(&mut self, data: &SessionData) -> Result<RecordOutcome, HistoryError> {
        let mut tx = self.conn.transaction().map_err(HistoryError::RecordSession)?;

        tx.execute(
            "INSERT INTO sessions (
                started_at_ms, client, difficulty, expected_text, completed, duration_ms,
                wpm, accuracy, consistency_raw, consistency,
                required_min_wpm, required_min_accuracy, required_min_consistency, met_requirements
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                data.started_at_ms as i64,
                data.client,
                difficulty_str(data.difficulty),
                data.expected,
                data.completed,
                logic::test_duration(data.timestamps).as_millis() as i64,
                data.metrics.wpm,
                data.metrics.accuracy,
                data.metrics.consistency_raw,
                data.metrics.consistency,
                data.requirements.min_wpm,
                data.requirements.min_accuracy,
                data.requirements.min_consistency,
                data.met_requirements,
            ],
        )
        .map_err(HistoryError::RecordSession)?;

        let session_id = tx.last_insert_rowid();

        let keystrokes_error = insert_keystrokes(&mut tx, session_id, data)
            .err()
            .map(HistoryError::RecordKeystrokes);
        let corrections_error = insert_corrections(&mut tx, session_id, data)
            .err()
            .map(HistoryError::RecordCorrections);

        tx.commit().map_err(HistoryError::RecordSession)?;

        Ok(RecordOutcome {
            keystrokes_error,
            corrections_error,
        })
    }
}

fn insert_keystrokes(
    tx: &mut Transaction,
    session_id: i64,
    data: &SessionData,
) -> rusqlite::Result<()> {
    let savepoint = tx.savepoint()?;
    let first_timestamp = data.timestamps.first().copied();

    for (seq, (input, &at)) in data.inputs.iter().zip(data.timestamps.iter()).enumerate() {
        let elapsed_ms = first_timestamp
            .map(|first| (at - first).as_millis() as i64)
            .unwrap_or(0);
        let (kind, character) = match input {
            Input::Character(c) => ("char", Some(c.to_string())),
            Input::DeleteLetter => ("delete_letter", None),
            Input::DeleteWord => ("delete_word", None),
        };

        savepoint.execute(
            "INSERT INTO keystrokes (session_id, seq, elapsed_ms, kind, character)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, seq as i64, elapsed_ms, kind, character],
        )?;
    }

    savepoint.commit()
}

fn insert_corrections(
    tx: &mut Transaction,
    session_id: i64,
    data: &SessionData,
) -> rusqlite::Result<()> {
    let savepoint = tx.savepoint()?;

    for (&position, &kind) in data.positions.iter().zip(data.kinds.iter()) {
        savepoint.execute(
            "INSERT INTO corrections (session_id, position, kind) VALUES (?1, ?2, ?3)",
            params![session_id, position as i64, correction_kind_str(kind)],
        )?;
    }

    savepoint.commit()
}

fn difficulty_str(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Normal => "normal",
        Difficulty::Expert => "expert",
        Difficulty::Master => "master",
    }
}

fn correction_kind_str(kind: InputKind) -> &'static str {
    match kind {
        InputKind::Correct => "correct",
        InputKind::Incorrect => "incorrect",
        InputKind::Additional => "additional",
        InputKind::Missed => "missed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample_metrics() -> TestMetrics {
        TestMetrics {
            wpm: 42.0,
            accuracy: 0.9,
            consistency_raw: 0.1,
            consistency: 88.0,
        }
    }

    fn sample_requirements() -> TestRequirements {
        TestRequirements {
            min_wpm: 10.0,
            min_accuracy: 50.0,
            min_consistency: 0.0,
        }
    }

    fn sample_data<'a>(
        metrics: &'a TestMetrics,
        requirements: &'a TestRequirements,
        timestamps: &'a [Instant],
        inputs: &'a [Input],
        positions: &'a [usize],
        kinds: &'a [InputKind],
    ) -> SessionData<'a> {
        SessionData {
            client: "cli",
            difficulty: Difficulty::Normal,
            expected: "hi",
            completed: true,
            metrics,
            requirements,
            met_requirements: true,
            started_at_ms: 1_700_000_000_000,
            timestamps,
            inputs,
            positions,
            kinds,
        }
    }

    #[test]
    fn record_and_query_session() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();

        let start = Instant::now();
        let timestamps = vec![
            start,
            start + Duration::from_millis(100),
            start + Duration::from_millis(250),
        ];
        let inputs = vec![
            Input::Character('h'),
            Input::Character('i'),
            Input::DeleteLetter,
        ];
        let positions = vec![0usize, 1usize];
        let kinds = vec![InputKind::Correct, InputKind::Incorrect];
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(
            &metrics,
            &requirements,
            &timestamps,
            &inputs,
            &positions,
            &kinds,
        );

        let outcome = store.record_session(&data).unwrap();
        assert!(outcome.keystrokes_error.is_none());
        assert!(outcome.corrections_error.is_none());

        let sessions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1);

        let keystrokes: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM keystrokes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(keystrokes, 3);

        let corrections: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(corrections, 2);

        let (consistency_raw, met): (f64, bool) = store
            .conn
            .query_row(
                "SELECT consistency_raw, met_requirements FROM sessions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(consistency_raw, 0.1);
        assert!(met);

        let incorrect_kind: String = store
            .conn
            .query_row("SELECT kind FROM corrections WHERE position = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(incorrect_kind, "incorrect");
    }

    #[test]
    fn open_in_memory_does_not_error() {
        assert!(HistoryStore::open(Path::new(":memory:")).is_ok());
    }

    #[test]
    fn keystroke_failure_is_reported_and_isolated_from_session_and_corrections() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        // Force every keystroke insert to fail without touching sessions/corrections.
        store
            .conn
            .execute_batch("DROP TABLE keystrokes;")
            .unwrap();

        let timestamps = vec![Instant::now()];
        let inputs = vec![Input::Character('h')];
        let positions = vec![0usize];
        let kinds = vec![InputKind::Correct];
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(
            &metrics,
            &requirements,
            &timestamps,
            &inputs,
            &positions,
            &kinds,
        );

        let outcome = store.record_session(&data).unwrap();
        assert!(matches!(
            outcome.keystrokes_error,
            Some(HistoryError::RecordKeystrokes(_))
        ));
        assert!(outcome.corrections_error.is_none());

        let sessions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1, "session row must still commit");

        let corrections: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(corrections, 1, "corrections must still commit");
    }

    #[test]
    fn correction_failure_is_reported_and_isolated_from_session_and_keystrokes() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        // Force every correction insert to fail without touching sessions/keystrokes.
        store
            .conn
            .execute_batch("DROP TABLE corrections;")
            .unwrap();

        let timestamps = vec![Instant::now()];
        let inputs = vec![Input::Character('h')];
        let positions = vec![0usize];
        let kinds = vec![InputKind::Correct];
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(
            &metrics,
            &requirements,
            &timestamps,
            &inputs,
            &positions,
            &kinds,
        );

        let outcome = store.record_session(&data).unwrap();
        assert!(outcome.keystrokes_error.is_none());
        assert!(matches!(
            outcome.corrections_error,
            Some(HistoryError::RecordCorrections(_))
        ));

        let sessions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1, "session row must still commit");

        let keystrokes: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM keystrokes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(keystrokes, 1, "keystrokes must still commit");
    }
}
