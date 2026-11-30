use std::any::Any;
use std::error::Error;
use std::io::{self, Read};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use history::{default_history_path, HistoryStore, SessionContext, SessionOptions};
use logic::{
    default_config_path, generator, CorrectionMode, StopOnError, DeleteWordMode, Difficulty, InputCliOverrides,
    RequirementCliOverrides,
    HitErrorBar, PaceCaret, RequirementError, SettingsLookup, SettingsToml, HeaderMode, TestMetadata,
    TestOutcome, TestRequirements,
};

mod app;
mod error;

use app::model::Model;
use error::TuiError;

fn read_input_file(path: &PathBuf) -> Result<String, TuiError> {
    let input = std::fs::read_to_string(path).map_err(|source| TuiError::ReadFile {
        path: path.clone(),
        source,
    })?;
    let input = input.trim_end().to_owned();
    if input.is_empty() {
        return Err(TuiError::EmptyFile(path.clone()));
    }
    Ok(input)
}

fn read_pipe() -> String {
    let stdin = io::stdin();
    let mut stdin = stdin.lock();

    let mut line = String::new();

    while let Ok(n_bytes) = stdin.read_to_string(&mut line) {
        if n_bytes == 0 {
            break;
        }
    }

    line.trim_end().to_owned()
}

// Once stdin has been drained as the test text, crossterm needs it to be the
// controlling terminal to read keystrokes. On macOS, its fallback of opening
// `/dev/tty` isn't enough: that alias device can't be registered with kqueue
// (EINVAL), so the event reader silently fails to init and every keystroke is
// lost. Re-pointing fd 0 at the real tty device (resolved via stdout/stderr,
// which are still the terminal) avoids the alias and fixes this.
#[cfg(unix)]
fn reconnect_stdin_to_tty() {
    use std::ffi::{CStr, CString};

    unsafe {
        if libc::isatty(libc::STDIN_FILENO) == 1 {
            return;
        }
        for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
            if libc::isatty(fd) != 1 {
                continue;
            }
            let name_ptr = libc::ttyname(fd);
            if name_ptr.is_null() {
                continue;
            }
            let Ok(path) = CStr::from_ptr(name_ptr).to_str() else {
                continue;
            };
            let Ok(c_path) = CString::new(path) else {
                continue;
            };
            let tty_fd = libc::open(c_path.as_ptr(), libc::O_RDWR);
            if tty_fd >= 0 {
                libc::dup2(tty_fd, libc::STDIN_FILENO);
                libc::close(tty_fd);
                return;
            }
        }
    }
}

#[cfg(not(unix))]
fn reconnect_stdin_to_tty() {}

fn config_long_help() -> &'static str {
    Box::leak(
        format!(
            "Load settings from this TOML file.\n\nDefault when --config is omitted: {}",
            default_config_path().display()
        )
        .into_boxed_str(),
    )
}

