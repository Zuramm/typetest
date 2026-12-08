//! Running the practice library: a source, a generator and an optional drill from
//! `config.toml` (see `logic::library`), usually bundled in a profile.
//!
//! - The **source** is a table `{id, name, language, category, file, list}`; `list` (the file's
//!   non-empty lines) is read the first time a script uses it, once per run.
//! - A **generator** is a Lua script that gets the globals `source` and `args` (its parameters,
//!   defaults filled in) and returns a suite: `{title = ..., tests = {{text = ..., title = ...},
//!   ...}}`, where a plain string stands for a suite of one test and a test may be a plain
//!   string too. `random` and `verbatim` are built in.
//! - A **drill** is a Lua script that runs tests. It gets `source`, `args` (its own parameters)
//!   and `generator`, a function `generator(args, source)` returning a suite; both arguments
//!   are optional and override the run's. It runs as a coroutine: `typetest.run(test)` pauses
//!   it, the frontend runs the test and resumes it with the result, so the same drill works in
//!   every frontend. When the drill returns, the run is over; a string it returns is shown
//!   as the reason (see [`Run::finished_message`]). Without a drill, each suite runs
//!   from top to bottom, every test repeated until it meets its requirements, and then the
//!   next suite is generated, until the run is canceled or its timer ends it.
//!
//! The `typetest` table scripts get:
//!
//! - `run{text = ..., title, language, source, rules = {...}, requirements = {...},
//!   pace_caret, hit_error_bar, standardize_typography, retry}` runs one test and returns
//!   `{outcome = "done" | "failed", wpm, accuracy, consistency, duration, typing_time,
//!   met_requirements, attempts}` (accuracy and consistency in percent, duration and
//!   typing_time in seconds; typing_time leaves out pauses over 2 s). Pass the tests of
//!   a suite as they are (fields may be added), so the title shows the position in the suite
//!   and history records it. Fields left out come from the run's settings; `rules` and
//!   `requirements` take the keys of `[input]` and `[requirements]`. With `retry = true` the
//!   same test repeats until it meets its requirements (`retry = 3`: at most three attempts).
//!   Only drills can run tests.
//! - `typed_minutes()` is the typing time of this run so far (pauses over 2 s left out), and `timer` the run's time limit
//!   in minutes (nil without one, see [`Run::set_timer`]): the run ends after the test that
//!   reaches it, whatever the drill would do next.
//! - `status(text)` sets the title of the following tests that don't have their own.
//! - `exec(command)` runs a shell command in the library directory and returns its output;
//!   a failing command is an error.
//! - `read_lines(path)` returns a file's non-empty lines.
//! - `random(words, n)` and `permutate(words, combination, repetition)` build test texts.
//! - `state()` returns a table that is saved for the profile (or the drill and source) and
//!   comes back next time.
//! - `weighted_random(items, weights, n)` picks `n` items (with repeats) by weight, and
//!   `shuffle(list)` returns the list in random order.
//! - `history` answers questions about past tests without SQL, see [`history`]: `path`,
//!   `day_start(hour)`, `sessions{...}`, `summary{...}` and `bigrams{...}`.
//! - `query(sql, ...)` runs a read-only query on the history database and returns its rows.
//! - `history_path()` is the history database's path, the same as `history.path`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use logic::{
    Arguments, HeaderMode, LibraryError, OptionOverrides, ProfileSection, Resolved, Selection, SettingsToml,
    TestMetadata, TestRequirements, TestRunner,
};
use mlua::serde::SerializeOptions;
use mlua::thread::ThreadStatus;
use mlua::{Function, Lua, LuaSerdeExt, Table, Thread, Value, Variadic};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod history;

#[derive(Debug, Error)]
pub enum RunError {
    #[error(transparent)]
    Library(#[from] LibraryError),

    #[error("no profile {key:?} in the config\n\n{available}")]
    NoProfile { key: String, available: String },

    #[error("failed to read {what} script {}", path.display())]
    ReadScript {
        what: &'static str,
        path: PathBuf,
        source: io::Error,
    },

    #[error("{name}: {source}")]
    Lua { name: String, source: mlua::Error },

    #[error("{name}: typetest.run got an invalid test: {source}")]
    InvalidTest { name: String, source: mlua::Error },

    #[error("failed to save the state of {name} to {}", path.display())]
    SaveState { name: String, path: PathBuf, source: io::Error },
}

/// The `[[profiles]]` entry with the id (or full name) `key`.
pub fn find_profile<'a>(settings: &'a SettingsToml, key: &str) -> Result<&'a ProfileSection, RunError> {
    settings.profile(key).ok_or_else(|| RunError::NoProfile {
        key: key.to_owned(),
        available: settings.list_profiles(),
    })
}

/// How a test ended, as reported back to the drill. Canceled tests end the run instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Failed,
}

