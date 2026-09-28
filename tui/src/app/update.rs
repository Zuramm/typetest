use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use logic::{KeyAction, TypingState, map_backspace, map_key};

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

    let action = match key.code {
        KeyCode::Backspace => map_backspace(model.rules(), &state),
        KeyCode::Char(c) => map_key(model.rules(), &state, c),
        _ => KeyAction::Ignore,
    };

    let changed = match action {
        KeyAction::FailTest => return Outcome::Failed,
        KeyAction::Ignore => false,
        KeyAction::DeleteWord => {
            if let KeyCode::Char(c) = key.code {
                model.runner_mut().character(c);
            }
            model.runner_mut().delete_word();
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

fn is_cancel(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Esc)
        || matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('c'), KeyModifiers::CONTROL)
        )
}
