//! Practice profiles: `[[profiles]]` entries in `config.toml` that run a series of tests.
//!
//! A profile is either a Lua `script` or a shell `command` whose output is the test text,
//! repeated until canceled. A script runs as a coroutine: `typetest.run{...}` pauses it, the
//! frontend runs the test and resumes it with the result, so the same profile works in every
//! frontend. Canceling a test ends the profile; the script is not resumed.
//!
//! The `typetest` table scripts get:
//!
//! - `run{text = ..., title, language, source, rules = {...}, requirements = {...},
//!   pace_caret, hit_error_bar, standardize_typography}` runs one test and returns
//!   `{outcome = "done" | "failed", wpm, accuracy, consistency, duration, met_requirements}`
//!   (accuracy and consistency in percent, duration in seconds). Fields left out come from
//!   `config.toml`; `rules` and `requirements` take the keys of `[input]` and `[requirements]`.
//!   With `retry = true` the same test repeats until it meets its requirements (`retry = 3`:
//!   at most three attempts); the result then also has `attempts`.
//! - `typed_minutes()` is the typing time of this session so far, and `timer` the session's
//!   time limit in minutes (nil without one, see [`Profile::set_timer`]): the profile ends after
//!   the test that reaches it, whatever the script would do next.
//! - `status(text)` sets the title of the following tests that don't set their own.
//! - `exec(command)` runs a shell command in the profile's directory and returns its output;
//!   a failing command is an error.
//! - `read_lines(path)` returns a file's non-empty lines.
//! - `random(words, n)` and `permutate(words, combination, repetition)` build test texts like
//!   the `random` generator.
//! - `state()` returns a table that is saved for the profile and comes back next time.
//! - `weighted_random(items, weights, n)` picks `n` items (with repeats) by weight, and
//!   `shuffle(list)` returns the list in random order.
//! - `history` answers questions about past tests without SQL, see [`history`]: `path`,
//!   `day_start(hour)`, `sessions{...}`, `summary{...}` and `bigrams{...}`.
//! - `query(sql, ...)` runs a read-only query on the history database and returns its rows.
//! - `history_path()` is the history database's path, the same as `history.path`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use logic::{
    CorrectionMode, DeleteWordMode, Difficulty, HeaderMode, HitErrorBar, PaceCaret, ProfileSection, SettingsToml, StopOnError,
    TestMetadata, TestRequirements, TestRunner,
};
use mlua::serde::SerializeOptions;
use mlua::thread::ThreadStatus;
use mlua::{Lua, LuaSerdeExt, Table, Thread, Value, Variadic};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod history;

use std::sync::{Arc, Mutex};

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("no profile {key:?} in the config\n\n{}", available_list(available))]
    NotFound { key: String, available: Vec<ProfileSection> },

    #[error("profile {name:?} needs either `script` or `command`, not {what}")]
    InvalidEntry { name: String, what: &'static str },

    #[error("failed to read profile script {}", path.display())]
    ReadScript { path: PathBuf, source: io::Error },

    #[error("profile {name:?}: {source}")]
    Lua { name: String, source: mlua::Error },

    #[error("profile {name:?}: typetest.run got an invalid test: {source}")]
    InvalidTest { name: String, source: mlua::Error },

    #[error("failed to save the state of profile {name:?} to {}", path.display())]
    SaveState { name: String, path: PathBuf, source: io::Error },
}

fn available_list(profiles: &[ProfileSection]) -> String {
    if profiles.is_empty() {
        "There are no [[profiles]] in the config.".to_owned()
    } else {
        format!("Profiles (--profile ID):\n{}", list(profiles))
    }
}

