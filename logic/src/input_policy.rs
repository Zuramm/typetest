use serde::{Deserialize, Serialize};

use crate::correction::{
    correct_input_naive, current_word_has_errors, current_word_is_empty, keystroke_kind, word_display,
};
use crate::input::{DeleteWord, Input};
use crate::text::is_whitespace_char;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputRules {
    pub difficulty: Difficulty,
    pub delete_word_on_mistake: bool,
    pub delete_word_on_backspace: bool,
    pub delete_word: DeleteWord,
    pub stop_on_error: StopOnError,
    pub correction: CorrectionMode,
}

/// How typed text is lined up with the test text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CorrectionMode {
    /// Letter for letter: a missing or extra letter shifts everything after it.
    #[default]
    Letter,
    /// Word for word: whitespace ends the word and moves to the next one, so a mistake stays
    /// in its word (skipped letters are missed, extra ones are extra).
    Word,
}

impl CorrectionMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "letter" => Some(Self::Letter),
            "word" => Some(Self::Word),
            _ => None,
        }
    }
}

/// Monkeytype's "stop on error": what a mistake keeps you from doing until it is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StopOnError {
    #[default]
    Off,
    /// A wrong letter isn't entered; only the right one moves on.
    Letter,
    /// The next word can't be started until the current one is right.
    Word,
}

impl StopOnError {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "letter" => Some(Self::Letter),
            "word" => Some(Self::Word),
            _ => None,
        }
    }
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
    DeleteWord,
    /// Record the character as typed, then remove it again: it is a mistake that counts in the
    /// keystroke history, but never shows up in the typed text.
    Reject,
}

pub struct TypingState<'a> {
    pub expected: &'a str,
    pub inputs: &'a [Input],
}

/// What a typed character does. The rules apply in this order: delete word on mistake, then
/// difficulty (failing the test), then stop on error.
pub fn map_key(rules: &InputRules, state: &TypingState, c: char) -> KeyAction {
    if is_word_submit(c) {
        // Whitespace before anything is typed in a word (at the start, or a second space) does
        // nothing, unless the text has whitespace there: it would shift every letter, or skip
        // the whole word.
        if current_word_is_empty(state.expected, state.inputs) {
            let wrong = match rules.correction {
                CorrectionMode::Letter => letter_is_wrong(state.expected, state.inputs, c),
                CorrectionMode::Word => {
                    // A space there always counts as right (it skips to the next word), so ask
                    // whether whitespace actually comes next.
                    let display = word_display(state.expected, state.inputs);
                    !display
                        .graphemes
                        .get(display.cursor)
                        .is_some_and(|(_, g)| crate::text::is_whitespace_grapheme(g))
                }
            };
            if wrong || rules.delete_word_on_mistake {
                return KeyAction::Ignore;
            }
        }
        let word_has_errors = current_word_has_errors(state.expected, state.inputs);
        if rules.delete_word_on_mistake && word_has_errors {
            return KeyAction::DeleteWord;
        }
        if rules.difficulty == Difficulty::Expert && word_has_errors {
            return KeyAction::FailTest;
        }
        match rules.stop_on_error {
            StopOnError::Word if word_has_errors => return KeyAction::Ignore,
            // Whitespace where a letter is expected is a wrong letter too.
            StopOnError::Letter
                if match rules.correction {
                    CorrectionMode::Letter => letter_is_wrong(state.expected, state.inputs, c),
                    CorrectionMode::Word => keystroke_is_mistake(state.expected, state.inputs, c),
                } =>
            {
                return KeyAction::Reject
            }
            _ => {}
        }
    } else {
        let is_mistake = keystroke_is_mistake(state.expected, state.inputs, c);
        if rules.delete_word_on_mistake && is_mistake {
            return KeyAction::DeleteWord;
        }
        if rules.difficulty == Difficulty::Master && is_mistake {
            return KeyAction::FailTest;
        }
        let wrong = match rules.correction {
            CorrectionMode::Letter => letter_is_wrong(state.expected, state.inputs, c),
            CorrectionMode::Word => is_mistake,
        };
        if rules.stop_on_error == StopOnError::Letter && wrong {
            return KeyAction::Reject;
        }
    }
    KeyAction::Accept
}

