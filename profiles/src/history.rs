//! `typetest.history`: easy read-only questions about the history database, so scripts
//! rarely need raw SQL. Times are `os.time()` seconds; accuracy and consistency are percent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mlua::serde::SerializeOptions;
use mlua::{Lua, LuaSerdeExt, Table, Value};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

/// The read-only connection, opened on first use and shared by `query` and `history.*`.
#[derive(Clone)]
pub(crate) struct Database {
    path: PathBuf,
    connection: Arc<Mutex<Option<Connection>>>,
}

impl Database {
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            connection: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> mlua::Result<T> {
        let mut connection = self.connection.lock().unwrap_or_else(|e| e.into_inner());
        if connection.is_none() {
            let opened = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| mlua::Error::runtime(format!("failed to open {}: {e}", self.path.display())))?;
            *connection = Some(opened);
        }
        f(connection.as_ref().expect("opened above")).map_err(mlua::Error::runtime)
    }
}

/// Which sessions `sessions` and `summary` look at. All optional; `before` because `until`
/// is a Lua keyword.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    since: Option<f64>,
    before: Option<f64>,
    profile: Option<String>,
    source: Option<String>,
    generator: Option<String>,
    drill: Option<String>,
    suite: Option<i64>,
    title: Option<String>,
    client: Option<String>,
    outcome: Option<String>,
    completed: Option<bool>,
    limit: Option<u32>,
}

/// Columns newer databases have; older ones read as NULL.
const OPTIONAL_COLUMNS: [&str; 8] = ["profile", "title", "language", "source", "generator", "drill", "suite", "suite_title"];

impl Filter {
    /// The WHERE clause. Filtering on a column the database doesn't have yet (`profile`,
    /// `generator`, ...) matches nothing rather than failing.
    fn sql_for(&self, connection: &Connection) -> Result<(String, Vec<Sql>), String> {
        let (mut filter, params) = self.sql();
        for column in OPTIONAL_COLUMNS {
            if column_or_null(connection, column)?.starts_with("NULL") {
                filter = filter.replace(&format!("{column} = ?"), "NULL = ?");
            }
        }
        Ok((filter, params))
    }

    fn sql(&self) -> (String, Vec<Sql>) {
        let mut clauses = Vec::new();
        let mut params = Vec::new();
        let mut add = |clause: &str, param: Sql| {
            clauses.push(clause.to_owned());
            params.push(param);
        };
        if let Some(since) = self.since {
            add("started_at_ms >= ?", Sql::Integer((since * 1000.0) as i64));
        }
        if let Some(before) = self.before {
            add("started_at_ms < ?", Sql::Integer((before * 1000.0) as i64));
        }
        for (column, value) in [
            ("profile", &self.profile),
            ("source", &self.source),
            ("generator", &self.generator),
            ("drill", &self.drill),
            ("title", &self.title),
            ("client", &self.client),
            ("outcome", &self.outcome),
        ] {
            if let Some(value) = value {
                add(&format!("{column} = ?"), Sql::Text(value.clone()));
            }
        }
        if let Some(suite) = self.suite {
            add("suite = ?", Sql::Integer(suite));
        }
        if let Some(completed) = self.completed {
            add("completed = ?", Sql::Integer(completed as i64));
        }
        let filter = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        (filter, params)
    }
}

#[derive(Debug, Serialize)]
struct SessionRow {
    id: i64,
    /// `os.time()` seconds.
    started_at: f64,
    /// Seconds from the first to the last keystroke.
    duration: f64,
    wpm: f64,
    accuracy: f64,
    consistency: f64,
    outcome: String,
    completed: bool,
    met_requirements: bool,
    client: String,
    profile: Option<String>,
    title: Option<String>,
    language: Option<String>,
    source: Option<String>,
    generator: Option<String>,
    drill: Option<String>,
    suite: Option<i64>,
    suite_title: Option<String>,
    difficulty: String,
    text: String,
}

/// `column`, or `NULL AS column` when the database predates it (it is opened read-only, so an
/// older build's database can't be migrated here).
fn column_or_null(connection: &Connection, column: &str) -> Result<String, String> {
    let exists: bool = connection
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name = ?",
            [column],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(if exists { column.to_owned() } else { format!("NULL AS {column}") })
}

