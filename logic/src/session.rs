use crate::correction::{current_word_has_errors, current_word_is_empty, word_display};
use crate::input_policy::{
    map_backspace, map_delete_word, map_key, CorrectionMode, InputRules, KeyAction, TypingState,
};
use crate::input::Input;
use crate::runner::TestRunner;
use crate::text::{grapheme_count, is_whitespace_char};
use std::time::Instant;

/// A keystroke after the frontend has mapped its own key events. Canceling is left to the
/// frontend, since it ends the test without touching the typed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keystroke {
    Char(char),
    Backspace,
    DeleteWord,
}

/// What a keystroke did to the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The keystroke was ignored; nothing to redraw.
    Unchanged,
    /// The typed input changed.
    Changed,
    /// The typed input changed and the whole text is now typed.
    Done,
    /// A difficulty rule ended the test.
    Failed,
}

/// A running test: [`TestRunner`] plus the [`InputRules`] that decide what each keystroke does.
/// This is the layer shared by every frontend; the runner itself stays policy-free.
pub struct TypingSession {
    runner: TestRunner,
    rules: InputRules,
}

impl TypingSession {
    pub fn new(expected: impl Into<String>, rules: InputRules) -> Self {
        Self {
            runner: TestRunner::with_correction(expected, rules.correction),
            rules,
        }
    }

    pub fn runner(&self) -> &TestRunner {
        &self.runner
    }

    pub fn rules(&self) -> &InputRules {
        &self.rules
    }

    pub fn key(&mut self, key: Keystroke) -> Step {
        self.key_at(key, Instant::now())
    }

    /// [`Self::key`] for a key pressed at `at`, e.g. the time the system gave the key event:
    /// frontends handle keys in step with the display, so the time they get to one is late by
    /// up to a frame and keystroke gaps would come out in whole frames.
    pub fn key_at(&mut self, key: Keystroke, at: Instant) -> Step {
        let state = TypingState {
            expected: self.runner.expected(),
            inputs: self.runner.inputs(),
        };
        let action = match key {
            Keystroke::Char(c) => map_key(&self.rules, &state, c),
            Keystroke::Backspace => map_backspace(&self.rules, &state),
            Keystroke::DeleteWord => map_delete_word(&self.rules, &state),
        };
        let delete_word = self.rules.delete_word;

        // The text is typed to its end (or past it) but its last word is wrong (see below):
        // whitespace commits it as it is and ends the test, without recording a keystroke past
        // the end of the text. Difficulty rules still apply, so in expert mode committing a
        // wrong word fails.
        if let (KeyAction::Accept, Keystroke::Char(c)) = (action, key) {
            if is_whitespace_char(c) && self.typed_to_end() {
                return Step::Done;
            }
        }

        match (action, key) {
            (KeyAction::FailTest, _) => return Step::Failed,
            (KeyAction::Ignore, _) => return Step::Unchanged,
            // A mistyped character is still recorded before its word is wiped.
            (KeyAction::DeleteWord, Keystroke::Char(c)) => {
                self.runner.push(Input::Character(c), at);
                self.runner.push(Input::DeleteWord(delete_word), at);
            }
            (KeyAction::DeleteWord, Keystroke::Backspace) => self.runner.push(Input::DeleteWord(delete_word), at),
            (KeyAction::DeleteWord, Keystroke::DeleteWord) => return Step::Unchanged,
            (KeyAction::Reject, Keystroke::Char(c)) => {
                self.runner.push(Input::Character(c), at);
                self.runner.push(Input::DeleteLetter, at);
            }
            (KeyAction::Reject, _) => return Step::Unchanged,
            (KeyAction::Accept, Keystroke::Char(c)) => self.runner.push(Input::Character(c), at),
            (KeyAction::Accept, Keystroke::Backspace) => self.runner.push(Input::DeleteLetter, at),
            (KeyAction::Accept, Keystroke::DeleteWord) => self.runner.push(Input::DeleteWord(delete_word), at),
        }

        // A wrong last word doesn't end the test, so it can still be corrected; whitespace
        // commits it instead.
        if self.runner.is_done() && !self.last_word_has_errors() {
            Step::Done
        } else {
            Step::Changed
        }
    }

    /// Whether whitespace now commits the last word. Letter by letter: once as many graphemes
    /// are typed as the text has, or more (extra letters at the end). Word by word: as soon as
    /// the last word is started, since whitespace always ends the word being typed.
    fn typed_to_end(&self) -> bool {
        match self.runner.correction_mode() {
            CorrectionMode::Letter => {
                let (_, _, typed, _) = self.runner.correction();
                grapheme_count(&typed) >= grapheme_count(self.runner.expected())
            }
            CorrectionMode::Word => {
                let expected = self.runner.expected();
                let display = word_display(expected, self.runner.inputs());
                let at_last_word = !display.graphemes[display.cursor..]
                    .iter()
                    .any(|(_, g)| crate::text::is_whitespace_grapheme(g));
                let started = !current_word_is_empty(expected, self.runner.inputs());
                at_last_word && started
            }
        }
    }

