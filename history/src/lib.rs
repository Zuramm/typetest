use std::path::{Path, PathBuf};
use std::time::Instant;

use logic::{
    CorrectionMode, DeleteWordMode, Difficulty, HeaderMode, HitReference, StopOnError, Input, InputKind, InputRules, TestMetrics, TestOutcome,
    TestRequirements, TestRunner,
};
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

    #[error("failed to migrate history schema")]
    Migrate(#[source] rusqlite::Error),

    #[error(
        "history database has schema version {found}, but this build only supports up to \
         version {supported}; update typetest or use a different --history-path"
    )]
    UnsupportedVersion { found: i64, supported: i64 },

    #[error("failed to record session")]
    RecordSession(#[source] rusqlite::Error),

    #[error("failed to record keystrokes")]
    RecordKeystrokes(#[source] rusqlite::Error),
}

/// Which library pieces a test came from (see `logic::library`); all `None` for a test run
/// on its own. The source's id goes in the `source` field next to it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Origin<'a> {
    /// The `[[profiles]]` entry the test ran in.
    pub profile: Option<&'a str>,
    pub generator: Option<&'a str>,
    pub drill: Option<&'a str>,
    /// Tests generated together share this id.
    pub suite: Option<i64>,
    pub suite_title: Option<&'a str>,
}

/// Where and how a test was run, the part of a session that doesn't come from the runner.
pub struct SessionContext<'a> {
    pub client: &'a str,
    pub origin: Origin<'a>,
    pub title: Option<&'a str>,
    pub language: Option<&'a str>,
    pub source: Option<&'a str>,
    pub options: SessionOptions,
    pub started_at_ms: u64,
}

/// Every option the test ran with, stored on the session so it can be reproduced.
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionOptions {
    pub rules: InputRules,
    pub standardize_typography: bool,
    pub header: HeaderMode,
    /// Word count of the `random` generator; `None` for verbatim text.
    pub random_words: Option<usize>,
    /// Speed of the pace caret shown during the test; `None` when it was off.
    pub pace_wpm: Option<f64>,
    /// What the hit error bar measured against; `None` when it was off.
    pub hit_reference: Option<HitReference>,
}

/// Everything known about one test, however it ended, handed to [`HistoryStore::record_session`].
///
/// `positions`/`kinds` are the frozen per-grapheme verdict from `TestRunner::correction()` at
/// record time (not re-derived later), so historical sessions keep what the correction
/// algorithm actually concluded even if that algorithm changes going forward.
/// `typed_positions` has one entry per input, see [`logic::typed_positions`].
pub struct SessionData<'a> {
    pub client: &'a str,
    pub origin: Origin<'a>,
    pub title: Option<&'a str>,
    pub language: Option<&'a str>,
    pub source: Option<&'a str>,
    pub options: SessionOptions,
    pub expected: &'a str,
    pub outcome: TestOutcome,
    /// Error or panic message when `outcome` is [`TestOutcome::Error`].
    pub error: Option<&'a str>,
    pub metrics: &'a TestMetrics,
    pub requirements: &'a TestRequirements,
    pub met_requirements: bool,
    pub started_at_ms: u64,
    pub timestamps: &'a [Instant],
    pub inputs: &'a [Input],
    pub positions: &'a [usize],
    pub kinds: &'a [InputKind],
    pub typed_positions: &'a [usize],
}

/// What happened when recording the supplementary (non-essential) parts of a session.
///
/// The `sessions` row itself is all-or-nothing with the call to `record_session` (a failure
/// there returns `Err` and nothing is persisted). `keystrokes` are recorded in their own
/// SAVEPOINT: a failure partway through discards only the keystroke rows, but must not be
/// silently swallowed, so it's reported back here instead of failing the whole call.
#[derive(Debug, Default)]
#[must_use = "a Some(error) here means keystrokes were NOT recorded and should be surfaced, not ignored"]
pub struct RecordOutcome {
    pub keystrokes_error: Option<HistoryError>,
}

/// Current schema version, stored in `PRAGMA user_version`. Bump it and add a match arm in
/// [`migrate`] for every schema change; never edit a migration that has shipped.
const SCHEMA_VERSION: i64 = 14;

/// Version 1: the original schema. Uses `IF NOT EXISTS` because databases created before
/// versioning was introduced already have these tables but report `user_version = 0`.
fn migrate_initial_schema(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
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
        ",
    )
}

