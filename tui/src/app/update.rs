use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{model::Model, msg::Msg};

pub enum Outcome {
    Continue,
    Done,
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

    let changed = match key.code {
        KeyCode::Backspace => {
            model.runner_mut().delete_letter();
            true
        }
        KeyCode::Char(c) => {
            model.runner_mut().character(c);
            true
        }
        _ => false,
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
