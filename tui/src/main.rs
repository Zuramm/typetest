use std::error::Error;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process;
use std::time::SystemTime;

use clap::{Parser, Subcommand};
use history::{default_history_path, HistoryStore, SessionData};
use logic::{
    default_config_path, generator, Difficulty, InputCliOverrides, RequirementCliOverrides,
    SettingsLookup, SettingsToml, TestRequirements,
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

    line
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
    /// Word list (one per line) or verbatim test text. Reads from stdin if omitted.
    file: Option<PathBuf>,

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

    #[command(subcommand)]
    generate: Option<GeneratorArgs>,
}

fn parse_difficulty(s: &str) -> Result<Difficulty, String> {
    Difficulty::parse(s)
        .ok_or_else(|| format!("unknown difficulty {s:?} (use normal, expert, or master)"))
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

fn run() -> Result<(), TuiError> {
    let cli = Args::parse();

    let mut rng = rand::rng();
    let input = match &cli.file {
        Some(path) => read_input_file(path)?,
        None => {
            let piped = read_pipe();
            if piped.is_empty() {
                return Err(TuiError::EmptyInput);
            }
            piped
        }
    };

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
    });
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

    let test = match cli.generate {
        None => input,
        Some(GeneratorArgs::Random { words }) => {
            let set = logic::word_lines(&input);
            logic::require_word_list(&set)?;
            generator::random(&mut rng, &set, words)
        }
    };

    run_test_with_requirement(&test, &requirements, rules, history.as_mut())?;

    Ok(())
}

fn run_test_with_requirement(
    test: &str,
    requirements: &TestRequirements,
    rules: logic::InputRules,
    history: Option<&mut HistoryStore>,
) -> Result<(), TuiError> {
    let started_at = SystemTime::now();
    let model = app::run(Model::new(test, rules))?;
    let runner = model.runner();
    let metrics = runner.metrics();

    print_result(&metrics);

    let check_result = metrics.check(requirements);

    if let Some(store) = history {
        let (positions, kinds, _, _) = runner.correction();
        let data = SessionData {
            client: "tui",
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
                    print_error("warning: keystrokes not recorded", e);
                }
                if let Some(e) = outcome.corrections_error {
                    print_error("warning: corrections not recorded", e);
                }
            }
            Err(e) => print_error("warning: failed to record history", e),
        }
    }

    check_result?;

    Ok(())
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