/// Version 2: folds `corrections` into `keystrokes` and drops `seq`.
///
/// Every non-delete keystroke has exactly one correction, in the same order, so the n-th
/// `char` keystroke of a session gets the n-th correction row. The trailing `missed`
/// corrections (expected graphemes never typed) have no keystroke and are dropped; they are
/// derivable from `sessions.expected_text` and the highest recorded `position`. `expected` is
/// the grapheme of the (normalized) expected text at `position`, NULL past its end.
///
/// Keystroke order is now the table's rowid order (rows are inserted in typing order).
fn migrate_merge_corrections(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        ALTER TABLE keystrokes RENAME TO keystrokes_v1;

        CREATE TABLE keystrokes (
            session_id  INTEGER NOT NULL REFERENCES sessions(id),
            elapsed_ms  INTEGER NOT NULL,
            kind        TEXT    NOT NULL,
            character   TEXT,
            position    INTEGER,
            correction  TEXT,
            expected    TEXT
        );
        ",
    )?;

    let session_ids = tx
        .prepare("SELECT DISTINCT session_id FROM keystrokes_v1 ORDER BY session_id")?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut expected_stmt = tx.prepare("SELECT expected_text FROM sessions WHERE id = ?1")?;
    let mut keystrokes_stmt = tx.prepare(
        "SELECT elapsed_ms, kind, character FROM keystrokes_v1 WHERE session_id = ?1 ORDER BY seq",
    )?;
    let mut corrections_stmt = tx.prepare(
        "SELECT position, kind FROM corrections WHERE session_id = ?1 ORDER BY rowid",
    )?;

    for session_id in session_ids {
        let expected_text: String = expected_stmt
            .query_row([session_id], |r| r.get(0))
            .unwrap_or_default();
        let expected_text = logic::normalize(&expected_text);
        let expected = logic::graphemes(&expected_text);

        let mut corrections = corrections_stmt
            .query_map([session_id], |r| {
                Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter();

        let keystrokes = keystrokes_stmt
            .query_map([session_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        for (elapsed_ms, kind, character) in keystrokes {
            let correction = if is_delete_kind(&kind) {
                None
            } else {
                corrections.next()
            };
            insert_keystroke_v2(
                tx,
                session_id,
                elapsed_ms,
                &kind,
                character.as_deref(),
                correction.as_ref().map(|(p, k)| (*p, k.as_str())),
                &expected,
            )?;
        }
    }

    drop(expected_stmt);
    drop(keystrokes_stmt);
    drop(corrections_stmt);

    tx.execute_batch(
        "
        DROP TABLE keystrokes_v1;
        DROP TABLE corrections;
        ",
    )
}

/// Version 3: adds the test text's `language` and `source` to `sessions`. Both are NULL when
/// unknown (no input header and no CLI override), including for every pre-v3 session.
fn migrate_add_language_source(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        ALTER TABLE sessions ADD COLUMN language TEXT;
        ALTER TABLE sessions ADD COLUMN source   TEXT;
        ",
    )
}

/// Version 4: adds how a test ended (`outcome`: done / canceled / failed / error) and the
/// `error` message for errors. Earlier versions only ever saved finished tests, so every
/// existing row is `done`. `completed` stays, meaning `outcome = 'done'`.
fn migrate_add_outcome(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        ALTER TABLE sessions ADD COLUMN outcome TEXT NOT NULL DEFAULT 'done';
        ALTER TABLE sessions ADD COLUMN error   TEXT;
        ",
    )
}

/// Inserts one version-2 keystroke row (with `position`). Only for
/// [`migrate_merge_corrections`], which must keep writing the schema it shipped with.
fn insert_keystroke_v2(
    conn: &Connection,
    session_id: i64,
    elapsed_ms: i64,
    kind: &str,
    character: Option<&str>,
    correction: Option<(usize, &str)>,
    expected: &[&str],
) -> rusqlite::Result<()> {
    let position = correction.map(|(position, _)| position as i64);
    let correction_kind = correction.map(|(_, kind)| kind);
    let expected_grapheme = correction.and_then(|(position, _)| expected.get(position).copied());

    conn.prepare_cached(
        "INSERT INTO keystrokes (
            session_id, elapsed_ms, kind, character, position, correction, expected
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        session_id,
        elapsed_ms,
        kind,
        character,
        position,
        correction_kind,
        expected_grapheme,
    ])?;
    Ok(())
}

/// Version 5: stores every session option, and keystroke positions for deletes too.
///
/// `sessions` gets the input rules, text options and generator word count. They are NULL for
/// pre-v5 sessions, whose options were never recorded.
///
/// `keystrokes.position` becomes `expected_position` with a new `typed_position` next to it
/// (the table is rebuilt to keep them adjacent). Both are the grapheme index a keystroke
/// acted on: where a character landed, or where a delete cut the typed text back to. The
/// runner has always aligned naively, so old `char` rows get `typed_position = position`;
/// old delete rows have no recorded position and stay NULL.
fn migrate_add_options_and_typed_position(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        ALTER TABLE sessions ADD COLUMN delete_word_on_mistake          INTEGER;
        ALTER TABLE sessions ADD COLUMN delete_word_on_backspace        INTEGER;
        ALTER TABLE sessions ADD COLUMN delete_word_mode                TEXT;
        ALTER TABLE sessions ADD COLUMN delete_word_stop_at_punctuation INTEGER;
        ALTER TABLE sessions ADD COLUMN standardize_typography          INTEGER;
        ALTER TABLE sessions ADD COLUMN header_mode                     TEXT;
        ALTER TABLE sessions ADD COLUMN random_words                    INTEGER;

        ALTER TABLE keystrokes RENAME TO keystrokes_v4;

        CREATE TABLE keystrokes (
            session_id        INTEGER NOT NULL REFERENCES sessions(id),
            elapsed_ms        INTEGER NOT NULL,
            kind              TEXT    NOT NULL,
            character         TEXT,
            expected_position INTEGER,
            typed_position    INTEGER,
            correction        TEXT,
            expected          TEXT
        );

        INSERT INTO keystrokes (
            session_id, elapsed_ms, kind, character,
            expected_position, typed_position, correction, expected
        )
        SELECT session_id, elapsed_ms, kind, character, position, position, correction, expected
        FROM keystrokes_v4 ORDER BY rowid;

        DROP TABLE keystrokes_v4;
        ",
    )
}