/// The profiles as aligned `id  name` lines, for help texts and errors. The name is left out
/// where it is the same as the id.
pub fn list(profiles: &[ProfileSection]) -> String {
    let ids: Vec<String> = profiles.iter().map(ProfileSection::id).collect();
    let width = ids.iter().map(|id| id.chars().count()).max().unwrap_or(0);
    ids.iter()
        .zip(profiles)
        .map(|(id, profile)| {
            if *id == profile.name {
                format!("  {id}")
            } else {
                format!("  {id:<width$}  {}", profile.name)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How a test ended, as reported back to the script. Canceled tests end the profile instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Failed,
}

/// What `typetest.run` returns to the script.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestResult {
    pub outcome: Outcome,
    pub wpm: f64,
    /// Percent, like `min_accuracy`.
    pub accuracy: f64,
    /// Percent, like `min_consistency`.
    pub consistency: f64,
    /// Seconds from the first to the last keystroke.
    pub duration: f64,
    pub met_requirements: bool,
}

impl TestResult {
    pub fn new(runner: &TestRunner, outcome: Outcome, requirements: &TestRequirements) -> Self {
        if runner.inputs().is_empty() {
            return Self {
                outcome,
                wpm: 0.0,
                accuracy: 0.0,
                consistency: 0.0,
                duration: 0.0,
                met_requirements: false,
            };
        }
        let metrics = runner.metrics();
        Self {
            outcome,
            wpm: metrics.wpm,
            accuracy: metrics.accuracy * 100.0,
            consistency: metrics.consistency,
            duration: logic::test_duration(runner.timestamps()).as_secs_f64(),
            met_requirements: outcome == Outcome::Done && metrics.check(requirements).is_ok(),
        }
    }
}

/// The keys of `[input]`, each optional.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesSpec {
    pub difficulty: Option<Difficulty>,
    pub delete_word_on_mistake: Option<bool>,
    pub delete_word_on_backspace: Option<bool>,
    pub delete_word_mode: Option<DeleteWordMode>,
    pub delete_word_stop_at_punctuation: Option<bool>,
    pub stop_on_error: Option<StopOnError>,
    pub correction: Option<CorrectionMode>,
}

/// The keys of `[requirements]`, each optional.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequirementsSpec {
    pub min_wpm: Option<f64>,
    pub min_accuracy: Option<f64>,
    pub min_consistency: Option<f64>,
}

/// The table a script passes to `typetest.run`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSpec {
    pub text: String,
    pub title: Option<String>,
    pub language: Option<String>,
    pub source: Option<String>,
    pub rules: Option<RulesSpec>,
    pub requirements: Option<RequirementsSpec>,
    pub pace_caret: Option<PaceCaret>,
    pub hit_error_bar: Option<HitErrorBar>,
    pub standardize_typography: Option<bool>,
}

/// A test ready for a frontend to run.
#[derive(Debug, Clone)]
pub struct PreparedTest {
    pub text: String,
    pub metadata: TestMetadata,
    /// The config with the test's overrides applied; use its `input_rules()`,
    /// `requirements()`, `pace_wpm()` and `hit_reference()`.
    pub settings: SettingsToml,
}

impl TestSpec {
    /// Applies the overrides to `base`. The text may start with a metadata header, as a
    /// generator's output may; the spec's own fields win over it.
    pub fn prepare(self, base: &SettingsToml) -> PreparedTest {
        let mut settings = base.clone();
        if let Some(rules) = self.rules {
            let input = &mut settings.input;
            input.difficulty = rules.difficulty.unwrap_or(input.difficulty);
            input.delete_word_on_mistake = rules.delete_word_on_mistake.unwrap_or(input.delete_word_on_mistake);
            input.delete_word_on_backspace =
                rules.delete_word_on_backspace.unwrap_or(input.delete_word_on_backspace);
            input.delete_word_mode = rules.delete_word_mode.unwrap_or(input.delete_word_mode);
            input.delete_word_stop_at_punctuation = rules
                .delete_word_stop_at_punctuation
                .unwrap_or(input.delete_word_stop_at_punctuation);
            input.stop_on_error = rules.stop_on_error.unwrap_or(input.stop_on_error);
            input.correction = rules.correction.unwrap_or(input.correction);
        }
        if let Some(requirements) = self.requirements {
            let section = &mut settings.requirements;
            section.min_wpm = requirements.min_wpm.unwrap_or(section.min_wpm);
            section.min_accuracy = requirements.min_accuracy.unwrap_or(section.min_accuracy);
            section.min_consistency = requirements.min_consistency.unwrap_or(section.min_consistency);
        }
        settings.merge_display(self.pace_caret, self.hit_error_bar);
        if let Some(standardize) = self.standardize_typography {
            settings.text.standardize_typography = standardize;
        }

        let trimmed = self.text.trim_end();
        let (header, body) = logic::split_header(trimmed, HeaderMode::Auto)
            .unwrap_or((TestMetadata::default(), trimmed));
        let metadata = TestMetadata {
            title: self.title,
            language: self.language,
            source: self.source,
        }
        .or(header);
        let text = if settings.text.standardize_typography {
            logic::standardize_typography(body)
        } else {
            body.to_owned()
        };
        PreparedTest {
            text,
            metadata,
            settings,
        }
    }
}

pub enum Step {
    /// Run this test, then pass its result to [`Profile::next`].
    Test(Box<PreparedTest>),
    /// The profile is done.
    Finished,
}

