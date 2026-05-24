use std::io::{self, Read, Write};
use std::process;
use std::time::Instant;

use clap::{Parser, Subcommand};
use console::{Style, Term};
use itertools::Itertools;
use thiserror::Error;
use logic::{
    consistency_by_second, correct_input_naive, generator, output_text,
    wpm_from_timestamps, Input, InputErrorCounts, InputKind,
};

fn read_pipe() -> String {
    let stdin = io::stdin();
    let mut stdin = stdin.lock(); // locking is optional

    let mut line = String::new();

// Could also `match` on the `Result` if you wanted to handle `Err`
    while let Ok(n_bytes) = stdin.read_to_string(&mut line) {
        if n_bytes == 0 {
            break;
        }
    }

    line
}

#[derive(Default)]
struct TestResult {
    timestamps: Vec<Instant>,
    inputs: Vec<Input>,
}

impl TestResult {
    fn character(&mut self, c: char) {
        self.timestamps.push(Instant::now());
        self.inputs.push(Input::Character(c));
    }

    fn delete_letter(&mut self) {
        self.timestamps.push(Instant::now());
        self.inputs.push(Input::DeleteLetter);
    }

    fn wpm(&self) -> f64 {
        wpm_from_timestamps(&self.timestamps)
    }

    fn accuracy(&self, expected: &str) -> f64 {
        let (_, kinds, _, _) = correct_input_naive(expected, &self.inputs);
        let counts = InputErrorCounts::from(kinds.as_slice());
        counts.accuracy()
    }

    fn consistency(&self) -> f64 {
        consistency_by_second(&self.timestamps)
    }
}

const SAVE_CURSOR: &str = "\x1b7";
const RESTORE_CURSOR: &str = "\x1b8";
const CLEAR_TO_EOL: &str = "\x1b[K";

#[derive(Debug, Error)]
enum CliError {
    #[error("no input — pipe text into typetest on stdin")]
    EmptyInput,

    #[error("no words in input — provide at least two non-empty lines")]
    NoWords,

    #[error("test canceled")]
    Canceled,

    #[error("wpm too low: {actual:.1} (need at least {required:.1})")]
    WpmTooLow { actual: f64, required: f64 },

    #[error("accuracy too low: {actual:.1}% (need at least {required:.1}%)")]
    AccuracyTooLow { actual: f64, required: f64 },

    #[error("consistency too low: {actual:.1}% (need at least {required:.1}%)")]
    ConsistencyTooLow { actual: f64, required: f64 },

    #[error("terminal error: {0}")]
    Io(#[from] io::Error),
}

impl CliError {
    fn exit_code(&self) -> i32 {
        match self {
            CliError::EmptyInput => 2,
            CliError::NoWords => 2,
            CliError::Canceled => 130,
            CliError::WpmTooLow { .. } => 10,
            CliError::AccuracyTooLow { .. } => 11,
            CliError::ConsistencyTooLow { .. } => 12,
            CliError::Io(_) => 1,
        }
    }
}

fn run_test(test: &str) -> Result<TestResult, CliError> {
    let test_style = Style::new().magenta();
    let correct_style = Style::new();
    let incorrect_style = Style::new().red().underlined();

    let mut term = Term::stdout();
    write!(term, "{SAVE_CURSOR}")?;
    write!(term, "{}", test_style.apply_to(test))?;
    write!(term, "{RESTORE_CURSOR}")?;
    write!(term, "{SAVE_CURSOR}")?;

    let mut result = TestResult::default();

    loop {
        let mut result_changed = false;
        match term.read_key()? {
            console::Key::Escape | console::Key::CtrlC => {
                return Err(CliError::Canceled);
            }
            console::Key::Backspace => {
                result.delete_letter();
                result_changed = true;
            }
            console::Key::Char(c) => {
                result.character(c);
                result_changed = true;
            }
            _ => {}
        }
        if result_changed {
            let (positions, corrections, typed, is_done) =
                correct_input_naive(test, &result.inputs);
            write!(term, "{RESTORE_CURSOR}")?;
            write!(term, "{SAVE_CURSOR}")?;
            write!(term, "{}", test_style.apply_to(test))?;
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
            if typed.len() > test.len() {
                write!(term, "{CLEAR_TO_EOL}")?;
            }
            if is_done {
                break;
            }
        }
    }

    write!(term, "\n\n")?;

    Ok(result)
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Only proceed to the next test if the words per minute are at least the provided amount.
    #[arg(short = 'w', long)]
    min_wpm: Option<f64>,

    /// Only proceed to the next test if the accuracy is at least the provided amount.
    /// Values go from 0 to 100.
    #[arg(short = 'a', long)]
    min_accuracy: Option<f64>,

    /// Only proceed to the next test if the consistency is at least the provided amount.
    /// Values go from 0 to 100.
    #[arg(short = 'c', long)]
    min_consistency: Option<f64>,

    #[command(subcommand)]
    generate: Option<GeneratorArgs>,
}

#[derive(Subcommand, Debug)]
enum GeneratorArgs {
    Random {
        words: usize,
    },
    Permutation {
        #[arg(short, long)]
        combination: usize,
        #[arg(short, long)]
        repetition: usize,
    },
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