pub fn map_backspace(rules: &InputRules, _state: &TypingState) -> KeyAction {
    if rules.delete_word_on_backspace {
        KeyAction::DeleteWord
    } else {
        KeyAction::Accept
    }
}

pub fn map_delete_word(_rules: &InputRules, _state: &TypingState) -> KeyAction {
    KeyAction::Accept
}

/// Whitespace that submits/advances a word — same rule as [`crate::correction::correct_input_words`].
fn is_word_submit(c: char) -> bool {
    is_whitespace_char(c)
}

/// Whether `c` isn't the letter at the cursor, position for position as the text is shown
/// (unlike [`keystroke_is_mistake`], where an early space skips the rest of the word).
fn letter_is_wrong(expected: &str, inputs: &[Input], c: char) -> bool {
    let (_, _, typed, _) = correct_input_naive(expected, inputs);
    let cursor = crate::text::grapheme_count(&typed);
    let mut trial = inputs.to_vec();
    trial.push(Input::Character(c));
    let (positions, kinds, _, _) = correct_input_naive(expected, &trial);
    // The verdict for the grapheme the letter landed on (the rest of the text follows as missed).
    let kind = positions.iter().zip(&kinds).rev().find(|(&position, _)| position == cursor);
    matches!(
        kind,
        Some((_, crate::input::InputKind::Incorrect | crate::input::InputKind::Additional))
    )
}

