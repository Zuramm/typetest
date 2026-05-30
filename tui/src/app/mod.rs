pub mod display;
pub mod model;
pub mod msg;
pub mod update;
pub mod view;

use std::io::{self, stdout};
use std::time::Duration;

use crossterm::event::{self, Event};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use ratatui::backend::CrosstermBackend;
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

pub fn run(model: Model) -> Result<Model, TuiError> {
    let mut guard = TerminalGuard::new()?;
    let mut model = model;

    loop {
        guard.terminal.draw(|frame| view(frame, &model))?;

        if !event::poll(Duration::from_millis(50))? {
            continue;
        }

        let Event::Key(key) = event::read()? else {
            continue;
        };

        match update(&mut model, Msg::Key(key)) {
            Outcome::Continue => {}
            Outcome::Done => return Ok(model),
            Outcome::Failed => return Err(TuiError::DifficultyFailed),
            Outcome::Canceled => return Err(TuiError::Canceled),
        }
    }
}
