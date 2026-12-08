//! Running the practice library from the app: sources, generators, drills and profiles from
//! `config.toml`, see the `profiles` crate.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use history::{HistoryStore, Origin, SessionContext, SessionOptions};
use logic::{Arguments, HeaderMode, ParameterSpec, SettingsLookup, SettingsToml, TestOutcome};

use crate::{error_chain, FfiError, HitReference, Session};

fn load_config() -> Result<SettingsToml, FfiError> {
    SettingsToml::load(SettingsLookup {
        config_path: None,
        skip_file: false,
    })
    .map_err(|e| FfiError::Settings {
        message: error_chain(&e),
    })
}

/// A parameter value, as in `config.toml`.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ParamValue {
    Boolean { value: bool },
    Integer { value: i64 },
    Number { value: f64 },
    Text { value: String },
}

impl From<&logic::ParameterValue> for ParamValue {
    fn from(value: &logic::ParameterValue) -> Self {
        match value {
            logic::ParameterValue::Boolean(value) => Self::Boolean { value: *value },
            logic::ParameterValue::Integer(value) => Self::Integer { value: *value },
            logic::ParameterValue::Number(value) => Self::Number { value: *value },
            logic::ParameterValue::Text(value) => Self::Text { value: value.clone() },
        }
    }
}

impl From<ParamValue> for logic::ParameterValue {
    fn from(value: ParamValue) -> Self {
        match value {
            ParamValue::Boolean { value } => Self::Boolean(value),
            ParamValue::Integer { value } => Self::Integer(value),
            ParamValue::Number { value } => Self::Number(value),
            ParamValue::Text { value } => Self::Text(value),
        }
    }
}

/// What a parameter takes, for its control.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ParamKind {
    Integer { min: Option<i64>, max: Option<i64> },
    Number { min: Option<f64>, max: Option<f64> },
    Boolean,
    Choice { options: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Param {
    pub name: String,
    pub kind: ParamKind,
    pub default_value: ParamValue,
}

fn params(parameters: &std::collections::BTreeMap<String, ParameterSpec>) -> Vec<Param> {
    parameters
        .iter()
        .map(|(name, spec)| Param {
            name: name.clone(),
            kind: match spec {
                ParameterSpec::Integer { min, max, .. } => ParamKind::Integer { min: *min, max: *max },
                ParameterSpec::Number { min, max, .. } => ParamKind::Number { min: *min, max: *max },
                ParameterSpec::Boolean { .. } => ParamKind::Boolean,
                ParameterSpec::Choice { options, .. } => ParamKind::Choice {
                    options: options.clone(),
                },
            },
            default_value: (&spec.default_value()).into(),
        })
        .collect()
}

fn values(args: &Arguments) -> HashMap<String, ParamValue> {
    args.iter().map(|(name, value)| (name.clone(), value.into())).collect()
}

fn arguments(values: HashMap<String, ParamValue>) -> Arguments {
    values.into_iter().map(|(name, value)| (name, value.into())).collect()
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub language: Option<String>,
    pub category: String,
    /// Ids of the generators that take this source.
    pub generators: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct GeneratorInfo {
    pub id: String,
    pub name: String,
    pub params: Vec<Param>,
    /// Ids of the drills that take this generator.
    pub drills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DrillInfo {
    pub id: String,
    pub name: String,
    pub params: Vec<Param>,
    /// Generator parameters the drill sets itself; the app hides them.
    pub drives: Vec<String>,
}

/// A `[[profiles]]` entry for the start screen: shown by `name`, it fills in the pieces.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub source: String,
    pub generator: String,
    pub drill: Option<String>,
    pub args: HashMap<String, ParamValue>,
    pub drill_args: HashMap<String, ParamValue>,
}

/// Everything the start screen offers, with what fits together worked out.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Library {
    pub sources: Vec<SourceInfo>,
    pub generators: Vec<GeneratorInfo>,
    pub drills: Vec<DrillInfo>,
    pub profiles: Vec<ProfileInfo>,
}

/// The library in `config.toml`.
#[uniffi::export]
pub fn load_library() -> Result<Library, FfiError> {
    Ok(library(&load_config()?))
}

fn library(settings: &SettingsToml) -> Library {
    let generators = settings.all_generators();
    Library {
        sources: settings
            .sources
            .iter()
            .map(|source| SourceInfo {
                id: source.id.clone(),
                name: source.name().to_owned(),
                language: source.language.clone(),
                category: source.category.clone(),
                generators: generators.iter().filter(|g| g.accepts(source)).map(|g| g.id.clone()).collect(),
            })
            .collect(),
        generators: generators
            .iter()
            .map(|generator| GeneratorInfo {
                id: generator.id.clone(),
                name: generator.name().to_owned(),
                params: params(&generator.parameters),
                drills: settings
                    .drills
                    .iter()
                    .filter(|d| d.accepts(generator) && d.drives.iter().all(|p| generator.parameters.contains_key(p)))
                    .map(|d| d.id.clone())
                    .collect(),
            })
            .collect(),
        drills: settings
            .drills
            .iter()
            .map(|drill| DrillInfo {
                id: drill.id.clone(),
                name: drill.name().to_owned(),
                params: params(&drill.parameters),
                drives: drill.drives.clone(),
            })
            .collect(),
        profiles: settings
            .profiles
            .iter()
            .map(|profile| ProfileInfo {
                id: profile.id(),
                name: profile.name.clone(),
                source: profile.source.clone(),
                generator: profile.generator().to_owned(),
                drill: profile.drill.clone(),
                args: values(&profile.args),
                drill_args: values(&profile.drill_args),
            })
            .collect(),
    }
}

/// What to run: a profile's pieces as shown on the start screen, possibly changed there.
/// With `profile`, the profile's test options (rules, requirements, ...) apply too.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RunSelection {
    pub profile: Option<String>,
    pub source: String,
    pub generator: String,
    pub drill: Option<String>,
    pub args: HashMap<String, ParamValue>,
    pub drill_args: HashMap<String, ParamValue>,
}