/// Version 6: adds the test's `title` (shown above the text, e.g. practice progress). NULL when
/// the test had none, including for every pre-v6 session.
fn migrate_add_title(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN title TEXT;")
}

/// Version 7: adds the pace caret's speed (`pace_wpm`). NULL when it was off, including for
/// every pre-v7 session, which had no pace caret.
fn migrate_add_pace_wpm(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN pace_wpm REAL;")
}

/// Version 8: adds the hit error bar's mode (`hit_error_bar`: cadence / core). NULL when it
/// was off, including for every pre-v8 session. A cadence target is `pace_wpm`.
fn migrate_add_hit_error_bar(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN hit_error_bar TEXT;")
}

/// Version 9: adds the name of the profile a test ran in (`profile`). NULL for tests run on
/// their own, including every pre-v9 session.
fn migrate_add_profile(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN profile TEXT;")
}

/// Version 10: adds the stop-on-error rule (`stop_on_error`: off / letter / word). NULL for
/// pre-v10 sessions, which had none (the same as off).
fn migrate_add_stop_on_error(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN stop_on_error TEXT;")
}

/// Version 11: adds how input was lined up with the text (`correction`: letter / word). NULL
/// for pre-v11 sessions, which were all letter by letter.
fn migrate_add_correction(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN correction TEXT;")
}

/// Version 12: adds the generator, drill and suite a test came from (`generator`, `drill`,
/// `suite`, `suite_title`); the source's id goes in `source`. NULL for pre-v12 sessions.
fn migrate_add_origin(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "ALTER TABLE sessions ADD COLUMN generator   TEXT;
         ALTER TABLE sessions ADD COLUMN drill       TEXT;
         ALTER TABLE sessions ADD COLUMN suite       INTEGER;
         ALTER TABLE sessions ADD COLUMN suite_title TEXT;",
    )
}

/// Version 13: adds each keystroke's time in nanoseconds (`elapsed_ns`). `elapsed_ms` is cut
/// to whole milliseconds, so a gap stored as exactly 1000 ms could have been 999.6 ms, and
/// per-second metrics like consistency couldn't be reproduced from it. NULL before v13.
fn migrate_add_elapsed_ns(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE keystrokes ADD COLUMN elapsed_ns INTEGER;")
}

/// Version 14: adds the commit the recording program was built from (`build_commit`, e.g.
/// `75d4f53`, `+` for uncommitted changes), so a change in metrics can be traced to a change
/// in the code. NULL before v14 and for builds outside a git checkout.
fn migrate_add_build_commit(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN build_commit TEXT;")
}

/// The commit this program is built from, see `build.rs`.
pub const BUILD_COMMIT: Option<&str> = option_env!("TYPETEST_COMMIT");

