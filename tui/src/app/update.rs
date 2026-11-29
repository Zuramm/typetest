use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use logic::{Keystroke, Step};

use super::{model::Model, msg::Msg};

pub enum Outcome {
    Continue,
    Done,
    Failed,
    Canceled,
}

pub fn update(model: &mut Model, msg: Msg) -> Outcome {
    match msg {
        Msg::Key(key) => handle_key(model, key),
    }
}

fn handle_key(model: &mut Model, key: KeyEvent) -> Outcome {
    if is_cancel(&key) {
        return Outcome::Canceled;
    }

    let Some(keystroke) = keystroke(&key) else {
        return Outcome::Continue;
    };

    match model.session_mut().key(keystroke) {
        Step::Unchanged | Step::Changed => Outcome::Continue,
        Step::Done => Outcome::Done,
        Step::Failed => Outcome::Failed,
    }
}

fn keystroke(key: &KeyEvent) -> Option<Keystroke> {
    if is_delete_word(key) {
        return Some(Keystroke::DeleteWord);
    }
    match key.code {
        KeyCode::Backspace => Some(Keystroke::Backspace),
        KeyCode::Char(c) => Some(Keystroke::Char(c)),
        _ => None,
    }
}

/// Ctrl-W, or Alt/Ctrl-Backspace (terminals differ in what they report).
fn is_delete_word(key: &KeyEvent) -> bool {
    match key.code {
        KeyCode::Char('w') => key.modifiers.contains(KeyModifiers::CONTROL),
        KeyCode::Backspace => key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL),
        _ => false,
    }
}

fn is_cancel(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Esc)
        || matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('c'), KeyModifiers::CONTROL)
        )
}