/// What `typetest.run` returns to the drill.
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
    /// Seconds spent typing: `duration` without pauses over 2 s. The timer counts these.
    pub typing_time: f64,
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
                typing_time: 0.0,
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
            typing_time: logic::typing_time(runner.timestamps()).as_secs_f64(),
            met_requirements: outcome == Outcome::Done && metrics.check(requirements).is_ok(),
        }
    }
}

/// Where a test sits in the suite it came from; set by the generator wrapper.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuiteRef {
    pub id: i64,
    pub title: Option<String>,
    pub index: usize,
    pub count: usize,
}

/// The table a drill passes to `typetest.run`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSpec {
    pub text: String,
    pub title: Option<String>,
    pub language: Option<String>,
    pub source: Option<String>,
    pub suite: Option<SuiteRef>,
    #[serde(flatten)]
    pub options: OptionOverrides,
}

/// Which library pieces a test came from, for history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TestOrigin {
    pub profile: Option<String>,
    pub source: String,
    pub generator: String,
    pub drill: Option<String>,
    pub suite: Option<i64>,
    pub suite_title: Option<String>,
}

/// A test ready for a frontend to run.
#[derive(Debug, Clone)]
pub struct PreparedTest {
    pub text: String,
    /// Title, language and source (the source's id, unless the drill set another).
    pub metadata: TestMetadata,
    pub origin: TestOrigin,
    /// The run's settings with the test's overrides applied; use its `input_rules()`,
    /// `requirements()`, `pace_wpm()` and `hit_reference()`.
    pub settings: SettingsToml,
}

pub enum Step {
    /// Run this test, then pass its result to [`Run::next`].
    Test(Box<PreparedTest>),
    /// The run is over.
    Finished,
}

/// Sets up `run`, `status`, the generator wrapper and the drill's environment, and returns
/// the drill as a function.
const PRELUDE: &str = r#"
local typetest, internal = ...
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
      test.title = (title or internal.default_title) .. " · attempt " .. attempts
    end
    local result = coroutine.yield(test)
    result.attempts = attempts
    if not retry or result.met_requirements
        or (math.type(retry) == "integer" and attempts >= retry) then
      return result
    end
  end
end

local function copy(t)
  local c = {}
  for k, v in pairs(t) do c[k] = v end
  return c
end