fn migrate(conn: &mut Connection) -> Result<(), HistoryError> {
    let tx = conn.transaction().map_err(HistoryError::Migrate)?;
    let found: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(HistoryError::Migrate)?;

    if found > SCHEMA_VERSION {
        return Err(HistoryError::UnsupportedVersion {
            found,
            supported: SCHEMA_VERSION,
        });
    }

    for version in found..SCHEMA_VERSION {
        match version {
            0 => migrate_initial_schema(&tx),
            1 => migrate_merge_corrections(&tx),
            2 => migrate_add_language_source(&tx),
            3 => migrate_add_outcome(&tx),
            4 => migrate_add_options_and_typed_position(&tx),
            5 => migrate_add_title(&tx),
            6 => migrate_add_pace_wpm(&tx),
            7 => migrate_add_hit_error_bar(&tx),
            8 => migrate_add_profile(&tx),
            9 => migrate_add_stop_on_error(&tx),
            10 => migrate_add_correction(&tx),
            11 => migrate_add_origin(&tx),
            12 => migrate_add_elapsed_ns(&tx),
            13 => migrate_add_build_commit(&tx),
            _ => unreachable!("no migration from schema version {version}"),
        }
        .map_err(HistoryError::Migrate)?;
    }

    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(HistoryError::Migrate)?;
    tx.commit().map_err(HistoryError::Migrate)
}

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

        let mut conn = Connection::open(path).map_err(|source| HistoryError::Open {
            path: path.to_path_buf(),
            source,
        })?;

        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;")
            .map_err(|source| HistoryError::Open {
                path: path.to_path_buf(),
                source,
            })?;
        migrate(&mut conn)?;

        Ok(Self { conn })
    }

    /// Records one test from its runner. Metrics and the per-grapheme verdict are taken
    /// from `runner` now, see [`SessionData`].
    pub fn record_test(
        &mut self,
        context: &SessionContext,
        runner: &TestRunner,
        outcome: TestOutcome,
        error: Option<&str>,
        requirements: &TestRequirements,
        met_requirements: bool,
    ) -> Result<RecordOutcome, HistoryError> {
        let (positions, kinds, _, _) = runner.correction();
        let typed_positions = runner.typed_positions();
        let metrics = runner.metrics();
        self.record_session(&SessionData {
            client: context.client,
            origin: context.origin,
            title: context.title,
            language: context.language,
            source: context.source,
            options: context.options,
            expected: runner.expected(),
            outcome,
            error,
            metrics: &metrics,
            requirements,
            met_requirements,
            started_at_ms: context.started_at_ms,
            timestamps: runner.timestamps(),
            inputs: runner.inputs(),
            positions: &positions,
            kinds: &kinds,
            typed_positions: &typed_positions,
        })
    }

    /// Records one test, however it ended.
    ///
    /// Fails outright (nothing persisted) only if the `sessions` row itself can't be written.
    /// `keystrokes` are attempted in their own SAVEPOINT; if that hits an error partway
    /// through, only the keystroke rows are discarded (the SAVEPOINT rolls back on drop since
    /// it's never committed) while the `sessions` row still commits. That failure is returned
    /// in `RecordOutcome` rather than swallowed, so the caller can decide how to surface it.
    pub fn record_session(&mut self, data: &SessionData) -> Result<RecordOutcome, HistoryError> {
        let mut tx = self.conn.transaction().map_err(HistoryError::RecordSession)?;

        tx.execute(
            "INSERT INTO sessions (
                started_at_ms, client, difficulty, expected_text, completed, duration_ms,
                wpm, accuracy, consistency_raw, consistency,
                required_min_wpm, required_min_accuracy, required_min_consistency, met_requirements,
                language, source, outcome, error,
                delete_word_on_mistake, delete_word_on_backspace,
                delete_word_mode, delete_word_stop_at_punctuation,
                standardize_typography, header_mode, random_words, title, pace_wpm,
                hit_error_bar, profile, stop_on_error, correction,
                generator, drill, suite, suite_title, build_commit
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35,
                ?36
            )",
            params![
                data.started_at_ms as i64,
                data.client,
                difficulty_str(data.options.rules.difficulty),
                data.expected,
                data.outcome == TestOutcome::Done,
                logic::test_duration(data.timestamps).as_millis() as i64,
                data.metrics.wpm,
                data.metrics.accuracy,
                data.metrics.consistency_raw,
                data.metrics.consistency,
                data.requirements.min_wpm,
                data.requirements.min_accuracy,
                data.requirements.min_consistency,
                data.met_requirements,
                data.language,
                data.source,
                outcome_str(data.outcome),
                data.error,
                data.options.rules.delete_word_on_mistake,
                data.options.rules.delete_word_on_backspace,
                delete_word_mode_str(data.options.rules.delete_word.mode),
                data.options.rules.delete_word.stop_at_punctuation,
                data.options.standardize_typography,
                header_mode_str(data.options.header),
                data.options.random_words.map(|words| words as i64),
                data.title,
                data.options.pace_wpm,
                data.options.hit_reference.map(hit_reference_str),
                data.origin.profile,
                stop_on_error_str(data.options.rules.stop_on_error),
                correction_str(data.options.rules.correction),
                data.origin.generator,
                data.origin.drill,
                data.origin.suite,
                data.origin.suite_title,
                BUILD_COMMIT,
            ],
        )
        .map_err(HistoryError::RecordSession)?;

        let session_id = tx.last_insert_rowid();

        let keystrokes_error = insert_keystrokes(&mut tx, session_id, data)
            .err()
            .map(HistoryError::RecordKeystrokes);

        tx.commit().map_err(HistoryError::RecordSession)?;

        Ok(RecordOutcome { keystrokes_error })
    }
}

fn insert_keystrokes(
    tx: &mut Transaction,
    session_id: i64,
    data: &SessionData,
) -> rusqlite::Result<()> {
    let savepoint = tx.savepoint()?;
    let first_timestamp = data.timestamps.first().copied();
    let expected_text = logic::normalize(data.expected);
    let expected = logic::graphemes(&expected_text);
    // One verdict per typed character, in typing order. Letters a space skipped (word by word)
    // are missed without a keystroke of their own, so they don't take one.
    let mut corrections = data
        .positions
        .iter()
        .zip(data.kinds.iter())
        .filter(|(_, kind)| **kind != InputKind::Missed);
    let mut typed_positions = data.typed_positions.iter().copied();

    for (input, &at) in data.inputs.iter().zip(data.timestamps.iter()) {
        let elapsed = first_timestamp.map(|first| at - first).unwrap_or_default();
        let (kind, character) = match input {
            Input::Character(c) => ("char", Some(c.to_string())),
            Input::DeleteLetter => ("delete_letter", None),
            Input::DeleteWord(_) => ("delete_word", None),
        };
        let typed_position = typed_positions.next();
        // Deletes have no correction. The runner aligns naively (`correct_input_naive`),
        // so where a delete lands in the expected text is its typed position.
        let (expected_position, correction) = if is_delete_kind(kind) {
            (typed_position, None)
        } else {
            match corrections.next() {
                Some((&position, &kind)) => (Some(position), Some(correction_kind_str(kind))),
                None => (None, None),
            }
        };

        insert_keystroke(
            &savepoint,
            NewKeystroke {
                session_id,
                elapsed_ms: elapsed.as_millis() as i64,
                elapsed_ns: elapsed.as_nanos() as i64,
                kind,
                character: character.as_deref(),
                expected_position,
                typed_position,
                correction,
                expected: correction
                    .and(expected_position)
                    .and_then(|position| expected.get(position).copied()),
            },
        )?;
    }

    savepoint.commit()
}

/// One `keystrokes` row. `expected` is the grapheme of the normalized expected text at
/// `expected_position`, only for keystrokes with a correction.
struct NewKeystroke<'a> {
    session_id: i64,
    elapsed_ms: i64,
    elapsed_ns: i64,
    kind: &'a str,
    character: Option<&'a str>,
    expected_position: Option<usize>,
    typed_position: Option<usize>,
    correction: Option<&'a str>,
    expected: Option<&'a str>,
}

