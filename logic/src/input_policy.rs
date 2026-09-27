use serde::{Deserialize, Serialize};

use crate::correction::{current_word_has_errors, keystroke_kind};
use crate::input::Input;
use crate::text::is_whitespace_char;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputRules {
    pub difficulty: Difficulty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    #[default]
    Normal,
    Expert,
    Master,
}

impl Difficulty {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "normal" => Some(Self::Normal),
            "expert" => Some(Self::Expert),
            "master" => Some(Self::Master),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Accept,
    Ignore,
    FailTest,
}

pub struct TypingState<'a> {
    pub expected: &'a str,
    pub inputs: &'a [Input],
}

pub fn map_key(rules: &InputRules, state: &TypingState, c: char) -> KeyAction {
    if is_word_submit(c) {
        if rules.difficulty == Difficulty::Expert && current_word_has_errors(state.expected, state.inputs) {
            return KeyAction::FailTest;
        }
    } else if rules.difficulty == Difficulty::Master && keystroke_fails_master(state.expected, state.inputs, c) {
        return KeyAction::FailTest;
    }
    KeyAction::Accept
}

pub fn map_backspace(_rules: &InputRules, _state: &TypingState) -> KeyAction {
    KeyAction::Accept
}

pub fn map_delete_word(_rules: &InputRules, _state: &TypingState) -> KeyAction {
    KeyAction::Accept
}

/// Whitespace that submits/advances a word — same rule as [`crate::correction::correct_input_words`].
fn is_word_submit(c: char) -> bool {
    is_whitespace_char(c)
}

fn keystroke_fails_master(expected: &str, inputs: &[Input], c: char) -> bool {
    matches!(
        keystroke_kind(expected, inputs, c),
        Some(crate::input::InputKind::Incorrect | crate::input::InputKind::Additional)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs;

    fn state<'a>(expected: &'a str, inputs: &'a [Input]) -> TypingState<'a> {
        TypingState { expected, inputs }
    }

    #[test]
    fn normal_accepts_incorrect_key() {
        let rules = InputRules::default();
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'x'),
            KeyAction::Accept
        );
    }

    #[test]
    fn master_fails_incorrect_key() {
        let rules = InputRules {
            difficulty: Difficulty::Master,
        };
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'x'),
            KeyAction::FailTest
        );
    }

    #[test]
    fn master_accepts_correct_key() {
        let rules = InputRules {
            difficulty: Difficulty::Master,
        };
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'h'),
            KeyAction::Accept
        );
    }

    #[test]
    fn expert_fails_word_submit_on_wrong_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
        };
        assert_eq!(
            map_key(&rules, &state("hello", &inputs!["helx"]), ' '),
            KeyAction::FailTest
        );
    }

    #[test]
    fn expert_fails_unicode_whitespace_on_wrong_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
        };
        assert_eq!(
            map_key(&rules, &state("one\ttwo", &inputs!["onx"]), '\t'),
            KeyAction::FailTest
        );
    }

    #[test]
    fn expert_accepts_word_submit_on_correct_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
        };
        assert_eq!(
            map_key(&rules, &state("hello world", &inputs!["hello"]), ' '),
            KeyAction::Accept
        );
    }

    #[test]
    fn expert_fails_word_submit_on_incomplete_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
        };
        assert_eq!(
            map_key(&rules, &state("hello", &inputs!["hel"]), ' '),
            KeyAction::FailTest
        );
    }

    #[test]
    fn parse_difficulty() {
        assert_eq!(Difficulty::parse("Master"), Some(Difficulty::Master));
        assert_eq!(Difficulty::parse("nope"), None);
    }
}