fn history_long_help() -> &'static str {
    Box::leak(
        format!(
            "Record typing history to this SQLite file.\n\nDefault when --history-path is omitted: {}",
            default_history_path().display()
        )
        .into_boxed_str(),
    )
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Word list (one per line) or verbatim test text. Reads from stdin if omitted.
    file: Option<PathBuf>,

    /// Run a `[[profiles]]` entry from the config instead of a single test, by its id (or full name).
    #[arg(long, value_name = "ID", conflicts_with = "file")]
    profile: Option<String>,

    /// End the profile after this many minutes of typing in this session (after the test that reaches them).
    #[arg(long, value_name = "MINUTES", requires = "profile", value_parser = parse_minutes)]
    timer: Option<f64>,

    /// Load settings from this TOML file.
    #[arg(
        long,
        value_name = "PATH",
        conflicts_with = "no_config",
        help = "Load settings from this TOML file",
        long_help = config_long_help()
    )]
    config: Option<PathBuf>,

    /// Do not read the default config file; use defaults plus CLI flags only.
    #[arg(long, conflicts_with = "config")]
    no_config: bool,

    /// Record typing history to this SQLite file instead of the default location.
    #[arg(
        long,
        value_name = "PATH",
        conflicts_with = "no_history",
        help = "Record typing history to this SQLite file",
        long_help = history_long_help()
    )]
    history_path: Option<PathBuf>,

    /// Do not record typing history for this run.
    #[arg(long, conflicts_with = "history_path")]
    no_history: bool,

    /// Exit with an error if words per minute are below this value.
    #[arg(short = 'w', long)]
    min_wpm: Option<f64>,

    /// Exit with an error if accuracy is below this value (0–100).
    #[arg(short = 'a', long)]
    min_accuracy: Option<f64>,

    /// Exit with an error if consistency is below this value (0–100).
    #[arg(short = 'c', long)]
    min_consistency: Option<f64>,

    /// Input difficulty: normal, expert, or master.
    #[arg(long, value_parser = parse_difficulty)]
    difficulty: Option<Difficulty>,

    /// Automatically delete the current word when you type a mistake in it.
    #[arg(long)]
    delete_word_on_mistake: bool,

    /// Backspace deletes the whole current word instead of a single letter.
    #[arg(long)]
    delete_word_on_backspace: bool,

    /// What delete-word removes: text (back to the last whitespace) or expected (back to the start of the expected word).
    #[arg(long, value_name = "MODE", value_parser = parse_delete_word_mode)]
    delete_word_mode: Option<DeleteWordMode>,

    /// Delete-word also stops at punctuation (typed punctuation in text mode, expected punctuation in expected mode).
    #[arg(long)]
    delete_word_stop_at_punctuation: bool,

    /// Stop on error: letter (a wrong letter isn't entered) or word (the next word waits until the current one is right), or off.
    #[arg(long, value_name = "MODE", value_parser = parse_stop_on_error)]
    stop_on_error: Option<StopOnError>,

    /// How typed text lines up with the test: letter (letter for letter, today's default) or word (space moves to the next word, so a mistake stays in its word).
    #[arg(long, value_name = "MODE", value_parser = parse_correction)]
    correction: Option<CorrectionMode>,

    /// Replace typographic symbols with plain ones (e.g. “ and ” become ", — becomes -).
    #[arg(long)]
    standardize_typography: bool,

    /// Show a pace caret moving at this speed: a wpm number, requirement (the --min-wpm value), or off.
    #[arg(long, value_name = "WPM", value_parser = parse_pace_caret)]
    pace_caret: Option<PaceCaret>,

    /// Show a hit error bar under the text: on (against the pace caret's speed if set, else each previous keystroke), core (always against the previous keystroke), or off.
    #[arg(long, value_name = "MODE", value_parser = parse_hit_error_bar)]
    hit_error_bar: Option<HitErrorBar>,

    /// Parse a `key: value` metadata header at the top of the input: never, auto, or always.
    #[arg(long, value_name = "MODE", value_parser = parse_header_mode, default_value = "auto")]
    header: HeaderMode,

    /// Title shown above the test text and recorded in history. Used when the input header doesn't set it.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,

    /// Language of the test text, recorded in history. Used when the input header doesn't set it.
    /// On macOS, also selects the enabled keyboard layout made for it during the test.
    #[arg(long, value_name = "NAME")]
    language: Option<String>,

    /// Where the test text came from, recorded in history. Used when the input header doesn't set it.
    #[arg(long, value_name = "TEXT")]
    source: Option<String>,

    #[command(subcommand)]
    generate: Option<GeneratorArgs>,
}

fn parse_difficulty(s: &str) -> Result<Difficulty, String> {
    Difficulty::parse(s)
        .ok_or_else(|| format!("unknown difficulty {s:?} (use normal, expert, or master)"))
}

fn parse_correction(s: &str) -> Result<CorrectionMode, String> {
    CorrectionMode::parse(s).ok_or_else(|| format!("unknown correction mode {s:?} (use letter or word)"))
}

fn parse_stop_on_error(s: &str) -> Result<StopOnError, String> {
    StopOnError::parse(s).ok_or_else(|| format!("unknown stop-on-error mode {s:?} (use letter, word, or off)"))
}

fn parse_delete_word_mode(s: &str) -> Result<DeleteWordMode, String> {
    DeleteWordMode::parse(s).ok_or_else(|| format!("unknown delete-word mode {s:?} (use text or expected)"))
}

fn parse_minutes(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(minutes) if minutes > 0.0 && minutes.is_finite() => Ok(minutes),
        _ => Err(format!("invalid number of minutes {s:?}")),
    }
}

fn parse_hit_error_bar(s: &str) -> Result<HitErrorBar, String> {
    HitErrorBar::parse(s).ok_or_else(|| format!("unknown hit error bar mode {s:?} (use on, core, or off)"))
}

fn parse_pace_caret(s: &str) -> Result<PaceCaret, String> {
    PaceCaret::parse(s).ok_or_else(|| format!("invalid pace caret {s:?} (use a wpm number, requirement, or off)"))
}

fn parse_header_mode(s: &str) -> Result<HeaderMode, String> {
    HeaderMode::parse(s).ok_or_else(|| format!("unknown header mode {s:?} (use never, auto, or always)"))
}

#[derive(Subcommand, Debug)]
enum GeneratorArgs {
    Random { words: usize },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        process::exit(err.exit_code());
    }
}

