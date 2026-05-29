use std::io::{self, stdout};
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use clap::{Parser, Subcommand};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use logic::{
    correct_input_naive, generator, output_text, Input, InputKind, RequirementError,
    TestRequirements, TestRunner, WordListError,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Terminal;
use thiserror::Error;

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

#[derive(Debug, Error)]
enum TuiError {
    #[error("input file is empty: {}", .0.display())]
    EmptyFile(PathBuf),

    #[error("failed to read input file {path}: {source}")]
    ReadFile {
        path: PathBuf,
        source: io::Error,
    },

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

impl From<RequirementError> for TuiError {
    fn from(err: RequirementError) -> Self {
        match err {
            RequirementError::WpmTooLow { actual, required } => {
                TuiError::WpmTooLow { actual, required }
            }
            RequirementError::AccuracyTooLow { actual, required } => {
                TuiError::AccuracyTooLow { actual, required }
            }
            RequirementError::ConsistencyTooLow { actual, required } => {
                TuiError::ConsistencyTooLow { actual, required }
            }
        }
    }
}

impl From<WordListError> for TuiError {
    fn from(_: WordListError) -> Self {
        TuiError::NoWords
    }
}

impl TuiError {
    fn exit_code(&self) -> i32 {
        match self {
            TuiError::EmptyFile(_) | TuiError::ReadFile { .. } | TuiError::NoWords => 2,
            TuiError::Canceled => 130,
            TuiError::WpmTooLow { .. } => 10,
            TuiError::AccuracyTooLow { .. } => 11,
            TuiError::ConsistencyTooLow { .. } => 12,
            TuiError::Io(_) => 1,
        }
    }
}

fn style_for_kind(kind: InputKind) -> Style {
    match kind {
        InputKind::Correct => Style::default(),
        InputKind::Incorrect | InputKind::Additional => {
            Style::default().fg(Color::Red).add_modifier(Modifier::UNDERLINED)
        }
        InputKind::Missed => Style::default().fg(Color::Magenta),
    }
}

fn test_spans(test: &str, inputs: &[Input]) -> Vec<Span<'static>> {
    let (positions, corrections, typed, _) = correct_input_naive(test, inputs);
    let mut spans: Vec<Span<'static>> = output_text(&positions, &corrections, &typed)
        .into_iter()
        .map(|(kind, text)| Span::styled(text.to_owned(), style_for_kind(kind)))
        .collect();

    if typed.len() < test.len() {
        spans.push(Span::styled(
            test[typed.len()..].to_owned(),
            style_for_kind(InputKind::Missed),
        ));
    }

    spans
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalGuard {
    fn new() -> Result<Self, TuiError> {
        enable_raw_mode()?;
        stdout().execute(EnterAlternateScreen)?;
        let terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = stdout().execute(LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

fn run_test(runner: &mut TestRunner) -> Result<(), TuiError> {
    let mut guard = TerminalGuard::new()?;
    let test = runner.expected().to_owned();

    loop {
        guard.terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1)])
                .split(area);

            let paragraph = Paragraph::new(Line::from(test_spans(&test, runner.inputs())))
                .wrap(Wrap { trim: true });
            frame.render_widget(paragraph, chunks[0]);
        })?;

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if is_cancel(&key) {
                    return Err(TuiError::Canceled);
                }

                let mut changed = false;
                match key.code {
                    KeyCode::Backspace => {
                        runner.delete_letter();
                        changed = true;
                    }
                    KeyCode::Char(c) => {
                        runner.character(c);
                        changed = true;
                    }
                    _ => {}
                }

                if changed && runner.is_done() {
                    break;
                }
            }
        }
    }

    Ok(())
}

fn is_cancel(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Esc)
        || matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('c'), KeyModifiers::CONTROL)
        )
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
    let mut runner = TestRunner::new(test);
    run_test(&mut runner)?;

    let metrics = runner.metrics();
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