-- A generator's result as a suite: every test a table with `text`, `title` and `suite`.
local function suite_of(result, where)
  if type(result) == "string" then
    result = { tests = { result } }
  end
  if type(result) ~= "table" or type(result.tests) ~= "table" or #result.tests == 0 then
    error(where .. " must return a text or a suite {tests = {...}} with at least one test", 0)
  end
  local id = internal.suite_id()
  local tests = {}
  for i, test in ipairs(result.tests) do
    if type(test) == "string" then
      test = { text = test }
    end
    if type(test) ~= "table" or type(test.text) ~= "string" then
      error(where .. ": test " .. i .. " has no text", 0)
    end
    tests[i] = {
      text = test.text,
      title = test.title or result.title,
      suite = { id = id, title = result.title, index = i, count = #result.tests },
    }
  end
  return { title = result.title, tests = tests }
end

local function generator(args, source)
  local merged = copy(internal.generator_args)
  if args ~= nil then
    for k, v in pairs(args) do merged[k] = v end
  end
  merged = internal.check_args(merged)
  local src = internal.source
  if source ~= nil then
    src = setmetatable(copy(source), { __index = internal.source })
  end
  local env = setmetatable({ source = src, args = merged }, { __index = _G })
  local chunk = assert(load(internal.generator_code, internal.generator_chunk, "t", env))
  return suite_of(chunk(), "generator " .. internal.generator_id)
end

local env = setmetatable(
  { source = internal.source, args = internal.drill_args, generator = generator },
  { __index = _G })
return assert(load(internal.drill_code, internal.drill_chunk, "t", env))
"#;

/// The built-in generators' scripts.
const RANDOM: &str = "return typetest.random(source.list, args.count)";
const VERBATIM: &str = r#"return table.concat(source.list, " ")"#;

/// Without a drill: every suite from top to bottom, each test until it meets its requirements.
const DEFAULT_DRILL: &str = r#"
while true do
  for _, test in ipairs(generator().tests) do
    test.retry = true
    typetest.run(test)
  end
end
"#;

const STATE_KEY: &str = "typetest_state";

/// One run of a selection: the drill (or the default) as a coroutine, plus the timer.
pub struct Run {
    /// The profile's name, or the default title; for messages.
    name: String,
    default_title: String,
    origin: TestOrigin,
    source_language: Option<String>,
    /// The run's time limit in minutes: it ends once this much is typed.
    timer: Option<f64>,
    /// Typing time of this run so far, in seconds (first to last keystroke of each test,
    /// without pauses over 2 s).
    typed_seconds: Arc<Mutex<f64>>,
    cwd: PathBuf,
    lua: Lua,
    thread: Thread,
    state_path: PathBuf,
    /// What the drill returned when it ended, if it was a string.
    finished_message: Option<String>,
}

impl Run {
    /// Prepares `selection` from `settings`. Relative paths are relative to `library_dir`
    /// (see `SettingsToml::library_dir`), which is also where commands run.
    pub fn new(
        settings: &SettingsToml,
        selection: &Selection,
        library_dir: &Path,
        history_path: &Path,
    ) -> Result<Self, RunError> {
        Self::with_state_dir(settings, selection, library_dir, history_path, &state_dir())
    }

    fn with_state_dir(
        settings: &SettingsToml,
        selection: &Selection,
        library_dir: &Path,
        history_path: &Path,
        state_dir: &Path,
    ) -> Result<Self, RunError> {
        let resolved = settings.check_selection(selection)?;
        let Resolved {
            source,
            generator,
            drill,
            args,
            drill_args,
        } = &resolved;

        let mut names = vec![source.name(), generator.name()];
        if let Some(drill) = drill {
            names.push(drill.name());
        }
        let default_title = selection.title.clone().unwrap_or_else(|| names.join(" · "));
        let name = match &selection.profile {
            Some(id) => settings.profile(id).map_or_else(|| id.clone(), |p| p.name.clone()),
            None => default_title.clone(),
        };
        let lua_error = |source| RunError::Lua {
            name: name.clone(),
            source,
        };

        let read = |what, script: &Path| {
            let path = logic::expand_home(library_dir, script);
            fs::read_to_string(&path)
                .map(|code| (code, format!("@{}", path.display())))
                .map_err(|source| RunError::ReadScript { what, path, source })
        };
        let (generator_code, generator_chunk) = match (&generator.script, generator.id.as_str()) {
            (Some(script), _) => read("generator", script)?,
            (None, "verbatim") => (VERBATIM.to_owned(), "=verbatim".to_owned()),
            (None, _) => (RANDOM.to_owned(), "=random".to_owned()),
        };
        let (drill_code, drill_chunk) = match drill {
            Some(drill) => read("drill", &drill.script)?,
            None => (DEFAULT_DRILL.to_owned(), "=default drill".to_owned()),
        };

        let lua = Lua::new();
        let setup = || -> mlua::Result<(Table, Function, Arc<Mutex<f64>>)> {
            let typetest = api(&lua, library_dir, history_path)?;
            let typed_seconds = Arc::new(Mutex::new(0.0));
            let typed = typed_seconds.clone();
            typetest.set(
                "typed_minutes",
                lua.create_function(move |_, ()| Ok(*typed.lock().unwrap_or_else(|e| e.into_inner()) / 60.0))?,
            )?;
            lua.globals().set("typetest", &typetest)?;
            let package: Table = lua.globals().get("package")?;
            let path: String = package.get("path")?;
            let dir = library_dir.display();
            package.set("path", format!("{dir}/?.lua;{dir}/?/init.lua;{path}"))?;

            let internal = lua.create_table()?;
            internal.set("default_title", default_title.as_str())?;
            internal.set("source", source_table(&lua, source, library_dir)?)?;
            internal.set("generator_id", generator.id.as_str())?;
            internal.set("generator_code", generator_code.as_str())?;
            internal.set("generator_chunk", generator_chunk.as_str())?;
            internal.set("generator_args", arguments_table(&lua, args)?)?;
            let parameters = generator.parameters.clone();
            let whose = format!("generator {:?}", generator.id);
            internal.set(
                "check_args",
                lua.create_function(move |lua, args: Value| {
                    let args: Arguments = lua.from_value(args)?;
                    let checked =
                        logic::check_arguments(&parameters, &args, &whose).map_err(mlua::Error::runtime)?;
                    arguments_table(lua, &checked)
                })?,
            )?;
            let counter = AtomicI64::new(0);
            internal.set(
                "suite_id",
                lua.create_function(move |_, ()| {
                    let ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);
                    Ok(ms * 1000 + counter.fetch_add(1, Ordering::Relaxed) % 1000)
                })?,
            )?;
            internal.set("drill_args", arguments_table(&lua, drill_args)?)?;
            internal.set("drill_code", drill_code.as_str())?;
            internal.set("drill_chunk", drill_chunk.as_str())?;
            let drill: Function = lua.load(PRELUDE).set_name("=typetest prelude").call((typetest.clone(), internal))?;
            Ok((typetest, drill, typed_seconds))
        };
        let (_, drill_function, typed_seconds) = setup().map_err(lua_error)?;

        let state_path = state_path(
            state_dir,
            selection.profile.as_deref(),
            drill.as_ref().map(|d| d.id.as_str()),
            &generator.id,
            &source.id,
        );
        let saved = fs::read_to_string(&state_path)
            .ok()
            .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok());
        if let Some(saved) = saved {
            let state = lua.to_value(&saved).map_err(lua_error)?;
            lua.set_named_registry_value(STATE_KEY, state).map_err(lua_error)?;
        }
        let thread = lua.create_thread(drill_function).map_err(lua_error)?;

        Ok(Self {
            name,
            default_title,
            origin: TestOrigin {
                profile: selection.profile.clone(),
                source: source.id.clone(),
                generator: generator.id.clone(),
                drill: drill.as_ref().map(|d| d.id.clone()),
                suite: None,
                suite_title: None,
            },
            source_language: source.language.clone(),
            timer: None,
            typed_seconds,
            cwd: library_dir.to_owned(),
            lua,
            thread,
            state_path,
            finished_message: None,
        })
    }

    /// The profile's name, or `source · generator · drill`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The profile's id, as recorded in history.
    pub fn profile(&self) -> Option<&str> {
        self.origin.profile.as_deref()
    }

    /// The string the drill returned when it ended ("Bigrams done"), for frontends to show.
    pub fn finished_message(&self) -> Option<&str> {
        self.finished_message.as_deref()
    }

    /// Typing time of the finished tests of this run, in seconds (first to last keystroke of
    /// each, without pauses over 2 s), to show next to the timer.
    pub fn typed_seconds(&self) -> f64 {
        *self.typed_seconds.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The run's time limit in minutes, if it has one.
    pub fn timer(&self) -> Option<f64> {
        self.timer
    }

    /// Whether the timer ended the run (so frontends can say why it stopped).
    pub fn timer_reached(&self) -> bool {
        let typed = *self.typed_seconds.lock().unwrap_or_else(|e| e.into_inner());
        self.timer.is_some_and(|minutes| typed >= minutes * 60.0)
    }

    /// A time limit for this run: after the test in which this many minutes of typing (first
    /// to last keystroke of each test) are reached, the run ends, whatever the drill would do
    /// next. Scripts see it as `typetest.timer`.
    pub fn set_timer(&mut self, minutes: Option<f64>) -> Result<(), RunError> {
        self.timer = minutes;
        let set = || -> mlua::Result<()> {
            let typetest: Table = self.lua.globals().get("typetest")?;
            typetest.set("timer", minutes)
        };
        set().map_err(|source| RunError::Lua {
            name: self.name.clone(),
            source,
        })
    }

    /// The library directory: commands and relative paths in scripts start there. Frontends
    /// should make it the working directory, so Lua's own `io.open` agrees.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Runs the drill until it asks for the next test or finishes. Pass `None` to start and
    /// the previous test's result afterwards. `base` is the run's settings (config, profile
    /// options and command-line flags). Once the timer's minutes are typed, it finishes
    /// without resuming the drill.
    pub fn next(&mut self, base: &SettingsToml, result: Option<TestResult>) -> Result<Step, RunError> {
        let lua_error = |source| RunError::Lua {
            name: self.name.clone(),
            source,
        };
        if let Some(result) = &result {
            let mut typed = self.typed_seconds.lock().unwrap_or_else(|e| e.into_inner());
            *typed += result.typing_time;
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
            ThreadStatus::Finished => {
                if let Value::String(message) = value {
                    self.finished_message = Some(message.to_string_lossy());
                }
                Ok(Step::Finished)
            }
            _ => {
                let spec: TestSpec = self.lua.from_value(value).map_err(|source| RunError::InvalidTest {
                    name: self.name.clone(),
                    source,
                })?;
                Ok(Step::Test(Box::new(self.prepare(spec, base))))
            }
        }
    }

    /// Applies a test's overrides to `base` and fills in title, language and origin. The text
    /// may start with a metadata header, as a command's output may; the spec's own fields win.
    fn prepare(&self, spec: TestSpec, base: &SettingsToml) -> PreparedTest {
        let mut settings = base.clone();
        settings.apply(&spec.options);

        let trimmed = spec.text.trim_end();
        let (header, body) =
            logic::split_header(trimmed, HeaderMode::Auto).unwrap_or((TestMetadata::default(), trimmed));
        let mut title = spec.title.or(header.title).unwrap_or_else(|| self.default_title.clone());
        if let Some(suite) = spec.suite.as_ref().filter(|suite| suite.count > 1) {
            title = format!("{title} · {}/{}", suite.index, suite.count);
        }
        let metadata = TestMetadata {
            title: Some(title),
            language: spec.language.or(header.language).or_else(|| self.source_language.clone()),
            source: Some(spec.source.or(header.source).unwrap_or_else(|| self.origin.source.clone())),
        };
        let text = if settings.text.standardize_typography {
            logic::standardize_typography(body)
        } else {
            body.to_owned()
        };
        PreparedTest {
            text,
            metadata,
            origin: TestOrigin {
                suite: spec.suite.as_ref().map(|s| s.id),
                suite_title: spec.suite.and_then(|s| s.title),
                ..self.origin.clone()
            },
            settings,
        }
    }

    fn save_state(&self) -> Result<(), RunError> {
        let Ok(Value::Table(state)) = self.lua.named_registry_value::<Value>(STATE_KEY) else {
            return Ok(());
        };
        let json: serde_json::Value = self.lua.from_value(Value::Table(state)).map_err(|source| RunError::Lua {
            name: self.name.clone(),
            source,
        })?;
        let save_error = |source| RunError::SaveState {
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

/// The `source` table scripts get; `list` is read from the file on first use.
fn source_table(lua: &Lua, source: &logic::SourceSection, library_dir: &Path) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let path = logic::expand_home(library_dir, &source.file);
    table.set("id", source.id.as_str())?;
    table.set("name", source.name())?;
    table.set("language", source.language.as_deref())?;
    table.set("category", source.category.as_str())?;
    table.set("file", path.display().to_string())?;
    let meta = lua.create_table()?;
    meta.set(
        "__index",
        lua.create_function(move |lua, (table, key): (Table, Value)| {
            let is_list = matches!(&key, Value::String(key) if key.as_bytes().as_ref() == b"list");
            if !is_list {
                return Ok(Value::Nil);
            }
            let text = fs::read_to_string(&path)
                .map_err(|e| mlua::Error::runtime(format!("failed to read source {}: {e}", path.display())))?;
            let list = lua.create_sequence_from(text.lines().map(str::trim).filter(|line| !line.is_empty()))?;
            table.raw_set("list", &list)?;
            Ok(Value::Table(list))
        })?,
    )?;
    table.set_metatable(Some(meta))?;
    Ok(table)
}

fn arguments_table(lua: &Lua, args: &Arguments) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (name, value) in args {
        let value = match value {
            logic::ParameterValue::Boolean(b) => Value::Boolean(*b),
            logic::ParameterValue::Integer(i) => Value::Integer(*i),
            logic::ParameterValue::Number(n) => Value::Number(*n),
            logic::ParameterValue::Text(s) => Value::String(lua.create_string(s)?),
        };
        table.set(name.as_str(), value)?;
    }
    Ok(table)
}

/// Where run states are kept: `<data dir>/typetest/profiles/<profile id>.json`.
pub fn state_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typetest")
        .join("profiles")
}

