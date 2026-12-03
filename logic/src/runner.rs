use std::time::Instant;

use crate::correction::{correct_input_naive, correct_input_words_log, typed_positions};
use crate::input_policy::CorrectionMode;
use crate::input::{DeleteWord, Input};
use crate::input::InputKind;
use crate::metrics::{consistency_score, consistency_sigma, rhythm_gaps, wpm_from_timestamps, InputErrorCounts};
use crate::text::normalize;

pub struct TestRunner {
    expected: String,
    /// How the input is lined up with the text, for every verdict the runner gives.
    correction: CorrectionMode,
    timestamps: Vec<Instant>,
    inputs: Vec<Input>,
}

impl TestRunner {
    pub fn new(expected: impl Into<String>) -> Self {
        Self::with_correction(expected, CorrectionMode::Letter)
    }

    pub fn with_correction(expected: impl Into<String>, correction: CorrectionMode) -> Self {
        Self {
            expected: normalize(&expected.into()),
            correction,
            timestamps: Vec::new(),
            inputs: Vec::new(),
        }
    }

    pub fn expected(&self) -> &str {
        &self.expected
    }

    pub fn inputs(&self) -> &[Input] {
        &self.inputs
    }

    pub fn timestamps(&self) -> &[Instant] {
        &self.timestamps
    }

    pub fn character(&mut self, c: char) {
        self.push(Input::Character(c), Instant::now());
    }

    pub fn delete_letter(&mut self) {
        self.push(Input::DeleteLetter, Instant::now());
    }

    pub fn delete_word(&mut self, rule: DeleteWord) {
        self.push(Input::DeleteWord(rule), Instant::now());
    }

    pub fn push(&mut self, input: Input, at: Instant) {
        self.timestamps.push(at);
        self.inputs.push(input);
    }

    pub fn is_done(&self) -> bool {
        self.correction().3
    }

    pub fn correction_mode(&self) -> CorrectionMode {
        self.correction
    }

    /// Every typed grapheme's verdict when it was typed (deleted ones too), then what is still
    /// missing; plus the typed text and whether the end is reached. See
    /// [`correct_input_naive`] and [`correct_input_words_log`].
    pub fn correction(&self) -> (Vec<usize>, Vec<crate::input::InputKind>, String, bool) {
        match self.correction {
            CorrectionMode::Letter => correct_input_naive(&self.expected, &self.inputs),
            CorrectionMode::Word => correct_input_words_log(&self.expected, &self.inputs),
        }
    }

    /// Typed grapheme index of each input, see [`typed_positions`].
    pub fn typed_positions(&self) -> Vec<usize> {
        typed_positions(&self.expected, &self.inputs)
    }

    pub fn metrics(&self) -> TestMetrics {
        let (_, kinds, _, _) = self.correction();
        let counts = InputErrorCounts::from(kinds.as_slice());
        // The verdicts of the typed characters in typing order, as `rhythm_gaps` takes them.
        let typed: Vec<InputKind> = kinds.iter().copied().filter(|kind| *kind != InputKind::Missed).collect();
        let consistency_raw = consistency_sigma(&rhythm_gaps(&self.inputs, &self.timestamps, &typed));

        TestMetrics {
            wpm: wpm_from_timestamps(&self.timestamps),
            accuracy: counts.accuracy(),
            consistency_raw,
            consistency: consistency_score(consistency_raw),
        }
    }
}

/// How a test ended. Decided by the frontend; the runner itself never ends a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestOutcome {
    /// The whole text was typed.
    Done,
    /// The user quit before finishing.
    Canceled,
    /// A difficulty rule ended the test.
    Failed,
    /// An I/O error or a panic ended the test.
    Error,
}

pub struct TestMetrics {
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency_raw: f64,
    pub consistency: f64,
}

impl TestMetrics {
    pub fn check(&self, req: &TestRequirements) -> Result<(), RequirementError> {
        if self.wpm < req.min_wpm {
            return Err(RequirementError::WpmTooLow {
                actual: self.wpm,
                required: req.min_wpm,
            });
        }

        let accuracy_pct = self.accuracy * 100.0;
        if accuracy_pct < req.min_accuracy {
            return Err(RequirementError::AccuracyTooLow {
                actual: accuracy_pct,
                required: req.min_accuracy,
            });
        }

        if self.consistency < req.min_consistency {
            return Err(RequirementError::ConsistencyTooLow {
                actual: self.consistency,
                required: req.min_consistency,
            });
        }

        Ok(())
    }
}

pub struct TestRequirements {
    pub min_wpm: f64,
    pub min_accuracy: f64,
    pub min_consistency: f64,
}

#[derive(Debug, PartialEq)]
pub enum RequirementError {
    WpmTooLow { actual: f64, required: f64 },
    AccuracyTooLow { actual: f64, required: f64 },
    ConsistencyTooLow { actual: f64, required: f64 },
}