    let min_wpm = cli.min_wpm.unwrap_or(0.);
    let min_accuracy = cli.min_accuracy.unwrap_or(0.);
    let min_consistency = cli.min_consistency.unwrap_or(0.);

    match cli.generate {
        None => {
            if input.is_empty() {
                return Err(CliError::EmptyInput);
            }

            let mut all_results = Vec::<(TestResult, String)>::new();
            run_test_with_requirement(
                &input,
                min_wpm,
                min_accuracy,
                min_consistency,
                &mut all_results,
            )?;
            print_final_result(all_results);
        }
        Some(GeneratorArgs::Random { words }) => {
            let set = input
                .split('\n')
                .filter(|line| !line.is_empty())
                .collect_vec();

            if set.len() <= 1 {
                return Err(CliError::NoWords);
            }

            let mut all_results = Vec::<(TestResult, String)>::new();
            let test = generator::random(&mut rng, &set, words);

            run_test_with_requirement(
                &test,
                min_wpm,
                min_accuracy,
                min_consistency,
                &mut all_results,
            )?;

            print_final_result(all_results);
        }
        Some(GeneratorArgs::Permutation {
            combination,
            repetition,
        }) => {
            let set = input
                .split('\n')
                .filter(|line| !line.is_empty())
                .collect_vec();

            if set.len() <= 1 {
                return Err(CliError::NoWords);
            }

            let mut all_results = Vec::<(TestResult, String)>::new();
            let permutations = generator::permutate(&mut rng, set.clone(), combination, repetition);
            let len = permutations.len();
            for (i, test) in permutations.iter().enumerate() {
                println!("{} / {}", i + 1, len);
                run_test_with_requirement(
                    test,
                    min_wpm,
                    min_accuracy,
                    min_consistency,
                    &mut all_results,
                )?;
            }

            print_final_result(all_results);
        }
    }

    Ok(())
}

fn run_test_with_requirement(
    test: &str,
    min_wpm: f64,
    min_accuracy: f64,
    min_consistency: f64,
    all_results: &mut Vec<(TestResult, String)>,
) -> Result<(), CliError> {
    let result = run_test(test)?;
    print_result(&result, test);

    let wpm = result.wpm();
    if wpm < min_wpm {
        return Err(CliError::WpmTooLow {
            actual: wpm,
            required: min_wpm,
        });
    }

    let accuracy = result.accuracy(test) * 100.0;
    if accuracy < min_accuracy {
        return Err(CliError::AccuracyTooLow {
            actual: accuracy,
            required: min_accuracy,
        });
    }

    let consistency = kogasa(result.consistency());
    if consistency < min_consistency {
        return Err(CliError::ConsistencyTooLow {
            actual: consistency,
            required: min_consistency,
        });
    }

    all_results.push((result, test.to_string()));
    Ok(())
}

fn kogasa(value: f64) -> f64 {
    100.0 * (1.0 - (value + value.powi(3) / 3.0 + value.powi(5) / 5.0).tanh())
}

fn print_final_result(all_results: Vec<(TestResult, String)>) {
    println!("total tests: {}", all_results.len());
    println!(
        "average wpm: {:.2}",
        all_results
            .iter()
            .map(|(result, _)| result.wpm())
            .sum::<f64>()
            / all_results.len() as f64
    );
    println!(
        "average accuracy: {:.2}%",
        all_results
            .iter()
            .map(|(result, test)| result.accuracy(test))
            .sum::<f64>()
            * 100.0
            / all_results.len() as f64
    );
    println!(
        "average consistency: {:.2}%",
        all_results
            .iter()
            .map(|(result, _)| kogasa(result.consistency()))
            .sum::<f64>()
            / all_results.len() as f64
    );
}

fn print_result(result: &TestResult, expected: &str) {
    eprintln!("wpm: {:.2}", result.wpm());
    eprintln!("accuracy: {:.2}%", result.accuracy(expected) * 100.0);
    eprintln!("consistency: {:.2}%", kogasa(result.consistency()));
    eprintln!();
}