/// The profiles of the config `--config`/`--no-config` point to, for the end of `--help`.
/// Read from the raw arguments since clap needs the help text before it parses them; `None`
/// when there are none or the config can't be read (the error then shows when it is loaded).
fn profiles_help() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--no-config") {
        return None;
    }
    let config = args.iter().enumerate().find_map(|(i, arg)| match arg.strip_prefix("--config=") {
        Some(path) => Some(PathBuf::from(path)),
        None if arg == "--config" => args.get(i + 1).map(PathBuf::from),
        None => None,
    });
    let settings = SettingsToml::load(SettingsLookup {
        config_path: config.as_deref(),
        skip_file: false,
    })
    .ok()?;
    (!settings.profiles.is_empty())
        .then(|| format!("Profiles (--profile ID):\n{}", profiles::list(&settings.profiles)))
}

fn run() -> Result<(), TuiError> {
    let mut command = Args::command();
    if let Some(help) = profiles_help() {
        command = command.after_help(help);
    }
    let cli = Args::from_arg_matches(&command.get_matches()).unwrap_or_else(|e| e.exit());
    if cli.profile.is_some() && cli.generate.is_some() {
        Args::command()
            .error(ErrorKind::ArgumentConflict, "--profile cannot be used with the random subcommand")
            .exit();
    }

    let mut settings = SettingsToml::load(SettingsLookup {
        config_path: cli.config.as_deref(),
        skip_file: cli.no_config,
    })?;
    settings.merge_requirements(&RequirementCliOverrides {
        min_wpm: cli.min_wpm,
        min_accuracy: cli.min_accuracy,
        min_consistency: cli.min_consistency,
    });
    settings.merge_input(&InputCliOverrides {
        difficulty: cli.difficulty,
        delete_word_on_mistake: cli.delete_word_on_mistake,
        delete_word_on_backspace: cli.delete_word_on_backspace,
        delete_word_mode: cli.delete_word_mode,
        delete_word_stop_at_punctuation: cli.delete_word_stop_at_punctuation,
        stop_on_error: cli.stop_on_error,
        correction: cli.correction,
    });
    settings.merge_text(cli.standardize_typography);
    settings.merge_display(cli.pace_caret, cli.hit_error_bar);

    let history_path = cli.history_path.clone().unwrap_or_else(default_history_path);
    let history_enabled = settings.history.enabled && !cli.no_history;
    let mut history = if history_enabled {
        match HistoryStore::open(&history_path) {
            Ok(store) => Some(store),
            Err(e) => {
                eprintln!("warning: history disabled: {e}");
                None
            }
        }
    } else {
        None
    };

    if let Some(name) = cli.profile.as_deref() {
        let config_path = cli.config.clone().unwrap_or_else(default_config_path);
        let config_dir = config_path.parent().unwrap_or(Path::new("."));
        return run_profile(&settings, name, cli.timer, config_dir, &history_path, history.as_mut());
    }

    let mut rng = rand::rng();
    let input = match &cli.file {
        Some(path) => read_input_file(path)?,
        None => {
            let piped = read_pipe();
            reconnect_stdin_to_tty();
            if piped.is_empty() {
                return Err(TuiError::EmptyInput);
            }
            piped
        }
    };

    let (header, input) = logic::split_header(&input, cli.header)?;
    let metadata = header.or(TestMetadata {
        title: cli.title,
        language: cli.language,
        source: cli.source,
    });

    let random_words = cli.generate.as_ref().map(|GeneratorArgs::Random { words }| *words);
    let test = match cli.generate {
        None => input.to_owned(),
        Some(GeneratorArgs::Random { words }) => {
            let set = logic::word_lines(input);
            logic::require_word_list(&set)?;
            generator::random(&mut rng, &set, words)
        }
    };

    let test = if settings.text.standardize_typography {
        logic::standardize_typography(&test)
    } else {
        test
    };

    let options = SessionOptions {
        rules: settings.input_rules(),
        standardize_typography: settings.text.standardize_typography,
        header: cli.header,
        random_words,
        pace_wpm: settings.pace_wpm(),
        hit_reference: settings.hit_reference(),
    };
    let requirements = settings.requirements();
    let ran = run_test(&test, &metadata, &requirements, options, history.as_mut(), None)?;
    match ran.outcome {
        TestOutcome::Done => Ok(ran.check?),
        TestOutcome::Error => Ok(()),
        TestOutcome::Canceled => Err(TuiError::Canceled),
        TestOutcome::Failed => Err(TuiError::DifficultyFailed),
    }
}