pub fn word_lines(input: &str) -> Vec<&str> {
    input.split('\n').filter(|line| !line.is_empty()).collect()
}

#[derive(Debug, PartialEq)]
pub struct WordListError;

pub fn require_word_list(lines: &[&str]) -> Result<(), WordListError> {
    if lines.len() <= 1 {
        Err(WordListError)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inputs, timestamps};

    #[test]
    fn is_done_when_typed_length_reaches_expected() {
        let mut runner = TestRunner::new("ab");
        assert!(!runner.is_done());

        let ts = timestamps![100, 100];
        runner.push(Input::Character('a'), ts[0]);
        assert!(!runner.is_done());

        runner.push(Input::Character('b'), ts[1]);
        assert!(runner.is_done());
    }

    #[test]
    fn metrics_accuracy() {
        let mut runner = TestRunner::new("abc");
        let ts = timestamps![100, 100, 59600];
        runner.push(Input::Character('a'), ts[0]);
        runner.push(Input::Character('b'), ts[1]);
        runner.push(Input::Character('c'), ts[2]);

        assert_eq!(runner.metrics().accuracy, 1.0);
    }

    #[test]
    fn metrics_wpm() {
        let mut runner = TestRunner::new("aaaaaa");
        let ts = timestamps![100, 100, 100, 100, 59600];
        for (i, c) in "aaaaaa".chars().enumerate() {
            runner.push(Input::Character(c), ts[i]);
        }

        let expected_wpm = (6.0 / 60.0) / 5.0 * 60.0;
        assert!((runner.metrics().wpm - expected_wpm).abs() < 0.01);
    }

    #[test]
    fn metrics_with_incorrect_input() {
        let mut runner = TestRunner::new("ab");
        let ts = timestamps![100, 100];
        runner.push(Input::Character('x'), ts[0]);
        runner.push(Input::Character('b'), ts[1]);

        let metrics = runner.metrics();
        assert!((metrics.accuracy - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn check_passes_when_requirements_met() {
        let mut runner = TestRunner::new("abc");
        let ts = timestamps![100, 100, 59600];
        runner.push(Input::Character('a'), ts[0]);
        runner.push(Input::Character('b'), ts[1]);
        runner.push(Input::Character('c'), ts[2]);

        let metrics = runner.metrics();
        let req = TestRequirements {
            min_wpm: 0.0,
            min_accuracy: 0.0,
            min_consistency: 0.0,
        };
        assert!(metrics.check(&req).is_ok());
    }

    #[test]
    fn check_fails_wpm_too_low() {
        let metrics = TestMetrics {
            wpm: 10.0,
            accuracy: 1.0,
            consistency_raw: 0.0,
            consistency: 100.0,
        };
        let req = TestRequirements {
            min_wpm: 20.0,
            min_accuracy: 0.0,
            min_consistency: 0.0,
        };
        assert_eq!(
            metrics.check(&req),
            Err(RequirementError::WpmTooLow {
                actual: 10.0,
                required: 20.0,
            })
        );
    }

    #[test]
    fn check_fails_accuracy_too_low() {
        let metrics = TestMetrics {
            wpm: 100.0,
            accuracy: 0.5,
            consistency_raw: 0.0,
            consistency: 100.0,
        };
        let req = TestRequirements {
            min_wpm: 0.0,
            min_accuracy: 80.0,
            min_consistency: 0.0,
        };
        assert_eq!(
            metrics.check(&req),
            Err(RequirementError::AccuracyTooLow {
                actual: 50.0,
                required: 80.0,
            })
        );
    }

    #[test]
    fn check_fails_consistency_too_low() {
        let metrics = TestMetrics {
            wpm: 100.0,
            accuracy: 1.0,
            consistency_raw: 0.54,
            consistency: 50.0,
        };
        let req = TestRequirements {
            min_wpm: 0.0,
            min_accuracy: 0.0,
            min_consistency: 80.0,
        };
        assert_eq!(
            metrics.check(&req),
            Err(RequirementError::ConsistencyTooLow {
                actual: 50.0,
                required: 80.0,
            })
        );
    }

    #[test]
    fn require_word_list_rejects_single_word() {
        assert_eq!(require_word_list(&["only"]), Err(WordListError));
    }

    #[test]
    fn require_word_list_accepts_multiple() {
        assert_eq!(require_word_list(&["a", "b"]), Ok(()));
    }

    #[test]
    fn word_lines_filters_empty_lines() {
        assert_eq!(word_lines("a\n\nb\n"), vec!["a", "b"]);
    }

    #[test]
    fn push_replays_inputs_macro() {
        let input_list = inputs!["hi"];
        let ts = timestamps![100, 100];

        let mut runner = TestRunner::new("hi");
        for (input, &at) in input_list.into_iter().zip(ts.iter()) {
            runner.push(input, at);
        }

        assert!(runner.is_done());
        assert_eq!(runner.metrics().accuracy, 1.0);
    }
}