/// Wraps `run` (yields the spec to the frontend) and `status` around the Rust functions.
const PRELUDE: &str = r#"
local typetest = ...
local status = nil
function typetest.status(text)
  status = text
end
-- Yields the test to the frontend. With `retry`, the same test is run again until it meets
-- its requirements (`retry = true`), or at most that many times (`retry = 3`); the result is
-- the last attempt's, with `attempts` added.
function typetest.run(spec)
  if type(spec) ~= "table" then
    error("typetest.run expects a table like {text = ...}", 2)
  end
  local retry = spec.retry
  if retry ~= nil and type(retry) ~= "boolean"
      and not (math.type(retry) == "integer" and retry > 0) then
    error("typetest.run: retry must be true, false or a positive number of attempts", 2)
  end
  local test = {}
  for key, value in pairs(spec) do
    if key ~= "retry" then test[key] = value end
  end
  if test.title == nil then
    test.title = status
  end
  local title = test.title
  local attempts = 0
  while true do
    attempts = attempts + 1
    if attempts > 1 then
      test.title = (title and title .. " · " or "") .. "attempt " .. attempts
    end
    local result = coroutine.yield(test)
    result.attempts = attempts
    if not retry or result.met_requirements
        or (math.type(retry) == "integer" and attempts >= retry) then
      return result
    end
  end
end
"#;

/// A command profile: a new test from the command's output each time, until canceled.
const COMMAND_SCRIPT: &str = r#"
while true do
  typetest.run{ text = typetest.exec(typetest.command) }
end
"#;

const STATE_KEY: &str = "typetest_state";

pub struct Profile {
    name: String,
    id: String,
    /// The session's timer in minutes: the profile ends once this much is typed.
    timer: Option<f64>,
    /// Typing time of this run so far, in seconds (first to last keystroke of each test).
    typed_seconds: Arc<Mutex<f64>>,
    cwd: PathBuf,
    lua: Lua,
    thread: Thread,
    state_path: PathBuf,
}

impl Profile {
    /// Loads the `[[profiles]]` entry with the id (or full name) `key`. Relative paths in it
    /// are relative to `config_dir`, the directory of `config.toml`.
    pub fn load(
        settings: &SettingsToml,
        key: &str,
        config_dir: &Path,
        history_path: &Path,
    ) -> Result<Self, ProfileError> {
        let entry = settings
            .profiles
            .iter()
            .find(|entry| entry.id() == key)
            .or_else(|| settings.profiles.iter().find(|entry| entry.name == key))
            .ok_or_else(|| ProfileError::NotFound {
                key: key.to_owned(),
                available: settings.profiles.clone(),
            })?;
        Self::from_entry(entry, config_dir, history_path, &state_dir())
    }

    fn from_entry(
        entry: &ProfileSection,
        config_dir: &Path,
        history_path: &Path,
        state_dir: &Path,
    ) -> Result<Self, ProfileError> {
        let name = entry.name.clone();
        let lua_error = |source| ProfileError::Lua {
            name: name.clone(),
            source,
        };

        let (source, chunk_name, default_cwd) = match (&entry.script, &entry.command) {
            (Some(script), None) => {
                let path = resolve(config_dir, script);
                let source = fs::read_to_string(&path).map_err(|source| ProfileError::ReadScript {
                    path: path.clone(),
                    source,
                })?;
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| config_dir.to_owned());
                (source, path.display().to_string(), dir)
            }
            (None, Some(_)) => (COMMAND_SCRIPT.to_owned(), entry.name.clone(), config_dir.to_owned()),
            (Some(_), Some(_)) => return Err(ProfileError::InvalidEntry { name, what: "both" }),
            (None, None) => return Err(ProfileError::InvalidEntry { name, what: "neither" }),
        };
        let cwd = entry.cwd.as_deref().map_or(default_cwd, |cwd| resolve(config_dir, cwd));

        let lua = Lua::new();
        let typetest = api(&lua, &cwd, history_path).map_err(lua_error)?;
        let typed_seconds = Arc::new(Mutex::new(0.0));
        let typed = typed_seconds.clone();
        typetest
            .set(
                "typed_minutes",
                lua.create_function(move |_, ()| Ok(*typed.lock().unwrap_or_else(|e| e.into_inner()) / 60.0))
                    .map_err(lua_error)?,
            )
            .map_err(lua_error)?;
        if let Some(command) = &entry.command {
            typetest.set("command", command.as_str()).map_err(lua_error)?;
        }
        lua.load(PRELUDE)
            .set_name("typetest prelude")
            .call::<()>(typetest.clone())
            .map_err(lua_error)?;
        lua.globals().set("typetest", typetest).map_err(lua_error)?;

