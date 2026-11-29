pub mod display;
pub mod hit_bar;
pub mod model;
pub mod msg;
pub mod update;
pub mod view;

use std::io::{self, stdout};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use ratatui::backend::CrosstermBackend;
use logic::TestOutcome;
use ratatui::Terminal;

use crate::error::TuiError;

use self::model::Model;
use self::msg::Msg;
use self::update::Outcome;
use self::update::update;
use self::view::view;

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

/// Runs the test until it ends, leaving the typed input in `model` on every path.
pub fn run(model: &mut Model) -> Result<TestOutcome, TuiError> {
    let mut guard = TerminalGuard::new()?;

    loop {
        guard.terminal.draw(|frame| view(frame, model, Instant::now()))?;

        // About 30 frames a second, so the pace caret and hit error bar move while you pause.
        if !event::poll(Duration::from_millis(33))? {
            continue;
        }

        let Event::Key(key) = event::read()? else {
            continue;
        };

        match update(model, Msg::Key(key)) {
            Outcome::Continue => {}
            Outcome::Done => return Ok(TestOutcome::Done),
            Outcome::Failed => return Ok(TestOutcome::Failed),
            Outcome::Canceled => return Ok(TestOutcome::Canceled),
        }
    }
}
