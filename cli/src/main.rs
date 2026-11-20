use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process;
use std::time::SystemTime;

use clap::{Parser, Subcommand};
use console::{Style, Term};
use history::{default_history_path, HistoryStore, SessionData};
use logic::{
    correct_input_naive, default_config_path, generator, map_backspace, map_delete_word, map_key,
    output_text, DeleteWordMode, Difficulty, HeaderError, InputCliOverrides, InputKind, InputRules, KeyAction,
    RequirementCliOverrides, RequirementError, SettingsError, SettingsLookup, SettingsToml,
    HeaderMode, TestMetadata, TestRequirements, TestRunner, TypingState, WordListError,
};
use thiserror::Error;

fn read_pipe() -> String {
    let stdin = io::stdin();
    let mut stdin = stdin.lock();

    let mut line = String::new();

    while let Ok(n_bytes) = stdin.read_to_string(&mut line) {
        if n_bytes == 0 {
            break;
        }
    }

    line
}

const SAVE_CURSOR: &str = "\x1b7";
const RESTORE_CURSOR: &str = "\x1b8";

#[derive(Debug, Error)]
enum CliError {
    #[error("no input — pipe text into typetest on stdin")]
    EmptyInput,

    #[error("no words in input — provide at least two non-empty lines")]
    NoWords,

    #[error("test canceled")]
    Canceled,

    #[error("test failed (difficulty rules)")]
    DifficultyFailed,

    #[error("wpm too low: {actual:.1} (need at least {required:.1})")]
    WpmTooLow { actual: f64, required: f64 },

    #[error("accuracy too low: {actual:.1}% (need at least {required:.1}%)")]
    AccuracyTooLow { actual: f64, required: f64 },

    #[error("consistency too low: {actual:.1}% (need at least {required:.1}%)")]
    ConsistencyTooLow { actual: f64, required: f64 },

    #[error("terminal error: {0}")]
    Io(#[from] io::Error),

    #[error(transparent)]
    Settings(#[from] SettingsError),

    #[error(transparent)]
    Header(#[from] HeaderError),
}

impl From<RequirementError> for CliError {
    fn from(err: RequirementError) -> Self {
        match err {
            RequirementError::WpmTooLow { actual, required } => {
                CliError::WpmTooLow { actual, required }
            }
            RequirementError::AccuracyTooLow { actual, required } => {
                CliError::AccuracyTooLow { actual, required }
            }
            RequirementError::ConsistencyTooLow { actual, required } => {
                CliError::ConsistencyTooLow { actual, required }
            }
        }
    }
}

impl From<WordListError> for CliError {
    fn from(_: WordListError) -> Self {
        CliError::NoWords
    }
}

impl CliError {
    fn exit_code(&self) -> i32 {
        match self {
            CliError::EmptyInput => 2,
            CliError::NoWords => 2,
            CliError::Canceled => 130,
            CliError::DifficultyFailed => 13,
            CliError::WpmTooLow { .. } => 10,
            CliError::AccuracyTooLow { .. } => 11,
            CliError::ConsistencyTooLow { .. } => 12,
            CliError::Io(_) => 1,
            CliError::Settings(_) => 2,
            CliError::Header(_) => 2,
        }
    }
}

fn run_test(runner: &mut TestRunner, rules: &InputRules) -> Result<(), CliError> {
    let test = runner.expected().to_owned();
    let test_style = Style::new().magenta();
    let correct_style = Style::new();
    let incorrect_style = Style::new().red().underlined();

    let mut term = Term::stdout();
    write!(term, "{SAVE_CURSOR}")?;
    write!(term, "{}", test_style.apply_to(&test))?;
    write!(term, "{RESTORE_CURSOR}")?;
    write!(term, "{SAVE_CURSOR}")?;

    loop {
        let mut result_changed = false;
        let state = TypingState {
            expected: &test,
            inputs: runner.inputs(),
        };

        match term.read_key()? {
            console::Key::Escape | console::Key::CtrlC => {
                return Err(CliError::Canceled);
            }
            console::Key::Backspace => match map_backspace(rules, &state) {
                KeyAction::FailTest => return Err(CliError::DifficultyFailed),
                KeyAction::Ignore => {}
                KeyAction::DeleteWord => {
                    runner.delete_word(rules.delete_word);
                    result_changed = true;
                }
                KeyAction::Accept => {
                    runner.delete_letter();
                    result_changed = true;
                }
            },
            console::Key::Char('\u{17}') => match map_delete_word(rules, &state) {
                KeyAction::FailTest => return Err(CliError::DifficultyFailed),
                KeyAction::Ignore | KeyAction::DeleteWord => {}
                KeyAction::Accept => {
                    runner.delete_word(rules.delete_word);
                    result_changed = true;
                }
            },
            console::Key::Char(c) => match map_key(rules, &state, c) {
                KeyAction::FailTest => return Err(CliError::DifficultyFailed),
                KeyAction::Ignore => {}
                KeyAction::DeleteWord => {
                    runner.character(c);
                    runner.delete_word(rules.delete_word);
                    result_changed = true;
                }
                KeyAction::Accept => {
                    runner.character(c);
                    result_changed = true;
                }
            },
            _ => {}
        }
        if result_changed {
            let (positions, corrections, typed, _) = correct_input_naive(&test, runner.inputs());
            write!(term, "{RESTORE_CURSOR}")?;
            write!(term, "{SAVE_CURSOR}")?;
            write!(term, "{}", test_style.apply_to(&test))?;
            write!(term, "{RESTORE_CURSOR}")?;
            write!(term, "{SAVE_CURSOR}")?;
            for (kind, text) in output_text(&positions, &corrections, &typed) {
                let style = match kind {
                    InputKind::Correct => &correct_style,
                    InputKind::Incorrect => &incorrect_style,
                    InputKind::Additional => &incorrect_style,
                    InputKind::Missed => &test_style,
                };
                write!(term, "{}", style.apply_to(text))?;
            }
            if runner.is_done() {
                break;
            }
        }
    }

    write!(term, "{RESTORE_CURSOR}")?;
    let (positions, corrections, typed, _) = correct_input_naive(&test, runner.inputs());
    for (kind, text) in output_text(&positions, &corrections, &typed) {
        let style = match kind {
            InputKind::Correct => &correct_style,
            InputKind::Incorrect => &incorrect_style,
            InputKind::Additional => &incorrect_style,
            InputKind::Missed => &test_style,
        };
        write!(term, "{}", style.apply_to(text))?;
    }

    write!(term, "\n\n")?;

    Ok(())
}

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

    /// Replace typographic symbols with plain ones (e.g. “ and ” become ", — becomes -).
    #[arg(long)]
    standardize_typography: bool,

    /// Parse a `key: value` metadata header at the top of the input: never, auto, or always.
    #[arg(long, value_name = "MODE", value_parser = parse_header_mode, default_value = "auto")]
    header: HeaderMode,

    /// Language of the test text, recorded in history. Used when the input header doesn't set it.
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

fn parse_delete_word_mode(s: &str) -> Result<DeleteWordMode, String> {
    DeleteWordMode::parse(s).ok_or_else(|| format!("unknown delete-word mode {s:?} (use text or expected)"))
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
        let style = Style::new().red().bold();
        eprintln!("{}", style.apply_to(format!("error: {err}")));
        process::exit(err.exit_code());
    }
}

fn run() -> Result<(), CliError> {
    let cli = Args::parse();

    let mut rng = rand::rng();
    let input = read_pipe();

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
    });
    settings.merge_text(cli.standardize_typography);
    let requirements = settings.requirements();
    let rules = settings.input_rules();