        let id = entry.id();
        let state_path = state_dir.join(format!("{}.json", file_name(&id)));
        // State saved before ids existed is under the name; it moves to the id on next save.
        let saved = fs::read_to_string(&state_path)
            .or_else(|_| fs::read_to_string(state_dir.join(format!("{}.json", file_name(&entry.name)))))
            .ok()
            .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok());
        if let Some(saved) = saved {
            let state = lua.to_value(&saved).map_err(lua_error)?;
            lua.set_named_registry_value(STATE_KEY, state).map_err(lua_error)?;
        }

        let function = lua
            .load(source)
            .set_name(format!("@{chunk_name}"))
            .into_function()
            .map_err(lua_error)?;
        let thread = lua.create_thread(function).map_err(lua_error)?;
        Ok(Self {
            name,
            id,
            timer: None,
            typed_seconds,
            cwd,
            lua,
            thread,
            state_path,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the timer ended the session (so frontends can say why it stopped).
    pub fn timer_reached(&self) -> bool {
        let typed = *self.typed_seconds.lock().unwrap_or_else(|e| e.into_inner());
        self.timer.is_some_and(|minutes| typed >= minutes * 60.0)
    }

    /// A time limit for this session: after the test in which this many minutes of typing
    /// (first to last keystroke of each test) are reached, the profile ends, whatever the
    /// script would do next. Scripts see it as `typetest.timer`.
    pub fn set_timer(&mut self, minutes: Option<f64>) -> Result<(), ProfileError> {
        self.timer = minutes;
        let typetest: Table = self.lua.globals().get("typetest").map_err(|source| ProfileError::Lua {
            name: self.name.clone(),
            source,
        })?;
        typetest.set("timer", minutes).map_err(|source| ProfileError::Lua {
            name: self.name.clone(),
            source,
        })
    }

    /// The short name, as recorded in history.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The directory commands and relative paths in the profile are relative to. Frontends
    /// should make it the working directory, so Lua's own `io.open` and `require` agree.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Runs the script until it asks for the next test or finishes. Pass `None` to start and
    /// the previous test's result afterwards. Once the timer's minutes are typed, it finishes
    /// without resuming the script.
    pub fn next(&mut self, base: &SettingsToml, result: Option<TestResult>) -> Result<Step, ProfileError> {
        let lua_error = |source| ProfileError::Lua {
            name: self.name.clone(),
            source,
        };
        if let Some(result) = &result {
            let mut typed = self.typed_seconds.lock().unwrap_or_else(|e| e.into_inner());
            *typed += result.duration;
            if self.timer.is_some_and(|minutes| *typed >= minutes * 60.0) {
                return Ok(Step::Finished);
            }
        }
        let value: Value = match result {
            None => self.thread.resume(()),
            Some(result) => {
                let result = self
                    .lua
                    .to_value_with(&result, SerializeOptions::new().serialize_none_to_null(false))
                    .map_err(lua_error)?;
                self.thread.resume(result)
            }
        }
        .map_err(lua_error)?;
        self.save_state()?;

        match self.thread.status() {
            ThreadStatus::Finished => Ok(Step::Finished),
            _ => {
                let spec: TestSpec = self.lua.from_value(value).map_err(|source| ProfileError::InvalidTest {
                    name: self.name.clone(),
                    source,
                })?;
                Ok(Step::Test(Box::new(spec.prepare(base))))
            }
        }
    }

    fn save_state(&self) -> Result<(), ProfileError> {
        let Ok(Value::Table(state)) = self.lua.named_registry_value::<Value>(STATE_KEY) else {
            return Ok(());
        };
        let json: serde_json::Value = self.lua.from_value(Value::Table(state)).map_err(|source| ProfileError::Lua {
            name: self.name.clone(),
            source,
        })?;
        let save_error = |source| ProfileError::SaveState {
            name: self.name.clone(),
            path: self.state_path.clone(),
            source,
        };
        if let Some(dir) = self.state_path.parent() {
            fs::create_dir_all(dir).map_err(save_error)?;
        }
        let json = serde_json::to_string_pretty(&json).map_err(|e| save_error(io::Error::other(e)))?;
        fs::write(&self.state_path, json).map_err(save_error)
    }
}

/// Where profile states are kept: `<data dir>/typetest/profiles/<name>.json`.
pub fn state_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typetest")
        .join("profiles")
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// `~/x` from the home directory, a relative path from `base`.
fn resolve(base: &Path, path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    base.join(path)
}

/// The `typetest` table's Rust functions; `run` and `status` come from [`PRELUDE`].
fn api(lua: &Lua, cwd: &Path, history_path: &Path) -> mlua::Result<Table> {
    let typetest = lua.create_table()?;

    let dir = cwd.to_owned();
    typetest.set(
        "exec",
        lua.create_function(move |_, command: String| {
            let output = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&command)
                .current_dir(&dir)
                .output()
                .map_err(|e| mlua::Error::runtime(format!("failed to run `{command}`: {e}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(mlua::Error::runtime(format!(
                    "`{command}` failed ({}): {}",
                    output.status,
                    stderr.trim()
                )));
            }
            Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
        })?,
    )?;

    let dir = cwd.to_owned();
    typetest.set(
        "read_lines",
        lua.create_function(move |_, path: String| {
            let path = resolve(&dir, Path::new(&path));
            let text = fs::read_to_string(&path)
                .map_err(|e| mlua::Error::runtime(format!("failed to read {}: {e}", path.display())))?;
            Ok(logic::word_lines(&text).into_iter().map(str::to_owned).collect::<Vec<_>>())
        })?,
    )?;

    typetest.set(
        "random",
        lua.create_function(|_, (words, count): (Vec<String>, usize)| {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            Ok(logic::generator::random(&mut rand::rng(), &words, count))
        })?,
    )?;

    typetest.set(
        "permutate",
        lua.create_function(|_, (words, combination, repetition): (Vec<String>, usize, usize)| {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            Ok(logic::generator::permutate(&mut rand::rng(), words, combination, repetition))
        })?,
    )?;

    typetest.set(
        "state",
        lua.create_function(|lua, ()| match lua.named_registry_value::<Value>(STATE_KEY)? {
            Value::Table(state) => Ok(state),
            _ => {
                let state = lua.create_table()?;
                lua.set_named_registry_value(STATE_KEY, &state)?;
                Ok(state)
            }
        })?,
    )?;

    let history = history_path.to_owned();
    typetest.set(
        "history_path",
        lua.create_function(move |_, ()| Ok(history.display().to_string()))?,
    )?;

    let database = history::Database::new(history_path);
    let db = database.clone();
    typetest.set(
        "query",
        lua.create_function(move |lua, (sql, params): (String, Variadic<Value>)| {
            db.with(|connection| query(lua, connection, &sql, &params).map_err(|e| format!("query failed: {e}")))
        })?,
    )?;
    typetest.set("history", history::table(lua, &database)?)?;

    typetest.set(
        "weighted_random",
        lua.create_function(|_, (items, weights, count): (Vec<Value>, Vec<f64>, usize)| {
            use rand::distr::{weighted::WeightedIndex, Distribution};
            if items.len() != weights.len() {
                return Err(mlua::Error::runtime("weighted_random needs as many weights as items"));
            }
            let index = WeightedIndex::new(&weights)
                .map_err(|e| mlua::Error::runtime(format!("weighted_random: {e}")))?;
            let mut rng = rand::rng();
            Ok((0..count).map(|_| items[index.sample(&mut rng)].clone()).collect::<Vec<_>>())
        })?,
    )?;

    typetest.set(
        "shuffle",
        lua.create_function(|_, mut items: Vec<Value>| {
            use rand::seq::SliceRandom;
            items.shuffle(&mut rand::rng());
            Ok(items)
        })?,
    )?;

    Ok(typetest)
}