fn state_file(selection: &RunSelection) -> PathBuf {
    profiles::state_path(
        &profiles::state_dir(),
        selection.profile.as_deref(),
        selection.drill.as_deref(),
        &selection.generator,
        &selection.source,
    )
}

fn state_error(path: &std::path::Path, e: impl std::fmt::Display) -> FfiError {
    FfiError::Profile {
        message: format!("{}: {e}", path.display()),
    }
}

/// The `state()` scripts saved for what `selection` would run, as indented JSON; `None` when
/// there is none yet.
#[uniffi::export]
pub fn read_state(selection: RunSelection) -> Result<Option<String>, FfiError> {
    let path = state_file(&selection);
    match fs::read_to_string(&path) {
        Ok(json) => Ok(Some(json)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(state_error(&path, e)),
    }
}

/// Replaces the saved state of what `selection` would run; `json` must be an object or array,
/// which is what `state()` gives scripts.
#[uniffi::export]
pub fn write_state(selection: RunSelection, json: String) -> Result<(), FfiError> {
    let path = state_file(&selection);
    let value: serde_json::Value = serde_json::from_str(&json).map_err(|e| FfiError::Profile {
        message: format!("the state isn't valid JSON: {e}"),
    })?;
    if !value.is_object() && !value.is_array() {
        return Err(FfiError::Profile {
            message: "the state must be a JSON object, like {}".to_owned(),
        });
    }
    let json = serde_json::to_string_pretty(&value).map_err(|e| state_error(&path, e))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| state_error(&path, e))?;
    }
    fs::write(&path, json).map_err(|e| state_error(&path, e))
}

/// Deletes the saved state of what `selection` would run, so its scripts start afresh.
#[uniffi::export]
pub fn reset_state(selection: RunSelection) -> Result<(), FfiError> {
    let path = state_file(&selection);
    match fs::remove_file(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(state_error(&path, e)),
        _ => Ok(()),
    }
}

/// How the app's last test of a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RunOutcome {
    Done,
    Failed,
    /// Ended early: recorded as canceled, and the drill never sees it. `next` offers the
    /// same test again.
    Canceled,
}

/// One test of a profile: a ready session plus what to show around it.
#[derive(uniffi::Record)]
pub struct ProfileTest {
    pub session: Arc<Session>,
    pub title: Option<String>,
    pub language: Option<String>,
    pub pace_wpm: Option<f64>,
    pub hit_reference: Option<HitReference>,
}

