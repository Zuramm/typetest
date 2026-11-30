//! Running `[[profiles]]` entries from the app, see the `profiles` crate.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use history::{HistoryStore, SessionContext, SessionOptions};
use logic::{HeaderMode, SettingsLookup, SettingsToml, TestOutcome};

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

/// A `[[profiles]]` entry for the start screen: shown by `name`, started by `id`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
}

/// The profiles in `config.toml`, in order.
#[uniffi::export]
pub fn list_profiles() -> Result<Vec<ProfileInfo>, FfiError> {
    Ok(load_config()?
        .profiles
        .iter()
        .map(|profile| ProfileInfo {
            id: profile.id(),
            name: profile.name.clone(),
        })
        .collect())
}

/// How the app's last test of a profile ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RunOutcome {
    Done,
    Failed,
    /// Ends the profile.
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
    profile: profiles::Profile,
    settings: SettingsToml,
    history: Option<HistoryStore>,
    current: Option<Current>,
    finished: bool,
}

/// A profile being run. `next` executes the script (and its commands) and can take a while,
/// so call it off the main thread.
#[derive(uniffi::Object)]
pub struct ProfileRun {
    id: String,
    name: String,
    inner: Mutex<Inner>,
}

#[uniffi::export]
impl ProfileRun {
    /// Loads the profile with the id `id` from `config.toml` and makes its directory the
    /// working directory, so the script's own relative paths agree with `exec` and
    /// `read_lines`. With `timer`, the session ends after the test in which that many minutes
    /// of typing are reached.
    #[uniffi::constructor]
    pub fn new(id: String, timer: Option<f64>) -> Result<Self, FfiError> {
        let settings = load_config()?;
        let config_path = logic::default_config_path();
        let config_dir = config_path.parent().unwrap_or(Path::new("."));
        let history_path = history::default_history_path();
        let mut profile = profiles::Profile::load(&settings, &id, config_dir, &history_path).map_err(profile_error)?;
        profile.set_timer(timer).map_err(profile_error)?;
        std::env::set_current_dir(profile.cwd()).map_err(|e| FfiError::Profile {
            message: format!("failed to enter {}: {e}", profile.cwd().display()),
        })?;
        let history = if settings.history.enabled {
            HistoryStore::open(&history_path).ok()
        } else {
            None
        };
        Ok(Self {
            id: profile.id().to_owned(),
            name: profile.name().to_owned(),
            inner: Mutex::new(Inner {
                profile,
                settings,
                history,
                current: None,
                finished: false,
            }),
        })
    }

    /// The display name.
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Whether the timer ended the session.
    pub fn timer_reached(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).profile.timer_reached()
    }

    /// Records how the current test ended (`None` if it was canceled) and ends the profile
    /// without running the script any further.
    pub fn stop(&self, outcome: Option<RunOutcome>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = inner.current.take() {
            record(inner.history.as_mut(), &self.id, &current, outcome.unwrap_or(RunOutcome::Canceled));
        }
        inner.finished = true;
    }

    /// Records how the previous test ended (pass `None` to start) and runs the script to its
    /// next test. A canceled test ends the profile.
    pub fn next(&self, outcome: Option<RunOutcome>) -> Result<ProfileStep, FfiError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *inner;

        let mut result = None;
        if let Some(current) = inner.current.take() {
            let outcome = outcome.unwrap_or(RunOutcome::Canceled);
            record(inner.history.as_mut(), &self.id, &current, outcome);
            let requirements = current.test.settings.requirements();
            let runner_outcome = match outcome {
                RunOutcome::Done => profiles::Outcome::Done,
                RunOutcome::Failed => profiles::Outcome::Failed,
                RunOutcome::Canceled => {
                    inner.finished = true;
                    return Ok(ProfileStep::Finished);
                }
            };
            let session = current.session.lock();
            result = Some(profiles::TestResult::new(session.runner(), runner_outcome, &requirements));
        }
        if inner.finished {
            return Ok(ProfileStep::Finished);
        }

        match inner.profile.next(&inner.settings, result).map_err(profile_error)? {
            profiles::Step::Finished => {
                inner.finished = true;
                Ok(ProfileStep::Finished)
            }
            profiles::Step::Test(test) => {
                let session = Arc::new(Session::with_rules(test.text.clone(), test.settings.input_rules()));
                let step = ProfileTest {
                    session: session.clone(),
                    title: test.metadata.title.clone(),
                    language: test.metadata.language.clone(),
                    pace_wpm: test.settings.pace_wpm(),
                    hit_reference: test.settings.hit_reference().map(Into::into),
                };
                inner.current = Some(Current {
                    session,
                    test: *test,
                    started_at_ms: now_ms(),
                });
                Ok(ProfileStep::Test { test: step })
            }
        }
    }
}

fn profile_error(error: profiles::ProfileError) -> FfiError {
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

/// Records a test like the TUI does: only when something was typed. `profile` is the id.
fn record(history: Option<&mut HistoryStore>, profile: &str, current: &Current, outcome: RunOutcome) {
    let Some(store) = history else { return };
    let session = current.session.lock();
    let runner = session.runner();
    if runner.inputs().is_empty() {
        return;
    }
    let settings = &current.test.settings;
    let metadata = &current.test.metadata;
    let requirements = settings.requirements();
    let outcome = match outcome {
        RunOutcome::Done => TestOutcome::Done,
        RunOutcome::Failed => TestOutcome::Failed,
        RunOutcome::Canceled => TestOutcome::Canceled,
    };
    let met_requirements = outcome == TestOutcome::Done && runner.metrics().check(&requirements).is_ok();
    let context = SessionContext {
        client: "macos",
        profile: Some(profile),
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