    let history_enabled = settings.history.enabled && !cli.no_history;
    let mut history = if history_enabled {
        let path = cli
            .history_path
            .clone()
            .unwrap_or_else(default_history_path);
        match HistoryStore::open(&path) {
            Ok(store) => Some(store),
            Err(e) => {
                eprintln!("warning: history disabled: {e}");
                None
            }
        }
    } else {
        None
    };

    let (header, input) = logic::split_header(&input, cli.header)?;
    let metadata = header.or(TestMetadata {
        language: cli.language,
        source: cli.source,
    });

    let test = match cli.generate {
        None => {
            if input.is_empty() {
                return Err(CliError::EmptyInput);
            }
            input.trim_end().into()
        }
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

    run_test_with_requirement(&test, &metadata, &requirements, rules, history.as_mut())?;

    Ok(())
}

fn run_test_with_requirement(
    test: &str,
    metadata: &TestMetadata,
    requirements: &TestRequirements,
    rules: InputRules,
    history: Option<&mut HistoryStore>,
) -> Result<(), CliError> {
    let started_at = SystemTime::now();
    let mut runner = TestRunner::new(test);
    run_test(&mut runner, &rules)?;

    let metrics = runner.metrics();
    print_result(&metrics);

    let check_result = metrics.check(requirements);

    if let Some(store) = history {
        let (positions, kinds, _, _) = runner.correction();
        let data = SessionData {
            client: "cli",
            language: metadata.language.as_deref(),
            source: metadata.source.as_deref(),
            difficulty: rules.difficulty,
            expected: runner.expected(),
            completed: runner.is_done(),
            metrics: &metrics,
            requirements,
            met_requirements: check_result.is_ok(),
            started_at_ms: started_at
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            timestamps: runner.timestamps(),
            inputs: runner.inputs(),
            positions: &positions,
            kinds: &kinds,
        };
        match store.record_session(&data) {
            Ok(outcome) => {
                if let Some(e) = outcome.keystrokes_error {
                    eprintln!("warning: keystrokes not recorded: {e}");
                }
            }
            Err(e) => eprintln!("warning: failed to record history: {e}"),
        }
    }

    check_result?;

    Ok(())
}

fn print_result(metrics: &logic::TestMetrics) {
    eprintln!("wpm: {:.2}", metrics.wpm);
    eprintln!("accuracy: {:.2}%", metrics.accuracy * 100.0);
    eprintln!("consistency: {:.2}%", metrics.consistency);
    eprintln!();
}