    fn last_word_has_errors(&self) -> bool {
        current_word_has_errors(self.runner.expected(), self.runner.inputs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{DeleteWord, DeleteWordMode, Input};
    use crate::input_policy::{Difficulty, StopOnError};
    use crate::inputs;

    #[test]
    fn key_at_records_the_given_times() {
        let mut session = TypingSession::new("ab", InputRules::default());
        let start = Instant::now();
        let times = [start, start + std::time::Duration::from_micros(150_250)];
        session.key_at(Keystroke::Char('a'), times[0]);
        assert_eq!(session.key_at(Keystroke::Char('b'), times[1]), Step::Done);
        assert_eq!(session.runner().timestamps(), times);
    }

    fn session(expected: &str, rules: InputRules) -> TypingSession {
        TypingSession::new(expected, rules)
    }

    fn type_str(session: &mut TypingSession, s: &str) -> Step {
        let mut step = Step::Unchanged;
        for c in s.chars() {
            step = session.key(Keystroke::Char(c));
        }
        step
    }

    #[test]
    fn records_characters_and_finishes() {
        let mut s = session("ab", InputRules::default());
        assert_eq!(s.key(Keystroke::Char('a')), Step::Changed);
        assert_eq!(s.key(Keystroke::Char('b')), Step::Done);
        assert_eq!(s.runner().inputs(), inputs!["ab"].as_slice());
        assert_eq!(s.runner().timestamps().len(), 2);
    }

    #[test]
    fn wrong_last_word_waits_for_correction() {
        let mut s = session("ab cd", InputRules::default());
        assert_eq!(type_str(&mut s, "ab cx"), Step::Changed);
        assert_eq!(s.key(Keystroke::Backspace), Step::Changed);
        assert_eq!(s.key(Keystroke::Char('d')), Step::Done);
    }

    #[test]
    fn wrong_last_word_waits_even_if_its_last_key_is_right() {
        let mut s = session("ab cd", InputRules::default());
        assert_eq!(type_str(&mut s, "ab xd"), Step::Changed);
    }

    #[test]
    fn whitespace_commits_wrong_last_word_without_recording_it() {
        let mut s = session("ab cd", InputRules::default());
        type_str(&mut s, "ab cx");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Done);
        assert_eq!(s.runner().inputs(), inputs!["ab cx"].as_slice());
    }

    #[test]
    fn whitespace_commits_last_word_with_many_mistakes() {
        let mut s = session("ab cdef", InputRules::default());
        type_str(&mut s, "ab xyzw");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Done);
    }