fn insert_keystroke(conn: &Connection, row: NewKeystroke) -> rusqlite::Result<()> {
    conn.prepare_cached(
        "INSERT INTO keystrokes (
            session_id, elapsed_ms, kind, character,
            expected_position, typed_position, correction, expected, elapsed_ns
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?
    .execute(params![
        row.session_id,
        row.elapsed_ms,
        row.kind,
        row.character,
        row.expected_position.map(|position| position as i64),
        row.typed_position.map(|position| position as i64),
        row.correction,
        row.expected,
        row.elapsed_ns,
    ])?;
    Ok(())
}

fn is_delete_kind(kind: &str) -> bool {
    matches!(kind, "delete_letter" | "delete_word")
}

fn difficulty_str(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Normal => "normal",
        Difficulty::Expert => "expert",
        Difficulty::Master => "master",
    }
}

fn delete_word_mode_str(mode: DeleteWordMode) -> &'static str {
    match mode {
        DeleteWordMode::Text => "text",
        DeleteWordMode::Expected => "expected",
    }
}

fn header_mode_str(mode: HeaderMode) -> &'static str {
    match mode {
        HeaderMode::Never => "never",
        HeaderMode::Auto => "auto",
        HeaderMode::Always => "always",
    }
}

fn correction_str(correction: CorrectionMode) -> &'static str {
    match correction {
        CorrectionMode::Letter => "letter",
        CorrectionMode::Word => "word",
    }
}

fn stop_on_error_str(stop: StopOnError) -> &'static str {
    match stop {
        StopOnError::Off => "off",
        StopOnError::Letter => "letter",
        StopOnError::Word => "word",
    }
}

fn hit_reference_str(reference: HitReference) -> &'static str {
    match reference {
        HitReference::Cadence { .. } => "cadence",
        HitReference::Core => "core",
    }
}

