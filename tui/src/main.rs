use std::path::PathBuf;
use std::process;

use clap::{Parser, Subcommand};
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

fn config_long_help() -> &'static str {
    Box::leak(
        format!(
            "Load settings from this TOML file.\n\nDefault when --config is omitted: {}",
            default_config_path().display()
        )
        .into_boxed_str(),
    )
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Word list (one per line) or verbatim test text.
    file: PathBuf,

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

    #[command(subcommand)]
    generate: Option<GeneratorArgs>,
}

fn parse_difficulty(s: &str) -> Result<Difficulty, String> {
    Difficulty::parse(s).ok_or_else(|| format!("unknown difficulty {s:?} (use normal, expert, or master)"))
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
    let input = read_input_file(&cli.file)?;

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
    });
    let requirements = settings.requirements();
    let rules = settings.input_rules();

    let test = match cli.generate {
        None => input,
        Some(GeneratorArgs::Random { words }) => {
            let set = logic::word_lines(&input);
            logic::require_word_list(&set)?;
            generator::random(&mut rng, &set, words)
        }
    };

    run_test_with_requirement(&test, &requirements, rules)?;

    Ok(())
}

fn run_test_with_requirement(
    test: &str,
    requirements: &TestRequirements,
    rules: logic::InputRules,
) -> Result<(), TuiError> {
    let model = app::run(Model::new(test, rules))?;
    let metrics = model.runner().metrics();

    print_result(&metrics);
    metrics.check(requirements)?;

    Ok(())
}

fn print_result(metrics: &logic::TestMetrics) {
    eprintln!("wpm: {:.2}", metrics.wpm);
    eprintln!("accuracy: {:.2}%", metrics.accuracy * 100.0);
    eprintln!("consistency: {:.2}%", metrics.consistency);
    eprintln!();
}