/// The file a run's `state()` is saved in: by the profile, or else by the drill (the generator
/// without one) and the source.
pub fn state_path(
    state_dir: &Path,
    profile: Option<&str>,
    drill: Option<&str>,
    generator: &str,
    source: &str,
) -> PathBuf {
    let key = match (profile, drill) {
        (Some(profile), _) => profile.to_owned(),
        (None, Some(drill)) => format!("{drill}-{source}"),
        (None, None) => format!("{generator}-{source}"),
    };
    state_dir.join(format!("{}.json", file_name(&key)))
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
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
            let path = logic::expand_home(&dir, Path::new(&path));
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
    use logic::{CorrectionMode, Difficulty, StopOnError};

    struct Dir(PathBuf);

    impl Dir {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("typetest-runs-{}-{label}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, contents).unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const LIBRARY: &str = r#"
[[sources]]
id = "words"
name = "Words"
language = "en"
category = "words"
file = "words.txt"

[[sources]]
id = "ngrams"
name = "Bigrams"
category = "ngrams"
file = "ngrams.txt"

[[generators]]
id = "chunks"
name = "Chunks"
accepts = ["ngrams"]
produces = "chunks"
script = "chunks.lua"
[generators.parameters]
c = { type = "integer", default = 2, min = 1 }
r = { type = "integer", default = 1, min = 1 }

[[drills]]
id = "ladder"
name = "Ladder"
accepts = ["chunks"]
drives = ["c"]
script = "ladder.lua"
[drills.parameters]
top = { type = "integer", default = 3 }

[[drills]]
id = "script"
name = "Script"
script = "script.lua"
"#;

    fn setup(label: &str) -> (Dir, SettingsToml) {
        let dir = Dir::new(label);
        dir.write("words.txt", "alpha\n beta \n\ngamma\n");
        dir.write("ngrams.txt", "th\nhe\nin\ner\n");
        // One round: every bigram once, in chunks of `c`, each repeated `r` times.
        dir.write(
            "chunks.lua",
            r#"
            local tests = {}
            for i = 1, #source.list, args.c do
              local chunk = {}
              for j = i, math.min(i + args.c - 1, #source.list) do chunk[#chunk + 1] = source.list[j] end
              local text = table.concat(chunk, " ")
              tests[#tests + 1] = (text .. " "):rep(args.r):sub(1, -2)
            end
            return { title = ("c%d r%d"):format(args.c, args.r), tests = tests }
            "#,
        );
        // Raises c after each passed round, up to `top`.
        dir.write(
            "ladder.lua",
            r#"
            local state = typetest.state()
            state.c = state.c or 1
            while state.c <= args.top do
              local passed = true
              for _, test in ipairs(generator({ c = state.c }).tests) do
                test.requirements = { min_wpm = 40 }
                if not typetest.run(test).met_requirements then passed = false break end
              end
              if passed then state.c = state.c + 1 end
            end
            return "top reached"
            "#,
        );
        let settings: SettingsToml = toml::from_str(LIBRARY).unwrap();
        settings.check_library().unwrap();
        (dir, settings)
    }

    fn select(source: &str, generator: &str, drill: Option<&str>) -> Selection {
        Selection {
            source: source.into(),
            generator: generator.into(),
            drill: drill.map(Into::into),
            ..Default::default()
        }
    }

    fn start(dir: &Dir, settings: &SettingsToml, selection: &Selection) -> Run {
        Run::with_state_dir(settings, selection, &dir.0, &dir.0.join("history.sqlite3"), &dir.0.join("state"))
            .unwrap()
    }

    fn expect_test(step: Result<Step, RunError>) -> PreparedTest {
        match step.unwrap() {
            Step::Test(test) => *test,
            Step::Finished => panic!("expected a test"),
        }
    }

    fn result(met: bool, duration: f64) -> TestResult {
        TestResult {
            outcome: Outcome::Done,
            wpm: 50.0,
            accuracy: 100.0,
            consistency: 80.0,
            duration,
            typing_time: duration,
            met_requirements: met,
        }
    }

    #[test]
    fn random_runs_without_a_drill_and_repeats_until_met() {
        let (dir, settings) = setup("random");
        let mut selection = select("words", "random", None);
        selection.args.insert("count".into(), logic::ParameterValue::Integer(2));
        let mut run = start(&dir, &settings, &selection);
        let base = SettingsToml::default();

        let first = expect_test(run.next(&base, None));
        let words: Vec<&str> = first.text.split(' ').collect();
        assert_eq!(words.len(), 2);
        assert!(words.iter().all(|w| ["alpha", "beta", "gamma"].contains(w)), "{words:?}");
        assert_eq!(first.metadata.title.as_deref(), Some("Words · Random"));
        assert_eq!(first.metadata.language.as_deref(), Some("en"));
        assert_eq!(first.metadata.source.as_deref(), Some("words"));
        assert_eq!(first.origin.generator, "random");
        assert!(first.origin.suite.is_some());

        let again = expect_test(run.next(&base, Some(result(false, 1.0))));
        assert_eq!(again.text, first.text);
        assert_eq!(again.metadata.title.as_deref(), Some("Words · Random · attempt 2"));
        assert_eq!(again.origin.suite, first.origin.suite);

        let next = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_ne!(next.origin.suite, first.origin.suite);
    }

    #[test]
    fn verbatim_joins_the_whole_source() {
        let (dir, settings) = setup("verbatim");
        let mut run = start(&dir, &settings, &select("words", "verbatim", None));
        assert_eq!(expect_test(run.next(&SettingsToml::default(), None)).text, "alpha beta gamma");
    }

    #[test]
    fn suites_run_top_to_bottom_with_their_position() {
        let (dir, settings) = setup("suite");
        let mut selection = select("ngrams", "chunks", None);
        selection.args.insert("r".into(), logic::ParameterValue::Integer(2));
        let mut run = start(&dir, &settings, &selection);
        let base = SettingsToml::default();
        let first = expect_test(run.next(&base, None));
        assert_eq!(first.text, "th he th he");
        assert_eq!(first.metadata.title.as_deref(), Some("c2 r2 · 1/2"));
        assert_eq!(first.origin.suite_title.as_deref(), Some("c2 r2"));
        assert_eq!(first.metadata.language, None);
        let second = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_eq!(second.text, "in er in er");
        assert_eq!(second.metadata.title.as_deref(), Some("c2 r2 · 2/2"));
        // The next suite starts over.
        assert_eq!(expect_test(run.next(&base, Some(result(true, 1.0)))).text, "th he th he");
    }

    #[test]
    fn drill_drives_the_generator_and_keeps_its_state() {
        let (dir, settings) = setup("ladder");
        let selection = Selection {
            profile: Some("ladder".into()),
            ..select("ngrams", "chunks", Some("ladder"))
        };
        let base = SettingsToml::default();
        let mut run = start(&dir, &settings, &selection);
        let test = expect_test(run.next(&base, None));
        assert_eq!(test.text, "th");
        assert_eq!(test.metadata.title.as_deref(), Some("c1 r1 · 1/4"));
        assert_eq!(test.settings.requirements().min_wpm, 40.0);
        assert_eq!(test.origin.drill.as_deref(), Some("ladder"));
        // A miss starts the round over; four passes finish it.
        assert_eq!(expect_test(run.next(&base, Some(result(false, 1.0)))).text, "th");
        for _ in 0..3 {
            expect_test(run.next(&base, Some(result(true, 1.0))));
        }
        let round_two = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_eq!(round_two.text, "th he");
        drop(run);
        // Saved by the profile alone, where the app looks for it.
        let path = state_path(&dir.0.join("state"), Some("ladder"), Some("other"), "random", "words");
        assert!(path.ends_with("state/ladder.json") && path.exists(), "{}", path.display());
        let without_profile = state_path(Path::new("s"), None, Some("ladder"), "chunks", "ngrams");
        assert_eq!(without_profile, Path::new("s/ladder-ngrams.json"));
        let without_drill = state_path(Path::new("s"), None, None, "my gen", "ngrams");
        assert_eq!(without_drill, Path::new("s/my_gen-ngrams.json"));

        // The state comes back: the next run starts at c = 2 and ends after c = 3 (`top`).
        let mut run = start(&dir, &settings, &selection);
        assert_eq!(expect_test(run.next(&base, None)).text, "th he");
        expect_test(run.next(&base, Some(result(true, 1.0))));
        let c3 = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_eq!(c3.text, "th he in");
        expect_test(run.next(&base, Some(result(true, 1.0))));
        assert!(matches!(run.next(&base, Some(result(true, 1.0))), Ok(Step::Finished)));
        assert_eq!(run.finished_message(), Some("top reached"));
    }

    #[test]
    fn drill_runs_with_options_and_can_change_the_source() {
        let (dir, settings) = setup("script");
        dir.write(
            "script.lua",
            r#"
            local r = typetest.run{ text = "first", title = "one" }
            typetest.status("wpm was " .. math.floor(r.wpm))
            typetest.run{ text = "second", rules = { difficulty = "expert", stop_on_error = "word", correction = "word" }, pace_caret = 50 }
            local suite = generator(nil, { list = { "x", "y" } })
            typetest.run(suite.tests[1])
            typetest.run{ text = args.n == nil and source.name or "?" }
            "#,
        );
        let base = SettingsToml::default();
        let mut run = start(&dir, &settings, &select("words", "verbatim", Some("script")));
        let first = expect_test(run.next(&base, None));
        assert_eq!((first.text.as_str(), first.metadata.title.as_deref()), ("first", Some("one")));

        let second = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_eq!(second.metadata.title.as_deref(), Some("wpm was 50"));
        assert_eq!(second.settings.input_rules().difficulty, Difficulty::Expert);
        assert_eq!(second.settings.input_rules().stop_on_error, StopOnError::Word);
        assert_eq!(second.settings.input_rules().correction, CorrectionMode::Word);
        assert_eq!(second.settings.pace_wpm(), Some(50.0));

        let changed = expect_test(run.next(&base, Some(result(true, 1.0))));
        assert_eq!(changed.text, "x y");
        assert_eq!(changed.metadata.language.as_deref(), Some("en"));
        assert_eq!(expect_test(run.next(&base, Some(result(true, 1.0)))).text, "Words");
        assert!(matches!(run.next(&base, Some(result(true, 1.0))), Ok(Step::Finished)));
    }

    #[test]
    fn timer_ends_the_run_after_the_test_that_reaches_it() {
        let (dir, settings) = setup("timer");
        dir.write(
            "script.lua",
            r#"
            while true do
              typetest.run{ text = ("%.1f of %s"):format(typetest.typed_minutes(), tostring(typetest.timer)) }
            end
            "#,
        );
        let base = SettingsToml::default();
        let selection = select("words", "random", Some("script"));
        let mut run = start(&dir, &settings, &selection);
        run.set_timer(Some(2.0)).unwrap();
        assert_eq!(expect_test(run.next(&base, None)).text, "0.0 of 2.0");
        assert_eq!(expect_test(run.next(&base, Some(result(true, 90.0)))).text, "1.5 of 2.0");
        assert_eq!((run.typed_seconds(), run.timer()), (90.0, Some(2.0)));
        assert!(!run.timer_reached());
        assert!(matches!(run.next(&base, Some(result(true, 40.0))), Ok(Step::Finished)));
        assert!(run.timer_reached());

        let mut endless = start(&dir, &settings, &selection);
        assert_eq!(expect_test(endless.next(&base, None)).text, "0.0 of nil");
        assert!(matches!(endless.next(&base, Some(result(true, 600.0))), Ok(Step::Test(_))));
    }

    #[test]
    fn helpers_read_files_and_run_commands_in_the_library_dir() {
        let (dir, settings) = setup("helpers");
        dir.write("plain.txt", "alpha\nbeta\n\ngamma\n");
        dir.write(
            "script.lua",
            r#"
            local words = typetest.read_lines("plain.txt")
            local here = typetest.exec("cat plain.txt | wc -l | tr -d ' '")
            typetest.run{ text = #words .. " " .. here .. " " .. typetest.random(words, 2) }
            "#,
        );
        let mut run = start(&dir, &settings, &select("words", "random", Some("script")));
        let test = expect_test(run.next(&SettingsToml::default(), None));
        let parts: Vec<&str> = test.text.split(' ').collect();
        assert_eq!(&parts[..2], ["3", "4"]);
        assert_eq!(parts.len(), 4);
    }

    #[test]
    fn query_and_history_helpers() {
        let (dir, settings) = setup("history");
        let db = rusqlite::Connection::open(dir.0.join("history.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY, started_at_ms INTEGER, duration_ms INTEGER, wpm REAL,
                accuracy REAL, consistency REAL, outcome TEXT, completed INTEGER,
                met_requirements INTEGER, client TEXT, profile TEXT, title TEXT, language TEXT,
                source TEXT, difficulty TEXT, expected_text TEXT
            );
            INSERT INTO sessions VALUES
                (1, 4102444800000, 120000, 61, 0.97, 80, 'done', 1, 1, 'tui', 'p', NULL, NULL, 'words', 'normal', 'x');",
        )
        .unwrap();
        drop(db);
        dir.write(
            "script.lua",
            r#"
            local h = typetest.history
            local today = h.summary{ since = h.day_start(4), completed = true, source = "words" }
            local none = h.summary{ generator = "random" }
            local last = h.sessions{ limit = 1 }[1]
            local rows = typetest.query("SELECT COUNT(*) FROM sessions WHERE wpm > ?", 50)
            local picks = typetest.weighted_random({ "a", "b" }, { 0, 1 }, 3)
            assert(h.path == typetest.history_path())
            typetest.run{ text = today.tests .. " " .. none.tests .. " " .. last.wpm .. " "
                .. rows[1][1] .. " " .. table.concat(picks) }
            "#,
        );
        let mut run = start(&dir, &settings, &select("words", "random", Some("script")));
        assert_eq!(expect_test(run.next(&SettingsToml::default(), None)).text, "1 0 61.0 1 bbb");
    }

    #[test]
    fn errors_name_the_run_and_the_problem() {
        let (dir, settings) = setup("errors");
        let base = SettingsToml::default();
        let run_script = |code: &str| {
            dir.write("script.lua", code);
            start(&dir, &settings, &select("words", "random", Some("script"))).next(&base, None)
        };

        let error = run_script("typetest.run{ text = 'x', speed = 3 }").err().unwrap();
        assert!(matches!(error, RunError::InvalidTest { .. }), "{error}");
        assert!(error.to_string().contains("speed"), "{error}");

        let error = run_script("typetest.exec('exit 3')").err().unwrap();
        assert!(error.to_string().contains("exit 3"), "{error}");

        let error = run_script("generator({ count = 0 })").err().unwrap();
        assert!(error.to_string().contains("parameter \"count\": 0 is outside 1..=1000"), "{error}");

        dir.write("chunks.lua", "return { tests = {} }");
        let error = start(&dir, &settings, &select("ngrams", "chunks", None)).next(&base, None).err().unwrap();
        assert!(error.to_string().contains("generator chunks must return a text or a suite"), "{error}");

        let error = Run::with_state_dir(&settings, &select("words", "chunks", None), &dir.0, &dir.0, &dir.0)
            .err()
            .unwrap();
        assert!(matches!(error, RunError::Library(LibraryError::SourceNotAccepted { .. })), "{error}");

        let error = find_profile(&settings, "nope").err().unwrap();
        assert_eq!(error.to_string(), "no profile \"nope\" in the config\n\nThere are no profiles in the config.");
    }

    #[test]
    fn result_from_runner() {
        use std::time::Instant;

        let mut runner = TestRunner::new("abc");
        let requirements = TestRequirements {
            min_wpm: 0.0,
            min_accuracy: 100.0,
            min_consistency: 0.0,
        };
        assert_eq!(TestResult::new(&runner, Outcome::Failed, &requirements).wpm, 0.0);
        let start = Instant::now();
        runner.push(logic::Input::Character('a'), start);
        runner.push(logic::Input::Character('b'), start + std::time::Duration::from_millis(200));
        runner.push(logic::Input::Character('c'), start + std::time::Duration::from_millis(3200));
        let result = TestResult::new(&runner, Outcome::Done, &requirements);
        assert_eq!(result.accuracy, 100.0);
        assert_eq!((result.duration, result.typing_time), (3.2, 0.2));
        assert!(result.met_requirements);
    }
}