fn outcome_str(outcome: TestOutcome) -> &'static str {
    match outcome {
        TestOutcome::Done => "done",
        TestOutcome::Canceled => "canceled",
        TestOutcome::Failed => "failed",
        TestOutcome::Error => "error",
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
        typed_positions: &'a [usize],
    ) -> SessionData<'a> {
        SessionData {
            client: "cli",
            origin: Origin {
                profile: Some("bigrams"),
                generator: Some("permutation"),
                drill: Some("ladder"),
                suite: Some(7),
                suite_title: Some("n50 c3 r1"),
            },
            title: Some("batch 3/10"),
            language: Some("english"),
            source: None,
            options: SessionOptions::default(),
            expected: "hi",
            outcome: TestOutcome::Done,
            error: None,
            metrics,
            requirements,
            met_requirements: true,
            started_at_ms: 1_700_000_000_000,
            timestamps,
            inputs,
            positions,
            kinds,
            typed_positions,
        }
    }

    fn keystroke_rows(store: &HistoryStore) -> Vec<KeystrokeRow> {
        store
            .conn
            .prepare(
                "SELECT elapsed_ms, kind, character, expected_position, typed_position,
                        correction, expected
                 FROM keystrokes ORDER BY rowid",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    type KeystrokeRow = (
        i64,
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
    );

    /// `positions` is `(expected_position, typed_position)`, `correction` is
    /// `(correction, expected)`.
    fn row(
        elapsed_ms: i64,
        kind: &str,
        character: Option<&str>,
        positions: (Option<i64>, Option<i64>),
        correction: Option<(&str, Option<&str>)>,
    ) -> KeystrokeRow {
        (
            elapsed_ms,
            kind.to_string(),
            character.map(str::to_string),
            positions.0,
            positions.1,
            correction.map(|(k, _)| k.to_string()),
            correction.and_then(|(_, e)| e.map(str::to_string)),
        )
    }

    #[test]
    fn elapsed_ns_reproduces_the_seconds_consistency_counts() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let start = Instant::now();
        // The second window starts at 1000.9 ms; 2000.1 ms is 999.2 ms later and still in it,
        // though their `elapsed_ms` are 1000 apart.
        let timestamps = [0, 500_000_000, 1_000_900_000, 1_500_000_000, 2_000_100_000, 2_600_000_000]
            .map(|ns| start + Duration::from_nanos(ns));
        let inputs = vec![Input::Character('a'); timestamps.len()];
        let typed_positions: Vec<usize> = (0..timestamps.len()).collect();
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(&metrics, &requirements, &timestamps, &inputs, &[], &[], &typed_positions);
        assert!(store.record_session(&data).unwrap().keystrokes_error.is_none());

        let (elapsed_ms, elapsed_ns): (Vec<i64>, Vec<i64>) = store
            .conn
            .prepare("SELECT elapsed_ms, elapsed_ns FROM keystrokes ORDER BY rowid")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<(i64, i64)>>>()
            .unwrap()
            .into_iter()
            .unzip();
        assert_eq!(elapsed_ms[4] - elapsed_ms[2], 1000);
        let restored: Vec<Instant> = elapsed_ns
            .iter()
            .map(|&ns| start + Duration::from_nanos(ns as u64))
            .collect();
        assert_eq!(
            logic::consistency_by_second(&restored).to_bits(),
            logic::consistency_by_second(&timestamps).to_bits()
        );
    }

    #[test]
    fn record_and_query_session() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();

        let start = Instant::now();
        let timestamps = vec![
            start,
            start + Duration::from_millis(100),
            start + Duration::from_millis(250),
            start + Duration::from_millis(300),
        ];
        let inputs = vec![
            Input::Character('h'),
            Input::Character('x'),
            Input::DeleteLetter,
            Input::Character('y'),
        ];
        let positions = vec![0usize, 1usize];
        let kinds = vec![InputKind::Correct, InputKind::Incorrect];
        let typed_positions = vec![0usize, 1, 1, 1];
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(
            &metrics,
            &requirements,
            &timestamps,
            &inputs,
            &positions,
            &kinds,
            &typed_positions,
        );

        let outcome = store.record_session(&data).unwrap();
        assert!(outcome.keystrokes_error.is_none());

        let sessions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1);

        assert_eq!(
            keystroke_rows(&store),
            vec![
                row(0, "char", Some("h"), (Some(0), Some(0)), Some(("correct", Some("h")))),
                row(100, "char", Some("x"), (Some(1), Some(1)), Some(("incorrect", Some("i")))),
                row(250, "delete_letter", None, (Some(1), Some(1)), None),
                // Corrections ran out (caller passed fewer than char keystrokes).
                row(300, "char", Some("y"), (None, Some(1)), None),
            ]
        );

        type Row = (f64, bool, Option<String>, Option<String>, Option<String>);
        let (consistency_raw, met, title, language, source): Row = store
            .conn
            .query_row(
                "SELECT consistency_raw, met_requirements, title, language, source FROM sessions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(consistency_raw, 0.1);
        assert!(met);
        let elapsed_ns: Vec<i64> = store
            .conn
            .prepare("SELECT elapsed_ns FROM keystrokes ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(elapsed_ns, [0, 100_000_000, 250_000_000, 300_000_000]);
        let build_commit: Option<String> = store
            .conn
            .query_row("SELECT build_commit FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(build_commit.as_deref(), BUILD_COMMIT);
        assert!(BUILD_COMMIT.is_some(), "built from a git checkout");
        assert_eq!(title.as_deref(), Some("batch 3/10"));
        let profile: Option<String> = store
            .conn
            .query_row("SELECT profile FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(profile.as_deref(), Some("bigrams"));
        let origin: (String, String, i64, String) = store
            .conn
            .query_row("SELECT generator, drill, suite, suite_title FROM sessions", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        assert_eq!(origin, ("permutation".into(), "ladder".into(), 7, "n50 c3 r1".into()));
        assert_eq!(language.as_deref(), Some("english"));
        assert_eq!(source, None);
    }

    fn session_outcome(store: &HistoryStore) -> (String, bool, Option<String>) {
        store
            .conn
            .query_row("SELECT outcome, completed, error FROM sessions", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap()
    }

    #[test]
    fn records_done_outcome() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(&metrics, &requirements, &[], &[], &[], &[], &[]);
        let _ = store.record_session(&data).unwrap();
        assert_eq!(session_outcome(&store), ("done".to_string(), true, None));
    }

    #[test]
    fn records_canceled_test_from_runner() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let mut runner = TestRunner::new("hello");
        runner.character('h');
        runner.character('e');
        let context = SessionContext {
            client: "tui",
            origin: Origin::default(),
            title: None,
            language: None,
            source: None,
            options: SessionOptions::default(),
            started_at_ms: 0,
        };

        let outcome = store
            .record_test(&context, &runner, TestOutcome::Canceled, None, &sample_requirements(), false)
            .unwrap();
        assert!(outcome.keystrokes_error.is_none());

        assert_eq!(session_outcome(&store), ("canceled".to_string(), false, None));
        let corrections: Vec<_> = keystroke_rows(&store)
            .into_iter()
            .map(|(_, kind, character, position, _, correction, _)| (kind, character, position, correction))
            .collect();
        assert_eq!(
            corrections,
            vec![
                ("char".to_string(), Some("h".to_string()), Some(0), Some("correct".to_string())),
                ("char".to_string(), Some("e".to_string()), Some(1), Some("correct".to_string())),
            ]
        );
    }

    #[test]
    fn records_error_message() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let mut data = sample_data(&metrics, &requirements, &[], &[], &[], &[], &[]);
        data.outcome = TestOutcome::Error;
        data.error = Some("terminal went away");
        let _ = store.record_session(&data).unwrap();
        assert_eq!(
            session_outcome(&store),
            ("error".to_string(), false, Some("terminal went away".to_string()))
        );
    }

    #[test]
    fn migrates_v3_sessions_to_done_outcome() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        migrate_initial_schema(&tx).unwrap();
        migrate_merge_corrections(&tx).unwrap();
        migrate_add_language_source(&tx).unwrap();
        tx.pragma_update(None, "user_version", 3).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO sessions VALUES
                (1, 0, 'cli', 'normal', 'hi', 1, 300, 1, 1, 0, 100, 0, 0, 0, 1, NULL, NULL);",
        )
        .unwrap();

        migrate(&mut conn).unwrap();
        let store = HistoryStore { conn };

        assert_eq!(session_outcome(&store), ("done".to_string(), true, None));
    }

    type StoredOptions = (
        String,
        Option<bool>,
        Option<bool>,
        Option<String>,
        Option<bool>,
        Option<bool>,
        Option<String>,
        Option<i64>,
    );

    fn session_options(store: &HistoryStore) -> StoredOptions {
        store
            .conn
            .query_row(
                "SELECT difficulty, delete_word_on_mistake, delete_word_on_backspace,
                        delete_word_mode, delete_word_stop_at_punctuation,
                        standardize_typography, header_mode, random_words
                 FROM sessions",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                },
            )
            .unwrap()
    }

    #[test]
    fn migrates_v5_sessions_without_title() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        migrate_initial_schema(&tx).unwrap();
        migrate_merge_corrections(&tx).unwrap();
        migrate_add_language_source(&tx).unwrap();
        migrate_add_outcome(&tx).unwrap();
        migrate_add_options_and_typed_position(&tx).unwrap();
        tx.pragma_update(None, "user_version", 5).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO sessions (
                started_at_ms, client, difficulty, expected_text, completed, duration_ms,
                wpm, accuracy, consistency_raw, consistency, required_min_wpm,
                required_min_accuracy, required_min_consistency, met_requirements
            ) VALUES (0, 'cli', 'normal', 'hi', 1, 300, 1, 1, 0, 100, 0, 0, 0, 1);",
        )
        .unwrap();

        migrate(&mut conn).unwrap();

        let title: Option<String> = conn
            .query_row("SELECT title FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, None);
    }

    #[test]
    fn word_by_word_keystrokes_get_their_own_verdicts() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let mut runner = TestRunner::with_correction("ab cd", CorrectionMode::Word);
        for c in "a cx".chars() {
            runner.character(c);
        }
        let context = SessionContext {
            client: "tui",
            origin: Origin::default(),
            title: None,
            language: None,
            source: None,
            options: SessionOptions::default(),
            started_at_ms: 0,
        };
        let _ = store
            .record_test(&context, &runner, TestOutcome::Canceled, None, &sample_requirements(), false)
            .unwrap();
        let verdicts: Vec<(String, Option<String>, Option<String>)> = store
            .conn
            .prepare("SELECT character, correction, expected FROM keystrokes ORDER BY rowid")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let row = |c: &str, kind: &str, expected: &str| (c.to_owned(), Some(kind.to_owned()), Some(expected.to_owned()));
        // The skipped "b" takes no keystroke, so the space and "cx" line up with " cd".
        assert_eq!(
            verdicts,
            vec![row("a", "correct", "a"), row(" ", "correct", " "), row("c", "correct", "c"), row("x", "incorrect", "d")]
        );
    }

    #[test]
    fn records_session_options() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let mut data = sample_data(&metrics, &requirements, &[], &[], &[], &[], &[]);
        data.options = SessionOptions {
            rules: InputRules {
                difficulty: Difficulty::Expert,
                delete_word_on_mistake: true,
                delete_word_on_backspace: false,
                delete_word: logic::DeleteWord {
                    mode: DeleteWordMode::Expected,
                    stop_at_punctuation: true,
                },
                stop_on_error: StopOnError::Word,
                correction: CorrectionMode::Word,
            },
            standardize_typography: true,
            header: HeaderMode::Never,
            random_words: Some(25),
            pace_wpm: Some(55.0),
            hit_reference: Some(HitReference::cadence(55.0)),
        };
        let _ = store.record_session(&data).unwrap();

        let (pace_wpm, hit_error_bar): (Option<f64>, Option<String>) = store
            .conn
            .query_row("SELECT pace_wpm, hit_error_bar FROM sessions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(pace_wpm, Some(55.0));
        assert_eq!(hit_error_bar.as_deref(), Some("cadence"));
        let stop: Option<String> = store
            .conn
            .query_row("SELECT stop_on_error FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stop.as_deref(), Some("word"));
        let correction: Option<String> = store
            .conn
            .query_row("SELECT correction FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(correction.as_deref(), Some("word"));

        assert_eq!(
            session_options(&store),
            (
                "expert".to_string(),
                Some(true),
                Some(false),
                Some("expected".to_string()),
                Some(true),
                Some(true),
                Some("never".to_string()),
                Some(25),
            )
        );
    }

    #[test]
    fn records_delete_word_positions_from_runner() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let mut runner = TestRunner::new("one two");
        for c in "one tw".chars() {
            runner.character(c);
        }
        runner.delete_word(logic::DeleteWord::default());
        runner.character('t');
        let context = SessionContext {
            client: "cli",
            origin: Origin::default(),
            title: None,
            language: None,
            source: None,
            options: SessionOptions::default(),
            started_at_ms: 0,
        };
        let _ = store
            .record_test(&context, &runner, TestOutcome::Canceled, None, &sample_requirements(), false)
            .unwrap();

        let positions: Vec<_> = keystroke_rows(&store)
            .into_iter()
            .map(|(_, kind, _, expected_position, typed_position, _, _)| {
                (kind, expected_position, typed_position)
            })
            .skip(5)
            .collect();
        assert_eq!(
            positions,
            vec![
                ("char".to_string(), Some(5), Some(5)),
                ("delete_word".to_string(), Some(4), Some(4)),
                ("char".to_string(), Some(4), Some(4)),
            ]
        );
    }

    #[test]
    fn migrates_v4_keystrokes_to_expected_and_typed_positions() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        migrate_initial_schema(&tx).unwrap();
        migrate_merge_corrections(&tx).unwrap();
        migrate_add_language_source(&tx).unwrap();
        migrate_add_outcome(&tx).unwrap();
        tx.pragma_update(None, "user_version", 4).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            "
            INSERT INTO sessions VALUES
                (1, 0, 'cli', 'normal', 'hi', 1, 300, 1, 1, 0, 100, 0, 0, 0, 1, NULL, NULL,
                 'done', NULL);
            INSERT INTO keystrokes VALUES
                (1, 0,   'char', 'h', 0, 'correct', 'h'),
                (1, 100, 'char', 'x', 1, 'incorrect', 'i'),
                (1, 200, 'delete_letter', NULL, NULL, NULL, NULL),
                (1, 300, 'char', 'i', 1, 'correct', 'i');
            ",
        )
        .unwrap();

        migrate(&mut conn).unwrap();
        let store = HistoryStore { conn };

        assert_eq!(
            keystroke_rows(&store),
            vec![
                row(0, "char", Some("h"), (Some(0), Some(0)), Some(("correct", Some("h")))),
                row(100, "char", Some("x"), (Some(1), Some(1)), Some(("incorrect", Some("i")))),
                row(200, "delete_letter", None, (None, None), None),
                row(300, "char", Some("i"), (Some(1), Some(1)), Some(("correct", Some("i")))),
            ]
        );
        assert_eq!(
            session_options(&store),
            ("normal".to_string(), None, None, None, None, None, None, None)
        );
    }

    #[test]
    fn open_in_memory_does_not_error() {
        assert!(HistoryStore::open(Path::new(":memory:")).is_ok());
    }

    #[test]
    fn open_sets_latest_schema_version() {
        let store = HistoryStore::open(Path::new(":memory:")).unwrap();
        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn open_rejects_newer_schema_version() {
        let path = std::env::temp_dir().join(format!(
            "typetest-history-too-new-{}.sqlite3",
            std::process::id()
        ));
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();

        let result = HistoryStore::open(&path);
        let _ = std::fs::remove_file(&path);

        assert!(matches!(
            result,
            Err(HistoryError::UnsupportedVersion { found, supported })
                if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION
        ));
    }

    #[test]
    fn migrates_unversioned_database_merging_corrections_into_keystrokes() {
        let mut conn = Connection::open_in_memory().unwrap();
        // A pre-versioning database: version-1 schema, `user_version` still 0.
        let tx = conn.transaction().unwrap();
        migrate_initial_schema(&tx).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            "
            INSERT INTO sessions VALUES
                (1, 0, 'cli', 'normal', 'hi', 1, 300, 1, 1, 0, 100, 0, 0, 0, 1),
                (2, 0, 'cli', 'normal', 'ab', 0, 100, 1, 1, 0, 100, 0, 0, 0, 1);

            -- Inserted out of `seq` order to check the migration orders by `seq`.
            INSERT INTO keystrokes VALUES
                (1, 2, 200, 'delete_letter', NULL),
                (1, 0, 0,   'char', 'h'),
                (1, 1, 100, 'char', 'x'),
                (1, 3, 300, 'char', 'i'),
                (1, 4, 400, 'char', 'z'),
                (2, 0, 0,   'char', 'a');

            INSERT INTO corrections VALUES
                (1, 0, 'correct'),
                (1, 1, 'incorrect'),
                (1, 1, 'correct'),
                (1, 2, 'additional'),
                (2, 0, 'correct'),
                (2, 1, 'missed');
            ",
        )
        .unwrap();

        migrate(&mut conn).unwrap();
        let store = HistoryStore { conn };

        assert_eq!(
            keystroke_rows(&store),
            vec![
                row(0, "char", Some("h"), (Some(0), Some(0)), Some(("correct", Some("h")))),
                row(100, "char", Some("x"), (Some(1), Some(1)), Some(("incorrect", Some("i")))),
                row(200, "delete_letter", None, (None, None), None),
                row(300, "char", Some("i"), (Some(1), Some(1)), Some(("correct", Some("i")))),
                row(400, "char", Some("z"), (Some(2), Some(2)), Some(("additional", None))),
                // Trailing `missed` correction for session 2 has no keystroke and is dropped.
                row(0, "char", Some("a"), (Some(0), Some(0)), Some(("correct", Some("a")))),
            ]
        );

        let corrections_table: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'corrections'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(corrections_table, 0);
    }

    #[test]
    fn keystroke_failure_is_reported_and_isolated_from_session() {
        let mut store = HistoryStore::open(Path::new(":memory:")).unwrap();
        // Force every keystroke insert to fail without touching sessions.
        store
            .conn
            .execute_batch("DROP TABLE keystrokes;")
            .unwrap();

        let timestamps = vec![Instant::now()];
        let inputs = vec![Input::Character('h')];
        let positions = vec![0usize];
        let kinds = vec![InputKind::Correct];
        let typed_positions = vec![0usize];
        let metrics = sample_metrics();
        let requirements = sample_requirements();
        let data = sample_data(
            &metrics,
            &requirements,
            &timestamps,
            &inputs,
            &positions,
            &kinds,
            &typed_positions,
        );

        let outcome = store.record_session(&data).unwrap();
        assert!(matches!(
            outcome.keystrokes_error,
            Some(HistoryError::RecordKeystrokes(_))
        ));

        let sessions: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 1, "session row must still commit");
    }
}