#[derive(uniffi::Enum)]
pub enum ProfileStep {
    Test { test: ProfileTest },
    Finished,
}

struct Current {
    session: Arc<Session>,
    test: profiles::PreparedTest,
    started_at_ms: u64,
}

struct Inner {
    run: profiles::Run,
    settings: SettingsToml,
    history: Option<HistoryStore>,
    current: Option<Current>,
    finished: bool,
}

/// A selection being run. `next` runs the scripts (and their commands) and can take a while,
/// so call it off the main thread.
#[derive(uniffi::Object)]
pub struct ProfileRun {
    name: String,
    inner: Mutex<Inner>,
}

#[uniffi::export]
impl ProfileRun {
    /// Prepares `selection` from `config.toml` and makes the library directory the working
    /// directory, so the scripts' own relative paths agree with `exec` and `read_lines`. With
    /// `timer`, the run ends after the test in which that many minutes of typing are reached.
    #[uniffi::constructor]
    pub fn new(selection: RunSelection, timer: Option<f64>) -> Result<Self, FfiError> {
        let mut settings = load_config()?;
        if let Some(id) = &selection.profile {
            let options = profiles::find_profile(&settings, id).map_err(run_error)?.options.clone();
            settings.apply(&options);
        }
        let selection = logic::Selection {
            profile: selection.profile,
            source: selection.source,
            generator: selection.generator,
            drill: selection.drill,
            args: arguments(selection.args),
            drill_args: arguments(selection.drill_args),
            title: None,
        };
        let config_path: PathBuf = logic::default_config_path();
        let library_dir = settings.library_dir(&config_path);
        let history_path = history::default_history_path();
        let mut run = profiles::Run::new(&settings, &selection, &library_dir, &history_path).map_err(run_error)?;
        run.set_timer(timer).map_err(run_error)?;
        std::env::set_current_dir(run.cwd()).map_err(|e| FfiError::Profile {
            message: format!("failed to enter {}: {e}", run.cwd().display()),
        })?;
        let history = if settings.history.enabled {
            HistoryStore::open(&history_path).ok()
        } else {
            None
        };
        Ok(Self {
            name: run.name().to_owned(),
            inner: Mutex::new(Inner {
                run,
                settings,
                history,
                current: None,
                finished: false,
            }),
        })
    }

    /// What the drill said when it ended ("Bigrams done!"), if anything.
    pub fn finished_message(&self) -> Option<String> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.run.finished_message().map(str::to_owned)
    }

    /// The display name.
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Typing time of the run's finished tests, in seconds.
    pub fn typed_seconds(&self) -> f64 {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).run.typed_seconds()
    }

    /// Whether the timer ended the session.
    pub fn timer_reached(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).run.timer_reached()
    }

    /// Records how the current test ended (`None` if it was canceled) and ends the profile
    /// without running the script any further.
    pub fn stop(&self, outcome: Option<RunOutcome>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = inner.current.take() {
            record(inner.history.as_mut(), &current, outcome.unwrap_or(RunOutcome::Canceled));
        }
        inner.finished = true;
    }

    /// Records how the previous test ended (pass `None` to start) and runs the script to its
    /// next test. A canceled test is offered again with a fresh session, without resuming the
    /// script, which only knows done and failed tests.
    pub fn next(&self, outcome: Option<RunOutcome>) -> Result<ProfileStep, FfiError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *inner;

        let mut result = None;
        if let Some(current) = inner.current.take() {
            let outcome = outcome.unwrap_or(RunOutcome::Canceled);
            record(inner.history.as_mut(), &current, outcome);
            let requirements = current.test.settings.requirements();
            let runner_outcome = match outcome {
                RunOutcome::Done => profiles::Outcome::Done,
                RunOutcome::Failed => profiles::Outcome::Failed,
                RunOutcome::Canceled => return Ok(inner.begin(current.test)),
            };
            let session = current.session.lock();
            result = Some(profiles::TestResult::new(session.runner(), runner_outcome, &requirements));
        }
        if inner.finished {
            return Ok(ProfileStep::Finished);
        }

        match inner.run.next(&inner.settings, result).map_err(run_error)? {
            profiles::Step::Finished => {
                inner.finished = true;
                Ok(ProfileStep::Finished)
            }
            profiles::Step::Test(test) => Ok(inner.begin(*test)),
        }
    }
}