fn keystroke_is_mistake(expected: &str, inputs: &[Input], c: char) -> bool {
    matches!(
        keystroke_kind(expected, inputs, c),
        Some(crate::input::InputKind::Incorrect | crate::input::InputKind::Additional)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::DeleteWordMode;
    use crate::inputs;

    fn state<'a>(expected: &'a str, inputs: &'a [Input]) -> TypingState<'a> {
        TypingState { expected, inputs }
    }

    fn rules_with_difficulty(difficulty: Difficulty) -> InputRules {
        InputRules {
            difficulty,
            ..Default::default()
        }
    }

    #[test]
    fn whitespace_before_a_word_is_ignored_unless_the_text_has_it() {
        for correction in [CorrectionMode::Letter, CorrectionMode::Word] {
            let rules = InputRules {
                correction,
                ..Default::default()
            };
            assert_eq!(map_key(&rules, &state("the fox", &[]), ' '), KeyAction::Ignore, "{correction:?}");
            let after_word = inputs!["the "];
            assert_eq!(map_key(&rules, &state("the fox", &after_word), ' '), KeyAction::Ignore, "{correction:?}");
            // A double space in the text is typed as one.
            assert_eq!(map_key(&rules, &state("the  fox", &after_word), ' '), KeyAction::Accept, "{correction:?}");
            // Ending a word with a space is what spaces are for.
            let in_word = inputs!["th"];
            assert_eq!(map_key(&rules, &state("the fox", &in_word), ' '), KeyAction::Accept, "{correction:?}");
        }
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
        let rules = rules_with_difficulty(Difficulty::Master);
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'x'),
            KeyAction::FailTest
        );
    }

    #[test]
    fn master_accepts_correct_key() {
        let rules = rules_with_difficulty(Difficulty::Master);
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'h'),
            KeyAction::Accept
        );
    }

    #[test]
    fn expert_fails_word_submit_on_wrong_word() {
        let rules = rules_with_difficulty(Difficulty::Expert);
        assert_eq!(
            map_key(&rules, &state("hello", &inputs!["helx"]), ' '),
            KeyAction::FailTest
        );
    }

    #[test]
    fn expert_fails_unicode_whitespace_on_wrong_word() {
        let rules = rules_with_difficulty(Difficulty::Expert);
        assert_eq!(
            map_key(&rules, &state("one\ttwo", &inputs!["onx"]), '\t'),
            KeyAction::FailTest
        );
    }

    #[test]
    fn expert_accepts_word_submit_on_correct_word() {
        let rules = rules_with_difficulty(Difficulty::Expert);
        assert_eq!(
            map_key(&rules, &state("hello world", &inputs!["hello"]), ' '),
            KeyAction::Accept
        );
    }

    #[test]
    fn expert_fails_word_submit_on_incomplete_word() {
        let rules = rules_with_difficulty(Difficulty::Expert);
        assert_eq!(
            map_key(&rules, &state("hello", &inputs!["hel"]), ' '),
            KeyAction::FailTest
        );
    }

    #[test]
    fn delete_word_on_mistake_deletes_word_on_incorrect_key() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..Default::default()
        };
        assert_eq!(
            map_key(&rules, &state("hello", &inputs!["hel"]), 'x'),
            KeyAction::DeleteWord
        );
    }

    #[test]
    fn delete_word_on_mistake_deletes_word_on_incomplete_word_submit() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..Default::default()
        };
        assert_eq!(
            map_key(&rules, &state("hello world", &inputs!["hel"]), ' '),
            KeyAction::DeleteWord
        );
    }

    #[test]
    fn delete_word_on_mistake_ignores_word_submit_on_empty_word() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..Default::default()
        };
        assert_eq!(
            map_key(&rules, &state("hello world", &[]), ' '),
            KeyAction::Ignore
        );
    }

    #[test]
    fn delete_word_on_mistake_ignores_word_submit_after_own_auto_delete() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..Default::default()
        };
        let mut inputs = inputs!["hello x"];
        assert_eq!(
            map_key(&rules, &state("hello world", &inputs), 'x'),
            KeyAction::DeleteWord
        );
        // Mirrors what the cli/tui call sites do on `KeyAction::DeleteWord`.
        inputs.push(Input::Character('x'));
        inputs.push(Input::DeleteWord(rules.delete_word));
        assert_eq!(
            map_key(&rules, &state("hello world", &inputs), ' '),
            KeyAction::Ignore
        );
    }

    #[test]
    fn delete_word_on_mistake_keeps_word_before_wrong_punctuation() {
        for mode in [DeleteWordMode::Text, DeleteWordMode::Expected] {
            let rules = InputRules {
                delete_word_on_mistake: true,
                delete_word: DeleteWord {
                    mode,
                    stop_at_punctuation: true,
                },
                ..Default::default()
            };
            let mut inputs = inputs!["hello"];
            assert_eq!(
                map_key(&rules, &state("hello, world", &inputs), '.'),
                KeyAction::DeleteWord
            );
            // Mirrors what the cli/tui call sites do on `KeyAction::DeleteWord`.
            inputs.push(Input::Character('.'));
            inputs.push(Input::DeleteWord(rules.delete_word));
            assert_eq!(
                map_key(&rules, &state("hello, world", &inputs), ','),
                KeyAction::Accept,
                "{mode:?}"
            );
            inputs.push(Input::Character(','));
            assert_eq!(
                map_key(&rules, &state("hello, world", &inputs), ' '),
                KeyAction::Accept,
                "{mode:?}"
            );
        }
    }

    #[test]
    fn delete_word_on_mistake_accepts_correct_key() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..Default::default()
        };
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'h'),
            KeyAction::Accept
        );
    }

    #[test]
    fn delete_word_on_mistake_takes_priority_over_master_fail() {
        let rules = InputRules {
            difficulty: Difficulty::Master,
            delete_word_on_mistake: true,
            ..Default::default()
        };
        assert_eq!(
            map_key(&rules, &state("hello", &[]), 'x'),
            KeyAction::DeleteWord
        );
    }

    #[test]
    fn backspace_deletes_letter_by_default() {
        let rules = InputRules::default();
        assert_eq!(
            map_backspace(&rules, &state("hello", &inputs!["hel"])),
            KeyAction::Accept
        );
    }

    #[test]
    fn delete_word_on_backspace_deletes_word() {
        let rules = InputRules {
            delete_word_on_backspace: true,
            ..Default::default()
        };
        assert_eq!(
            map_backspace(&rules, &state("hello", &inputs!["hel"])),
            KeyAction::DeleteWord
        );
    }

    #[test]
    fn parse_difficulty() {
        assert_eq!(Difficulty::parse("Master"), Some(Difficulty::Master));
        assert_eq!(Difficulty::parse("nope"), None);
    }
}
