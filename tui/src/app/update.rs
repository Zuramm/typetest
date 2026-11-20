use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use logic::{KeyAction, TypingState, map_backspace, map_delete_word, map_key};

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

    let state = TypingState {
        expected: model.runner().expected(),
        inputs: model.runner().inputs(),
    };

    let rule = model.rules().delete_word;

    let action = if is_delete_word(&key) {
        match map_delete_word(model.rules(), &state) {
            KeyAction::Accept => KeyAction::DeleteWord,
            KeyAction::DeleteWord => KeyAction::Ignore,
            other => other,
        }
    } else {
        match key.code {
            KeyCode::Backspace => map_backspace(model.rules(), &state),
            KeyCode::Char(c) => map_key(model.rules(), &state, c),
            _ => KeyAction::Ignore,
        }
    };

    let changed = match action {
        KeyAction::FailTest => return Outcome::Failed,
        KeyAction::Ignore => false,
        KeyAction::DeleteWord => {
            match key.code {
                KeyCode::Char(c) if !is_delete_word(&key) => model.runner_mut().character(c),
                _ => {}
            }
            model.runner_mut().delete_word(rule);
            true
        }
        KeyAction::Accept => match key.code {
            KeyCode::Backspace => {
                model.runner_mut().delete_letter();
                true
            }
            KeyCode::Char(c) => {
                model.runner_mut().character(c);
                true
            }
            _ => false,
        },
    };

    if changed && model.runner().is_done() {
        Outcome::Done
    } else {
        Outcome::Continue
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