/// Runs the `[[profiles]]` entry `name` until its script finishes or a test is canceled.
fn run_profile(
    settings: &SettingsToml,
    name: &str,
    timer: Option<f64>,
    config_dir: &Path,
    history_path: &Path,
    mut history: Option<&mut HistoryStore>,
) -> Result<(), TuiError> {
    let mut profile = profiles::Profile::load(settings, name, config_dir, history_path)?;
    profile.set_timer(timer)?;
    // So the script's own relative paths (io.open, require) agree with exec and read_lines.
    std::env::set_current_dir(profile.cwd()).map_err(|source| TuiError::ReadFile {
        path: profile.cwd().to_owned(),
        source,
    })?;

    let mut result = None;
    loop {
        let test = match profile.next(settings, result.take())? {
            profiles::Step::Finished => {
                if let (true, Some(minutes)) = (profile.timer_reached(), timer) {
                    eprintln!("{} minutes typed, the timer ended \"{}\".", minutes, profile.name());
                }
                return Ok(());
            }
            profiles::Step::Test(test) => test,
        };
        let options = SessionOptions {
            rules: test.settings.input_rules(),
            standardize_typography: test.settings.text.standardize_typography,
            header: HeaderMode::Auto,
            random_words: None,
            pace_wpm: test.settings.pace_wpm(),
            hit_reference: test.settings.hit_reference(),
        };
        let requirements = test.settings.requirements();
        let ran = run_test(
            &test.text,
            &test.metadata,
            &requirements,
            options,
            history.as_deref_mut(),
            Some(profile.id()),
        )?;
        let outcome = match ran.outcome {
            TestOutcome::Done => profiles::Outcome::Done,
            TestOutcome::Failed => profiles::Outcome::Failed,
            TestOutcome::Canceled => return Err(TuiError::Canceled),
            TestOutcome::Error => return Ok(()),
        };
        result = Some(profiles::TestResult::new(ran.model.runner(), outcome, &requirements));
    }
}

/// A test that ran and was recorded: how it ended, and whether it met the requirements.
struct Ran {
    outcome: TestOutcome,
    check: Result<(), RequirementError>,
    model: Model,
}

/// Runs one test, prints its results and records it in history.
fn run_test(
    test: &str,
    metadata: &TestMetadata,
    requirements: &TestRequirements,
    options: SessionOptions,
    history: Option<&mut HistoryStore>,
    profile: Option<&str>,
) -> Result<Ran, TuiError> {
    let started_at = SystemTime::now();
    let mut model = Model::new(
        test,
        options.rules,
        metadata.title.clone(),
        options.pace_wpm,
        options.hit_reference,
    );
    // Switched for the test only: restored before results print, also on cancel or panic.
    let layout = metadata.language.as_deref().and_then(keyboard::switch_for_language);
    let result = panic::catch_unwind(AssertUnwindSafe(|| app::run(&mut model)));
    drop(layout);
    let (outcome, error) = match &result {
        Ok(Ok(outcome)) => (*outcome, None),
        Ok(Err(e)) => (TestOutcome::Error, Some(e.to_string())),
        Err(payload) => (TestOutcome::Error, Some(panic_message(payload.as_ref()))),
    };
    let runner = model.runner();

    let mut check = Ok(());
    if !runner.inputs().is_empty() {
        let metrics = runner.metrics();
        print_result(&metrics);
        if let Some(reference) = options.hit_reference {
            let hits = logic::hits(runner.timestamps(), runner.inputs(), reference);
            if !hits.is_empty() {
                eprintln!("{}\n", app::hit_bar::heatmap_ansi(reference, &hits));
            }
        }

        let check_result = metrics.check(requirements);

        if let Some(store) = history {
            let context = SessionContext {
                client: "tui",
                profile,
                title: metadata.title.as_deref(),
                language: metadata.language.as_deref(),
                source: metadata.source.as_deref(),
                options,
                started_at_ms: started_at
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
            };
            let met_requirements = outcome == TestOutcome::Done && check_result.is_ok();
            match store.record_test(
                &context,
                runner,
                outcome,
                error.as_deref(),
                requirements,
                met_requirements,
            ) {
                Ok(outcome) => {
                    if let Some(e) = outcome.keystrokes_error {
                        print_error("warning: keystrokes not recorded", e);
                    }
                }
                Err(e) => print_error("warning: failed to record history", e),
            }
        }

        if outcome == TestOutcome::Done {
            check = check_result;
        }
    }

    match result {
        Err(payload) => panic::resume_unwind(payload),
        Ok(Err(e)) => Err(e),
        Ok(Ok(outcome)) => Ok(Ran { outcome, check, model }),
    }
}

/// Message of a caught panic, for the history `error` column.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_string())
}

fn print_error<T: Error>(msg: &str, error: T) {
    eprintln!("{msg}: {error}");
    let mut source = error.source();
    while let Some(error) = source {
        eprintln!("{error}");
        source = error.source();
    }
}

fn print_result(metrics: &logic::TestMetrics) {
    eprintln!("wpm: {:.2}", metrics.wpm);
    eprintln!("accuracy: {:.2}%", metrics.accuracy * 100.0);
    eprintln!("consistency: {:.2}%", metrics.consistency);
    eprintln!();
}
