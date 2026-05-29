use std::path::PathBuf;
use std::process;

use clap::{Parser, Subcommand};
use logic::{generator, TestRequirements};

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

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Word list (one per line) or verbatim test text.
    file: PathBuf,

    /// Exit with an error if words per minute are below this value.
    #[arg(short = 'w', long)]
    min_wpm: Option<f64>,

    /// Exit with an error if accuracy is below this value (0–100).
    #[arg(short = 'a', long)]
    min_accuracy: Option<f64>,

    /// Exit with an error if consistency is below this value (0–100).
    #[arg(short = 'c', long)]
    min_consistency: Option<f64>,

    #[command(subcommand)]
    generate: Option<GeneratorArgs>,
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

    let requirements = TestRequirements {
        min_wpm: cli.min_wpm.unwrap_or(0.),
        min_accuracy: cli.min_accuracy.unwrap_or(0.),
        min_consistency: cli.min_consistency.unwrap_or(0.),
    };

    let test = match cli.generate {
        None => input,
        Some(GeneratorArgs::Random { words }) => {
            let set = logic::word_lines(&input);
            logic::require_word_list(&set)?;
            generator::random(&mut rng, &set, words)
        }
    };

    run_test_with_requirement(&test, &requirements)?;

    Ok(())
}

fn run_test_with_requirement(test: &str, requirements: &TestRequirements) -> Result<(), TuiError> {
    let model = app::run(Model::new(test))?;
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