impl Inner {
    /// Makes `test` the current one, with a fresh session.
    fn begin(&mut self, test: profiles::PreparedTest) -> ProfileStep {
        let session = Arc::new(Session::with_rules(test.text.clone(), test.settings.input_rules()));
        let step = ProfileTest {
            session: session.clone(),
            title: test.metadata.title.clone(),
            language: test.metadata.language.clone(),
            pace_wpm: test.settings.pace_wpm(),
            hit_reference: test.settings.hit_reference().map(Into::into),
        };
        self.current = Some(Current {
            session,
            test,
            started_at_ms: now_ms(),
        });
        ProfileStep::Test { test: step }
    }
}

fn run_error(error: profiles::RunError) -> FfiError {
    FfiError::Profile {
        message: error_chain(&error),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Records a test like the TUI does: only when something was typed.
fn record(history: Option<&mut HistoryStore>, current: &Current, outcome: RunOutcome) {
    let Some(store) = history else { return };
    let session = current.session.lock();
    let runner = session.runner();
    if runner.inputs().is_empty() {
        return;
    }
    let settings = &current.test.settings;
    let metadata = &current.test.metadata;
    let origin = &current.test.origin;
    let requirements = settings.requirements();
    let outcome = match outcome {
        RunOutcome::Done => TestOutcome::Done,
        RunOutcome::Failed => TestOutcome::Failed,
        RunOutcome::Canceled => TestOutcome::Canceled,
    };
    let met_requirements = outcome == TestOutcome::Done && runner.metrics().check(&requirements).is_ok();
    let context = SessionContext {
        client: "macos",
        origin: Origin {
            profile: origin.profile.as_deref(),
            generator: Some(&origin.generator),
            drill: origin.drill.as_deref(),
            suite: origin.suite,
            suite_title: origin.suite_title.as_deref(),
        },
        title: metadata.title.as_deref(),
        language: metadata.language.as_deref(),
        source: metadata.source.as_deref(),
        options: SessionOptions {
            rules: settings.input_rules(),
            standardize_typography: settings.text.standardize_typography,
            header: HeaderMode::Auto,
            random_words: None,
            pace_wpm: settings.pace_wpm(),
            hit_reference: settings.hit_reference(),
        },
        started_at_ms: current.started_at_ms,
    };
    // History is best effort here; the app has no terminal to warn on.
    let _ = store.record_test(&context, runner, outcome, None, &requirements, met_requirements);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_lists_what_fits_together() {
        let settings: SettingsToml = toml::from_str(
            r#"
[[sources]]
id = "bigrams"
category = "ngrams"
file = "b.txt"

[[sources]]
id = "wiki"
name = "Wikipedia"
category = "sentences"
file = "w.txt"

[[generators]]
id = "permutation"
accepts = ["ngrams"]
produces = "permutation"
script = "p.lua"
[generators.parameters]
n = { type = "integer", default = 50, min = 10 }

[[drills]]
id = "ladder"
accepts = ["permutation"]
drives = ["n"]
script = "l.lua"

[[drills]]
id = "any"
script = "a.lua"

[[profiles]]
name = "Bigrams"
source = "bigrams"
generator = "permutation"
drill = "ladder"
args = { n = 100 }
"#,
        )
        .unwrap();
        let library = library(&settings);
        assert_eq!(library.sources[0].generators, ["random", "verbatim", "permutation"]);
        assert_eq!(library.sources[1].generators, ["random", "verbatim"]);
        assert_eq!(library.sources[1].name, "Wikipedia");
        let permutation = library.generators.iter().find(|g| g.id == "permutation").unwrap();
        assert_eq!(permutation.drills, ["ladder", "any"]);
        assert_eq!(
            permutation.params[0].kind,
            ParamKind::Integer {
                min: Some(10),
                max: None
            }
        );
        assert_eq!(library.generators[0].drills, ["any"]);
        assert_eq!(library.drills[0].drives, ["n"]);
        let profile = &library.profiles[0];
        assert_eq!((profile.id.as_str(), profile.drill.as_deref()), ("bigrams", Some("ladder")));
        assert_eq!(profile.args["n"], ParamValue::Integer { value: 100 });
    }
}