    #[test]
    fn whitespace_commits_last_word_typed_past_the_end() {
        let mut s = session("ab cd", InputRules::default());
        assert_eq!(type_str(&mut s, "ab cxyz"), Step::Changed);
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Done);
        assert_eq!(s.runner().inputs(), inputs!["ab cxyz"].as_slice());
    }

    #[test]
    fn errors_in_earlier_words_dont_delay_the_end() {
        let mut s = session("ab cd", InputRules::default());
        assert_eq!(type_str(&mut s, "xb cd"), Step::Done);
    }

    #[test]
    fn expert_fails_on_committing_wrong_last_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        type_str(&mut s, "ab cx");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Failed);
    }

    fn typed(session: &TypingSession) -> String {
        session.runner().correction().2
    }

    fn stop_on(stop_on_error: StopOnError) -> InputRules {
        InputRules {
            stop_on_error,
            ..InputRules::default()
        }
    }

    #[test]
    fn stop_on_letter_only_lets_the_right_letter_in() {
        let mut s = session("ab cd", stop_on(StopOnError::Letter));
        type_str(&mut s, "a");
        assert_eq!(s.key(Keystroke::Char('x')), Step::Changed);
        assert_eq!(typed(&s), "a");
        // A space where a letter is expected is wrong too.
        s.key(Keystroke::Char(' '));
        assert_eq!(typed(&s), "a");
        assert_eq!(type_str(&mut s, "b cd"), Step::Done);
        // The rejected keys are in the history, each taken back right away.
        assert_eq!(
            s.runner().inputs(),
            inputs!["ax", delete_letter, " ", delete_letter, "b cd"].as_slice()
        );
    }

    #[test]
    fn stop_on_letter_rejects_extra_letters() {
        let mut s = session("ab cd", stop_on(StopOnError::Letter));
        type_str(&mut s, "abx");
        assert_eq!(typed(&s), "ab");
    }

    #[test]
    fn stop_on_word_needs_a_right_word_before_the_next() {
        let mut s = session("ab cd", stop_on(StopOnError::Word));
        type_str(&mut s, "ax");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Unchanged);
        s.key(Keystroke::Backspace);
        assert_eq!(type_str(&mut s, "b "), Step::Changed);
        assert_eq!(typed(&s), "ab ");
    }

    #[test]
    fn stop_on_word_keeps_a_wrong_last_word_from_ending_the_test() {
        let mut s = session("ab cd", stop_on(StopOnError::Word));
        type_str(&mut s, "ab cx");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Unchanged);
        s.key(Keystroke::Backspace);
        assert_eq!(s.key(Keystroke::Char('d')), Step::Done);
    }

    #[test]
    fn difficulty_wins_over_stop_on_error() {
        let rules = InputRules {
            difficulty: Difficulty::Master,
            stop_on_error: StopOnError::Letter,
            ..InputRules::default()
        };
        let mut s = session("ab", rules);
        assert_eq!(s.key(Keystroke::Char('x')), Step::Failed);
    }

    fn by_word() -> InputRules {
        InputRules {
            correction: CorrectionMode::Word,
            ..InputRules::default()
        }
    }

    #[test]
    fn word_by_word_a_missed_letter_doesnt_shift_the_rest() {
        let mut s = session("ab cd ef", by_word());
        // "a" for "ab": the space moves on to "cd", which then lines up and is right.
        assert_eq!(type_str(&mut s, "a cd ef"), Step::Done);
        let metrics = s.runner().metrics();
        // One missed letter out of eight graphemes.
        assert!((metrics.accuracy - 7.0 / 8.0).abs() < 1e-9, "{}", metrics.accuracy);
    }

    #[test]
    fn letter_by_letter_the_same_mistake_shifts_everything() {
        let mut s = session("ab cd ef", InputRules::default());
        type_str(&mut s, "a cd ef");
        assert!(s.runner().metrics().accuracy < 0.5);
    }

    #[test]
    fn word_by_word_an_extra_letter_stays_in_its_word() {
        let mut s = session("ab cd", by_word());
        assert_eq!(type_str(&mut s, "abx cd"), Step::Done);
    }

    #[test]
    fn word_by_word_space_on_the_last_word_ends_the_test() {
        let mut s = session("ab cd", by_word());
        type_str(&mut s, "ab c");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Done);
        // But not before the last word is started.
        let mut s = session("ab cd", by_word());
        type_str(&mut s, "ab");
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Changed);
    }

    #[test]
    fn word_by_word_a_wrong_last_word_waits_like_letter_by_letter() {
        let mut s = session("ab cd", by_word());
        assert_eq!(type_str(&mut s, "ab cx"), Step::Changed);
        s.key(Keystroke::Backspace);
        assert_eq!(s.key(Keystroke::Char('d')), Step::Done);
    }

    #[test]
    fn backspace_deletes_letter() {
        let mut s = session("ab", InputRules::default());
        type_str(&mut s, "x");
        assert_eq!(s.key(Keystroke::Backspace), Step::Changed);
        assert_eq!(s.runner().inputs(), inputs!["x", delete_letter].as_slice());
    }

    #[test]
    fn delete_word_key_uses_rule() {
        let rules = InputRules {
            delete_word: DeleteWord {
                mode: DeleteWordMode::Expected,
                stop_at_punctuation: false,
            },
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        type_str(&mut s, "ab");
        assert_eq!(s.key(Keystroke::DeleteWord), Step::Changed);
        assert_eq!(s.runner().inputs(), inputs!["ab", delete_word_expected].as_slice());
    }

    #[test]
    fn backspace_deletes_word_when_configured() {
        let rules = InputRules {
            delete_word_on_backspace: true,
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        type_str(&mut s, "ab");
        assert_eq!(s.key(Keystroke::Backspace), Step::Changed);
        assert_eq!(s.runner().inputs(), inputs!["ab", delete_word].as_slice());
    }

    #[test]
    fn mistake_records_character_then_deletes_word() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        type_str(&mut s, "a");
        assert_eq!(s.key(Keystroke::Char('x')), Step::Changed);
        assert_eq!(s.runner().inputs(), inputs!["ax", delete_word].as_slice());
    }

    #[test]
    fn ignored_space_leaves_input_unchanged() {
        let rules = InputRules {
            delete_word_on_mistake: true,
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Unchanged);
        assert!(s.runner().inputs().is_empty());
    }

    #[test]
    fn master_fails_on_mistake_without_recording() {
        let rules = InputRules {
            difficulty: Difficulty::Master,
            ..InputRules::default()
        };
        let mut s = session("ab", rules);
        assert_eq!(s.key(Keystroke::Char('x')), Step::Failed);
        assert!(s.runner().inputs().is_empty());
    }

    #[test]
    fn expert_fails_on_submitting_wrong_word() {
        let rules = InputRules {
            difficulty: Difficulty::Expert,
            ..InputRules::default()
        };
        let mut s = session("ab cd", rules);
        assert_eq!(type_str(&mut s, "ax"), Step::Changed);
        assert_eq!(s.key(Keystroke::Char(' ')), Step::Failed);
        assert_eq!(s.runner().inputs(), [Input::Character('a'), Input::Character('x')].as_slice());
    }
}