fn query(lua: &Lua, connection: &rusqlite::Connection, sql: &str, params: &[Value]) -> Result<Table, String> {
    use rusqlite::types::Value as Sql;

    let params = params
        .iter()
        .map(|value| match value {
            Value::Nil => Ok(Sql::Null),
            Value::Boolean(b) => Ok(Sql::Integer(*b as i64)),
            Value::Integer(i) => Ok(Sql::Integer(*i)),
            Value::Number(n) => Ok(Sql::Real(*n)),
            Value::String(s) => Ok(Sql::Text(s.to_str().map_err(|e| e.to_string())?.to_owned())),
            other => Err(format!("unsupported query parameter of type {}", other.type_name())),
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut statement = connection.prepare(sql).map_err(|e| e.to_string())?;
    let columns = statement.column_count();
    let mut rows = statement
        .query(rusqlite::params_from_iter(params))
        .map_err(|e| e.to_string())?;
    let result = lua.create_table().map_err(|e| e.to_string())?;
    let mut index = 1;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let lua_row = lua.create_table().map_err(|e| e.to_string())?;
        for column in 0..columns {
            let value = match row.get::<_, Sql>(column).map_err(|e| e.to_string())? {
                Sql::Null => Value::Nil,
                Sql::Integer(i) => Value::Integer(i),
                Sql::Real(r) => Value::Number(r),
                Sql::Text(t) => Value::String(lua.create_string(&t).map_err(|e| e.to_string())?),
                Sql::Blob(b) => Value::String(lua.create_string(&b).map_err(|e| e.to_string())?),
            };
            lua_row.raw_set(column + 1, value).map_err(|e| e.to_string())?;
        }
        result.raw_set(index, lua_row).map_err(|e| e.to_string())?;
        index += 1;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("typetest-profiles-{}-{label}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, contents).unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn script_entry(script: &str) -> ProfileSection {
        ProfileSection {
            name: "test profile".into(),
            script: Some(script.into()),
            ..Default::default()
        }
    }

    fn load(dir: &Dir, entry: &ProfileSection) -> Profile {
        Profile::from_entry(entry, &dir.0, &dir.0.join("history.sqlite3"), &dir.0.join("state")).unwrap()
    }

    fn expect_test(step: Result<Step, ProfileError>) -> PreparedTest {
        match step.unwrap() {
            Step::Test(test) => *test,
            Step::Finished => panic!("expected a test"),
        }
    }

    fn done(wpm: f64) -> TestResult {
        TestResult {
            outcome: Outcome::Done,
            wpm,
            accuracy: 100.0,
            consistency: 80.0,
            duration: 5.0,
            met_requirements: true,
        }
    }

    #[test]
    fn script_runs_tests_and_sees_results() {
        let dir = Dir::new("run");
        dir.write(
            "p.lua",
            r#"
            local r = typetest.run{ text = "first", title = "one" }
            typetest.status("wpm was " .. math.floor(r.wpm))
            typetest.run{ text = "second", rules = { difficulty = "expert", stop_on_error = "word", correction = "word" }, pace_caret = 50 }
            "#,
        );
        let base = SettingsToml::default();
        let mut profile = load(&dir, &script_entry("p.lua"));

        let first = expect_test(profile.next(&base, None));
        assert_eq!(first.text, "first");
        assert_eq!(first.metadata.title.as_deref(), Some("one"));

        let second = expect_test(profile.next(&base, Some(done(63.7))));
        assert_eq!(second.text, "second");
        assert_eq!(second.metadata.title.as_deref(), Some("wpm was 63"));
        assert_eq!(second.settings.input_rules().difficulty, Difficulty::Expert);
        assert_eq!(second.settings.input_rules().stop_on_error, StopOnError::Word);
        assert_eq!(second.settings.input_rules().correction, CorrectionMode::Word);
        assert_eq!(second.settings.pace_wpm(), Some(50.0));

        assert!(matches!(profile.next(&base, Some(done(70.0))), Ok(Step::Finished)));
    }

    fn result_with(met: bool, duration: f64) -> TestResult {
        TestResult {
            met_requirements: met,
            duration,
            ..done(50.0)
        }
    }

    #[test]
    fn retry_repeats_a_test_until_it_meets_its_requirements() {
        let dir = Dir::new("retry");
        dir.write(
            "p.lua",
            r#"
            local r = typetest.run{ text = "same", title = "t", requirements = { min_wpm = 80 }, retry = true }
            typetest.run{ text = "attempts " .. r.attempts }
            local capped = typetest.run{ text = "capped", retry = 2 }
            typetest.run{ text = "capped after " .. capped.attempts }
            "#,
        );
        let base = SettingsToml::default();
        let mut profile = load(&dir, &script_entry("p.lua"));
        let first = expect_test(profile.next(&base, None));
        assert_eq!((first.text.as_str(), first.metadata.title.as_deref()), ("same", Some("t")));
        assert_eq!(first.settings.requirements().min_wpm, 80.0);
        let again = expect_test(profile.next(&base, Some(result_with(false, 1.0))));
        assert_eq!((again.text.as_str(), again.metadata.title.as_deref()), ("same", Some("t · attempt 2")));
        let third = expect_test(profile.next(&base, Some(result_with(false, 1.0))));
        assert_eq!(third.metadata.title.as_deref(), Some("t · attempt 3"));
        assert_eq!(expect_test(profile.next(&base, Some(result_with(true, 1.0)))).text, "attempts 3");

        assert_eq!(expect_test(profile.next(&base, Some(done(1.0)))).text, "capped");
        expect_test(profile.next(&base, Some(result_with(false, 1.0))));
        assert_eq!(expect_test(profile.next(&base, Some(result_with(false, 1.0)))).text, "capped after 2");
    }

    #[test]
    fn timer_ends_the_session_after_the_test_that_reaches_it() {
        let dir = Dir::new("timer");
        dir.write(
            "p.lua",
            r#"
            while true do
              typetest.run{ text = ("%.1f of %s"):format(typetest.typed_minutes(), tostring(typetest.timer)) }
            end
            "#,
        );
        let base = SettingsToml::default();
        let mut profile = load(&dir, &script_entry("p.lua"));
        profile.set_timer(Some(2.0)).unwrap();
        assert_eq!(expect_test(profile.next(&base, None)).text, "0.0 of 2.0");
        assert_eq!(expect_test(profile.next(&base, Some(result_with(true, 90.0)))).text, "1.5 of 2.0");
        assert!(!profile.timer_reached());
        assert!(matches!(profile.next(&base, Some(result_with(true, 40.0))), Ok(Step::Finished)));
        assert!(profile.timer_reached());

        // Without a timer the same script runs on.
        let mut endless = load(&dir, &script_entry("p.lua"));
        assert_eq!(expect_test(endless.next(&base, None)).text, "0.0 of nil");
        assert!(matches!(endless.next(&base, Some(result_with(true, 600.0))), Ok(Step::Test(_))));
    }

    #[test]
    fn command_profile_repeats_its_output() {
        let dir = Dir::new("command");
        let entry = ProfileSection {
            name: "cmd".into(),
            command: Some("printf 'title: from header\\n\\nhello world\\n'".into()),
            ..Default::default()
        };
        let base = SettingsToml::default();
        let mut profile = load(&dir, &entry);
        for result in [None, Some(done(50.0))] {
            let test = expect_test(profile.next(&base, result));
            assert_eq!(test.text, "hello world");
            assert_eq!(test.metadata.title.as_deref(), Some("from header"));
        }
    }

    #[test]
    fn helpers_read_files_and_run_commands_in_the_profile_dir() {
        let dir = Dir::new("helpers");
        dir.write("words.txt", "alpha\nbeta\n\ngamma\n");
        dir.write(
            "p.lua",
            r#"
            local words = typetest.read_lines("words.txt")
            local here = typetest.exec("cat words.txt | wc -l | tr -d ' '")
            typetest.run{ text = #words .. " " .. here .. " " .. typetest.random(words, 2) }
            "#,
        );
        let mut profile = load(&dir, &script_entry("p.lua"));
        let test = expect_test(profile.next(&SettingsToml::default(), None));
        let parts: Vec<&str> = test.text.split(' ').collect();
        assert_eq!(&parts[..2], ["3", "4"]);
        assert_eq!(parts.len(), 4);
    }

    #[test]
    fn state_survives_between_sessions() {
        let dir = Dir::new("state");
        dir.write(
            "p.lua",
            r#"
            local state = typetest.state()
            state.batch = (state.batch or 0) + 1
            typetest.run{ text = "batch " .. state.batch }
            "#,
        );
        let base = SettingsToml::default();
        for expected in ["batch 1", "batch 2"] {
            let mut profile = load(&dir, &script_entry("p.lua"));
            assert_eq!(expect_test(profile.next(&base, None)).text, expected);
        }
    }

    #[test]
    fn query_reads_the_history_database() {
        let dir = Dir::new("query");
        let db = rusqlite::Connection::open(dir.0.join("history.sqlite3")).unwrap();
        db.execute_batch("CREATE TABLE sessions (wpm REAL, title TEXT); INSERT INTO sessions VALUES (60.5, 'a'), (70.0, NULL);")
            .unwrap();
        drop(db);
        dir.write(
            "p.lua",
            r#"
            local rows = typetest.query("SELECT COUNT(*), MAX(wpm) FROM sessions WHERE wpm > ?", 50)
            typetest.run{ text = rows[1][1] .. " " .. rows[1][2] }
            "#,
        );
        let mut profile = load(&dir, &script_entry("p.lua"));
        assert_eq!(expect_test(profile.next(&SettingsToml::default(), None)).text, "2 70.0");
    }

    #[test]
    fn history_helpers_and_weighted_random() {
        let dir = Dir::new("history");
        let db = rusqlite::Connection::open(dir.0.join("history.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY, started_at_ms INTEGER, duration_ms INTEGER, wpm REAL,
                accuracy REAL, consistency REAL, outcome TEXT, completed INTEGER,
                met_requirements INTEGER, client TEXT, profile TEXT, title TEXT, language TEXT,
                source TEXT, difficulty TEXT, expected_text TEXT
            );
            INSERT INTO sessions VALUES
                (1, 4102444800000, 120000, 61, 0.97, 80, 'done', 1, 1, 'tui', 'p', NULL, NULL, NULL, 'normal', 'x');",
        )
        .unwrap();
        drop(db);
        dir.write(
            "p.lua",
            r#"
            local h = typetest.history
            local today = h.summary{ since = h.day_start(4), completed = true }
            local last = h.sessions{ limit = 1 }[1]
            local picks = typetest.weighted_random({ "a", "b" }, { 0, 1 }, 3)
            assert(h.path == typetest.history_path())
            assert(#typetest.shuffle({ 1, 2, 3 }) == 3)
            typetest.run{ text = today.tests .. " " .. today.minutes .. " " .. last.wpm .. " "
                .. last.profile .. " " .. table.concat(picks) }
            "#,
        );
        let mut profile = load(&dir, &script_entry("p.lua"));
        // The session is in 2100, so it counts as today.
        assert_eq!(expect_test(profile.next(&SettingsToml::default(), None)).text, "1 2.0 61.0 p bbb");
    }

    #[test]
    fn load_by_id_or_name_and_keep_old_state() {
        let dir = Dir::new("ids");
        dir.write("p.lua", "local s = typetest.state(); s.n = (s.n or 0) + 1; typetest.run{ text = 'n' .. s.n }");
        let settings: SettingsToml = toml::from_str(&format!(
            "[[profiles]]\nname = \"Bigram ladder\"\nid = \"bigrams\"\nscript = \"{}\"",
            dir.0.join("p.lua").display()
        ))
        .unwrap();
        let state = dir.0.join("state");
        fs::create_dir_all(&state).unwrap();
        // Saved under the name by an earlier version.
        fs::write(state.join("Bigram_ladder.json"), r#"{"n": 4}"#).unwrap();

        let entry = &settings.profiles[0];
        let mut profile = Profile::from_entry(entry, &dir.0, &dir.0, &state).unwrap();
        assert_eq!((profile.id(), profile.name()), ("bigrams", "Bigram ladder"));
        assert_eq!(expect_test(profile.next(&settings, None)).text, "n5");
        assert!(state.join("bigrams.json").exists());

        let error = Profile::load(&settings, "nope", &dir.0, &dir.0).err().unwrap();
        assert_eq!(
            error.to_string(),
            "no profile \"nope\" in the config\n\nProfiles (--profile ID):\n  bigrams  Bigram ladder"
        );
        let none = Profile::load(&SettingsToml::default(), "x", &dir.0, &dir.0).err().unwrap();
        assert!(none.to_string().ends_with("There are no [[profiles]] in the config."));
    }

    #[test]
    fn errors_name_the_profile_and_the_problem() {
        let dir = Dir::new("errors");
        dir.write("bad.lua", "typetest.run{ text = 'x', speed = 3 }");
        dir.write("fail.lua", "typetest.exec('exit 3')");
        let base = SettingsToml::default();

        let error = load(&dir, &script_entry("bad.lua")).next(&base, None).err().unwrap();
        assert!(matches!(error, ProfileError::InvalidTest { .. }), "{error}");
        assert!(error.to_string().contains("speed"), "{error}");

        let error = load(&dir, &script_entry("fail.lua")).next(&base, None).err().unwrap();
        assert!(error.to_string().contains("exit 3"), "{error}");

        let neither = ProfileSection {
            name: "empty".into(),
            ..Default::default()
        };
        let error = Profile::from_entry(&neither, &dir.0, &dir.0, &dir.0).err().unwrap();
        assert!(matches!(error, ProfileError::InvalidEntry { what: "neither", .. }));
    }

    #[test]
    fn result_from_runner() {
        use std::time::Instant;

        let mut runner = TestRunner::new("ab");
        let requirements = TestRequirements {
            min_wpm: 0.0,
            min_accuracy: 100.0,
            min_consistency: 0.0,
        };
        assert_eq!(TestResult::new(&runner, Outcome::Failed, &requirements).wpm, 0.0);
        let start = Instant::now();
        runner.push(logic::Input::Character('a'), start);
        runner.push(logic::Input::Character('b'), start + std::time::Duration::from_millis(200));
        let result = TestResult::new(&runner, Outcome::Done, &requirements);
        assert_eq!(result.accuracy, 100.0);
        assert_eq!(result.duration, 0.2);
        assert!(result.met_requirements);
    }
}