fn sessions(connection: &Connection, filter: &Filter) -> Result<Vec<SessionRow>, String> {
    let (filter_sql, mut params) = filter.sql_for(connection)?;
    let optional = OPTIONAL_COLUMNS
        .iter()
        .map(|column| column_or_null(connection, column))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let mut sql = format!(
        "SELECT id, started_at_ms, duration_ms, wpm, accuracy, consistency, outcome, completed,
                met_requirements, client, {optional}, difficulty, expected_text
         FROM sessions{filter_sql} ORDER BY started_at_ms DESC"
    );
    if let Some(limit) = filter.limit {
        sql.push_str(" LIMIT ?");
        params.push(Sql::Integer(limit as i64));
    }
    let mut statement = connection.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(params), |r| {
            Ok(SessionRow {
                id: r.get(0)?,
                started_at: r.get::<_, i64>(1)? as f64 / 1000.0,
                duration: r.get::<_, i64>(2)? as f64 / 1000.0,
                wpm: r.get(3)?,
                accuracy: r.get::<_, f64>(4)? * 100.0,
                consistency: r.get(5)?,
                outcome: r.get(6)?,
                completed: r.get(7)?,
                met_requirements: r.get(8)?,
                client: r.get(9)?,
                profile: r.get(10)?,
                title: r.get(11)?,
                language: r.get(12)?,
                source: r.get(13)?,
                generator: r.get(14)?,
                drill: r.get(15)?,
                suite: r.get(16)?,
                suite_title: r.get(17)?,
                difficulty: r.get(18)?,
                text: r.get(19)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[derive(Debug, Serialize)]
struct Summary {
    tests: i64,
    minutes: f64,
    wpm: Option<f64>,
    accuracy: Option<f64>,
    consistency: Option<f64>,
    best_wpm: Option<f64>,
}

fn summary(connection: &Connection, filter: &Filter) -> Result<Summary, String> {
    let (filter_sql, params) = filter.sql_for(connection)?;
    let sql = format!(
        "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0) / 60000.0, AVG(wpm), AVG(accuracy) * 100,
                AVG(consistency), MAX(wpm)
         FROM sessions{filter_sql}"
    );
    connection
        .query_row(&sql, rusqlite::params_from_iter(params), |r| {
            Ok(Summary {
                tests: r.get(0)?,
                minutes: r.get(1)?,
                wpm: r.get(2)?,
                accuracy: r.get(3)?,
                consistency: r.get(4)?,
                best_wpm: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BigramOptions {
    /// How many of the latest keystrokes to look at.
    #[serde(default = "default_recent")]
    recent: u32,
    /// Bigrams typed fewer times than this are left out.
    #[serde(default = "default_min_samples")]
    min_samples: u32,
    /// Word list to take bigram frequencies from; the typed keystrokes otherwise.
    words: Option<Vec<String>>,
}

fn default_recent() -> u32 {
    10_000
}

fn default_min_samples() -> u32 {
    10
}

/// How well one expected bigram is typed. `speed` and the scores are missing when it was never
/// typed cleanly.
#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct BigramStat {
    pub bigram: String,
    pub samples: u32,
    pub errors: u32,
    /// Share of samples without a mistake on the second letter, `0.0..=1.0`.
    pub accuracy: f64,
    /// Mean time from the first to the second letter in ms, over clean samples under 500 ms.
    pub speed: Option<f64>,
    /// Share of all bigrams in the word list (or the typed text).
    pub frequency: f64,
    /// `100000 / speed * (2 - accuracy)`: higher is harder.
    pub struggle: Option<f64>,
    /// `struggle * ln(1 + frequency)`: what practising it is worth.
    pub impact: Option<f64>,
}

struct Keystroke {
    session_id: i64,
    is_char: bool,
    character: Option<String>,
    elapsed_ms: i64,
    correction: Option<String>,
    expected: Option<String>,
}

fn is_word_bigram(bigram: &str) -> bool {
    bigram.chars().count() == 2 && bigram.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn frequencies(pairs: impl Iterator<Item = String>) -> HashMap<String, f64> {
    let mut counts = HashMap::<String, u32>::new();
    let mut total = 0;
    for bigram in pairs.filter(|bigram| is_word_bigram(bigram)) {
        *counts.entry(bigram).or_default() += 1;
        total += 1;
    }
    counts
        .into_iter()
        .map(|(bigram, count)| (bigram, count as f64 / total as f64))
        .collect()
}

fn word_pairs(words: &[String]) -> impl Iterator<Item = String> + '_ {
    words.iter().flat_map(|word| {
        let chars: Vec<char> = word.chars().collect();
        chars.windows(2).map(|pair| pair.iter().collect()).collect::<Vec<String>>()
    })
}

/// The statistics of `generate-weighted.js`' `getSessionStatistics`, from the current
/// `keystrokes` columns (`correction` and `expected` per keystroke).
fn bigrams(connection: &Connection, options: &BigramOptions) -> Result<Vec<BigramStat>, String> {
    let mut statement = connection
        .prepare(
            "SELECT session_id, kind, character, elapsed_ms, correction, expected
             FROM keystrokes ORDER BY rowid DESC LIMIT ?",
        )
        .map_err(|e| e.to_string())?;
    let mut keystrokes: Vec<Keystroke> = statement
        .query_map([options.recent], |r| {
            Ok(Keystroke {
                session_id: r.get(0)?,
                is_char: r.get::<_, String>(1)? == "char",
                character: r.get(2)?,
                elapsed_ms: r.get(3)?,
                correction: r.get(4)?,
                expected: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    keystrokes.reverse();

    // Consecutive typed characters of one session, in typing order.
    let pairs = || {
        keystrokes
            .windows(2)
            .filter(|pair| pair[0].is_char && pair[1].is_char && pair[0].session_id == pair[1].session_id)
    };

    let frequency = match &options.words {
        Some(words) => frequencies(word_pairs(words)),
        None => frequencies(pairs().filter_map(|pair| {
            Some(format!("{}{}", pair[0].character.as_deref()?, pair[1].character.as_deref()?))
        })),
    };
    let fallback = frequency.values().copied().fold(f64::INFINITY, f64::min);
    let fallback = if fallback.is_finite() { fallback } else { 0.0 };

    #[derive(Default)]
    struct Counts {
        samples: u32,
        errors: u32,
        clean: u32,
        time_ms: i64,
    }
    let mut counts = HashMap::<String, Counts>::new();
    for pair in pairs() {
        let (Some(first), Some(second)) = (&pair[0].expected, &pair[1].expected) else {
            continue;
        };
        let bigram = format!("{first}{second}");
        if !is_word_bigram(&bigram) {
            continue;
        }
        let entry = counts.entry(bigram).or_default();
        entry.samples += 1;
        match pair[1].correction.as_deref() {
            Some("incorrect" | "additional") => entry.errors += 1,
            Some("correct") => {
                let delta = pair[1].elapsed_ms - pair[0].elapsed_ms;
                if delta <= 500 {
                    entry.clean += 1;
                    entry.time_ms += delta;
                }
            }
            _ => {}
        }
    }

    let mut stats: Vec<BigramStat> = counts
        .into_iter()
        .filter(|(_, counts)| counts.samples >= options.min_samples)
        .map(|(bigram, counts)| {
            let accuracy = 1.0 - counts.errors as f64 / counts.samples as f64;
            let speed = (counts.clean > 0).then(|| counts.time_ms as f64 / counts.clean as f64);
            let frequency = frequency.get(&bigram).copied().unwrap_or(fallback);
            let struggle = speed.filter(|&speed| speed > 0.0).map(|speed| 100_000.0 / speed * (2.0 - accuracy));
            BigramStat {
                impact: struggle.map(|struggle| struggle * (1.0 + frequency).ln()),
                bigram,
                samples: counts.samples,
                errors: counts.errors,
                accuracy,
                speed,
                frequency,
                struggle,
            }
        })
        .collect();
    // Most worth practising first; never cleanly typed ones last.
    stats.sort_by(|a, b| {
        b.impact
            .unwrap_or(f64::NEG_INFINITY)
            .total_cmp(&a.impact.unwrap_or(f64::NEG_INFINITY))
            .then_with(|| a.bigram.cmp(&b.bigram))
    });
    Ok(stats)
}

const PRELUDE: &str = r#"
local history = ...
-- Start of today as os.time(); with `hour`, the day starts then, so before it is yesterday.
function history.day_start(hour)
  hour = hour or 0
  local now = os.date("*t")
  local day = now.hour < hour and now.day - 1 or now.day
  return os.time{ year = now.year, month = now.month, day = day, hour = hour }
end
"#;

/// The `typetest.history` table.
pub(crate) fn table(lua: &Lua, database: &Database) -> mlua::Result<Table> {
    let history = lua.create_table()?;
    history.set("path", database.path.display().to_string())?;
    let no_null = || SerializeOptions::new().serialize_none_to_null(false);

    let db = database.clone();
    history.set(
        "sessions",
        lua.create_function(move |lua, filter: Option<Value>| {
            let filter: Filter = filter.map(|f| lua.from_value(f)).transpose()?.unwrap_or_default();
            let rows = db.with(|connection| sessions(connection, &filter))?;
            lua.to_value_with(&rows, no_null())
        })?,
    )?;

    let db = database.clone();
    history.set(
        "summary",
        lua.create_function(move |lua, filter: Option<Value>| {
            let filter: Filter = filter.map(|f| lua.from_value(f)).transpose()?.unwrap_or_default();
            let summary = db.with(|connection| summary(connection, &filter))?;
            lua.to_value_with(&summary, no_null())
        })?,
    )?;

    let db = database.clone();
    history.set(
        "bigrams",
        lua.create_function(move |lua, options: Option<Value>| {
            let options: BigramOptions = match options {
                Some(options) => lua.from_value(options)?,
                None => lua.from_value(Value::Table(lua.create_table()?))?,
            };
            let stats = db.with(|connection| bigrams(connection, &options))?;
            lua.to_value_with(&stats, no_null())
        })?,
    )?;

    lua.load(PRELUDE)
        .set_name("typetest.history prelude")
        .call::<()>(history.clone())?;
    Ok(history)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE sessions (
                    id INTEGER PRIMARY KEY, started_at_ms INTEGER, duration_ms INTEGER, wpm REAL,
                    accuracy REAL, consistency REAL, outcome TEXT, completed INTEGER,
                    met_requirements INTEGER, client TEXT, profile TEXT, title TEXT, language TEXT,
                    source TEXT, difficulty TEXT, expected_text TEXT
                );
                CREATE TABLE keystrokes (
                    session_id INTEGER, elapsed_ms INTEGER, kind TEXT, character TEXT,
                    expected_position INTEGER, typed_position INTEGER, correction TEXT, expected TEXT
                );",
            )
            .unwrap();
        connection
    }

    fn add_session(connection: &Connection, id: i64, started_s: i64, minutes: f64, wpm: f64, outcome: &str, profile: Option<&str>) {
        connection
            .execute(
                "INSERT INTO sessions VALUES (?1, ?2, ?3, ?4, 0.95, 80, ?5, ?6, 1, 'tui', ?7, NULL, NULL, NULL, 'normal', 'text')",
                rusqlite::params![id, started_s * 1000, (minutes * 60000.0) as i64, wpm, outcome, outcome == "done", profile],
            )
            .unwrap();
    }

    #[test]
    fn sessions_and_summary_filter() {
        let connection = database();
        add_session(&connection, 1, 100, 1.0, 50.0, "done", None);
        add_session(&connection, 2, 200, 2.0, 70.0, "done", Some("p"));
        add_session(&connection, 3, 300, 0.5, 30.0, "canceled", Some("p"));

        let all = sessions(&connection, &Filter::default()).unwrap();
        assert_eq!(all.iter().map(|s| s.id).collect::<Vec<_>>(), vec![3, 2, 1]);
        assert_eq!(all[0].started_at, 300.0);
        assert_eq!(all[0].accuracy, 95.0);

        let filter = Filter {
            since: Some(150.0),
            profile: Some("p".into()),
            completed: Some(true),
            ..Default::default()
        };
        let summary = summary(&connection, &filter).unwrap();
        assert_eq!((summary.tests, summary.minutes, summary.best_wpm), (1, 2.0, Some(70.0)));

        let empty = summary_of(&connection, Filter { since: Some(1000.0), ..Default::default() });
        assert_eq!((empty.tests, empty.minutes, empty.wpm), (0, 0.0, None));

        let limited = sessions(&connection, &Filter { limit: Some(1), ..Default::default() }).unwrap();
        assert_eq!(limited.len(), 1);
    }

    fn summary_of(connection: &Connection, filter: Filter) -> Summary {
        summary(connection, &filter).unwrap()
    }

    fn add_keystroke(connection: &Connection, session: i64, ms: i64, character: &str, correction: &str, expected: &str) {
        connection
            .execute(
                "INSERT INTO keystrokes VALUES (?1, ?2, 'char', ?3, NULL, NULL, ?4, ?5)",
                rusqlite::params![session, ms, character, correction, expected],
            )
            .unwrap();
    }

    #[test]
    fn older_databases_without_profile_column_still_work() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE sessions (
                    id INTEGER PRIMARY KEY, started_at_ms INTEGER, duration_ms INTEGER, wpm REAL,
                    accuracy REAL, consistency REAL, outcome TEXT, completed INTEGER,
                    met_requirements INTEGER, client TEXT, language TEXT, source TEXT,
                    difficulty TEXT, expected_text TEXT
                );
                INSERT INTO sessions VALUES (1, 0, 1000, 50, 1, 90, 'done', 1, 1, 'tui', 'de', NULL, 'normal', 'x');",
            )
            .unwrap();
        let rows = sessions(&connection, &Filter::default()).unwrap();
        assert_eq!((rows[0].profile.as_deref(), rows[0].language.as_deref()), (None, Some("de")));
        let by_profile = Filter {
            profile: Some("p".into()),
            ..Default::default()
        };
        assert_eq!(summary(&connection, &by_profile).unwrap().tests, 0);
    }

    #[test]
    fn bigram_statistics() {
        let connection = database();
        // "the" twice cleanly, then "tha" with a mistake on the last letter.
        for (session, start) in [(1, 0), (2, 0)] {
            add_keystroke(&connection, session, start, "t", "correct", "t");
            add_keystroke(&connection, session, start + 100, "h", "correct", "h");
            add_keystroke(&connection, session, start + 300, "e", "correct", "e");
        }
        add_keystroke(&connection, 3, 0, "t", "correct", "t");
        add_keystroke(&connection, 3, 120, "h", "correct", "h");
        add_keystroke(&connection, 3, 200, "a", "incorrect", "e");

        let options = BigramOptions {
            recent: 100,
            min_samples: 1,
            words: None,
        };
        let stats = bigrams(&connection, &options).unwrap();
        let th = stats.iter().find(|s| s.bigram == "th").unwrap();
        assert_eq!((th.samples, th.errors, th.speed), (3, 0, Some((100.0 + 100.0 + 120.0) / 3.0)));
        let he = stats.iter().find(|s| s.bigram == "he").unwrap();
        assert_eq!((he.samples, he.errors), (3, 1));
        assert!((he.accuracy - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(he.speed, Some(200.0));
        // Typed bigrams are counted in typing order: th, he, th, he, th, ha.
        assert_eq!(th.frequency, 0.5);
        // No cross-session pairs: "et" or "at" never appear.
        assert!(stats.iter().all(|s| s.bigram != "et"));
        // Sorted by impact, highest first.
        assert!(stats.windows(2).all(|w| w[0].impact >= w[1].impact));

        let with_words = BigramOptions {
            recent: 100,
            min_samples: 3,
            words: Some(vec!["he".into(), "the".into()]),
        };
        let stats = bigrams(&connection, &with_words).unwrap();
        let he = stats.iter().find(|s| s.bigram == "he").unwrap();
        assert!((he.frequency - 2.0 / 3.0).abs() < 1e-9);
    }
}
