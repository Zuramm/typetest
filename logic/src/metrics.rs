use std::time::{Duration, Instant};

use crate::input::{Input, InputKind};

#[derive(Default)]
pub struct InputErrorCounts {
    correct: usize,
    incorrect: usize,
    additional: usize,
    missed: usize,
}

impl InputErrorCounts {
    pub fn accuracy(&self) -> f64 {
        self.correct as f64 / (self.correct + self.incorrect + self.additional + self.missed) as f64
    }
}

impl From<&[InputKind]> for InputErrorCounts {
    fn from(value: &[InputKind]) -> Self {
        value
            .iter()
            .fold(InputErrorCounts::default(), |mut counts, kind| {
                match kind {
                    InputKind::Correct => {
                        counts.correct += 1;
                    }
                    InputKind::Incorrect => {
                        counts.incorrect += 1;
                    }
                    InputKind::Additional => {
                        counts.additional += 1;
                    }
                    InputKind::Missed => {
                        counts.missed += 1;
                    }
                }
                counts
            })
    }
}

pub fn test_duration(timestamps: &[Instant]) -> Duration {
    if let (Some(&start), Some(&end)) = (timestamps.first(), timestamps.last()) {
        end - start
    } else {
        Duration::new(0, 0)
    }
}

/// Time spent typing: the gaps between keystrokes, leaving out pauses longer than 2 s.
pub fn typing_time(timestamps: &[Instant]) -> Duration {
    timestamps
        .windows(2)
        .map(|pair| pair[1].saturating_duration_since(pair[0]))
        .filter(|gap| *gap <= LONGEST_GAP)
        .sum()
}

pub fn cpm(number_of_inputs: usize, test_duration: Duration) -> f64 {
    number_of_inputs as f64 / (test_duration.as_secs_f64() / 60.0)
}

pub fn cpm_from_timestamps(timestamps: &[Instant]) -> f64 {
    cpm(timestamps.len(), test_duration(timestamps))
}

pub fn wpm_from_cpm(cpm: f64) -> f64 {
    cpm / 5.0
}

pub fn wpm(number_of_inputs: usize, test_duration: Duration) -> f64 {
    wpm_from_cpm(cpm(number_of_inputs, test_duration))
}

pub fn wpm_from_timestamps(timestamps: &[Instant]) -> f64 {
    wpm_from_cpm(cpm_from_timestamps(timestamps))
}

/// Gaps longer than this are pauses, not rhythm.
const LONGEST_GAP: Duration = Duration::from_secs(2);
/// Gaps shorter than this are two keys pressed almost together (rollover), not rhythm. On the
/// log scale one of them would outweigh the whole test.
const SHORTEST_GAP: Duration = Duration::from_millis(50);

/// The gaps between keystrokes that show the typing rhythm: each one ends at a correctly typed
/// character that doesn't directly follow a deletion, and is between 50 ms and 2 s long.
///
/// `kinds` has one verdict per typed character in typing order, as given when it was typed
/// (`TestRunner::correction` without the missed ones).
pub fn rhythm_gaps(inputs: &[Input], timestamps: &[Instant], kinds: &[InputKind]) -> Vec<Duration> {
    let mut verdicts = kinds.iter();
    let mut gaps = Vec::new();
    let mut previous: Option<(&Input, Instant)> = None;
    for (input, &at) in inputs.iter().zip(timestamps) {
        let correct = match input {
            Input::Character(_) => verdicts.next() == Some(&InputKind::Correct),
            Input::DeleteLetter | Input::DeleteWord(_) => false,
        };
        if let Some((before, then)) = previous {
            let after_deletion = matches!(before, Input::DeleteLetter | Input::DeleteWord(_));
            let gap = at - then;
            if correct && !after_deletion && (SHORTEST_GAP..=LONGEST_GAP).contains(&gap) {
                gaps.push(gap);
            }
        }
        previous = Some((input, at));
    }
    gaps
}

/// The standard deviation of the gaps' logarithms (population, divided by n): how much the
/// time per character varies as a factor, so twice as slow weighs as much as twice as fast.
/// 0 without gaps (nothing uneven to measure), so a test always has a value to store.
pub fn consistency_sigma(gaps: &[Duration]) -> f64 {
    if gaps.is_empty() {
        return 0.0;
    }
    let logs: Vec<f64> = gaps.iter().map(|gap| (gap.as_secs_f64() * 1000.0).ln()).collect();
    let n = logs.len() as f64;
    let mean = logs.iter().sum::<f64>() / n;
    (logs.iter().map(|log| (log - mean).powi(2)).sum::<f64>() / n).sqrt()
}

/// Monkeytype's `kogasa`: a coefficient of variation as a score from 100 (even) down to 0.
pub fn kogasa(cov: f64) -> f64 {
    100.0 * (1.0 - (cov + cov.powi(3) / 3.0 + cov.powi(5) / 5.0).tanh())
}

/// The score for a [`consistency_sigma`]: the coefficient of variation of a log-normal
/// distribution with that sigma, through [`kogasa`].
pub fn consistency_score(sigma: f64) -> f64 {
    kogasa(sigma.powi(2).exp_m1().sqrt())
}

#[cfg(test)]
mod tests {
    use crate::{kinds, timestamps};
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn test_timestamps_macro() {
        let ts1 = timestamps![100, 200, 300];
        assert_eq!(ts1.len(), 4);

        let ts2 = timestamps![4 * 200];
        assert_eq!(ts2.len(), 5);

        let ts3 = timestamps![2 * 100, 500, 3 * 50];
        assert_eq!(ts3.len(), 7);
    }

    mod input_error_counts {
        use super::*;

        macro_rules! test_cases {
            ($($name:ident: ($input:expr, correct: $correct:expr, incorrect: $incorrect:expr, additional: $additional:expr, missed: $missed:expr),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let input = $input;
                        let counts = InputErrorCounts::from(input.as_slice());
                        assert_eq!(counts.correct, $correct);
                        assert_eq!(counts.incorrect, $incorrect);
                        assert_eq!(counts.additional, $additional);
                        assert_eq!(counts.missed, $missed);
                    }
                )*
            };
        }

        test_cases! {
            empty_input: (
                kinds![],
                correct: 0,
                incorrect: 0,
                additional: 0,
                missed: 0
            ),

            single_correct: (
                kinds![c],
                correct: 1,
                incorrect: 0,
                additional: 0,
                missed: 0
            ),

            single_incorrect: (
                kinds![&],
                correct: 0,
                incorrect: 1,
                additional: 0,
                missed: 0
            ),

            single_additional: (
                kinds![+],
                correct: 0,
                incorrect: 0,
                additional: 1,
                missed: 0
            ),

            single_missed: (
                kinds![-],
                correct: 0,
                incorrect: 0,
                additional: 0,
                missed: 1
            ),

            mixed_input: (
                kinds![c c & + - - c],
                correct: 3,
                incorrect: 1,
                additional: 1,
                missed: 2
            ),
        }

        #[test]
        fn default_creates_zero_counts() {
            let counts = InputErrorCounts::default();
            assert_eq!(counts.correct, 0);
            assert_eq!(counts.incorrect, 0);
            assert_eq!(counts.additional, 0);
            assert_eq!(counts.missed, 0);
        }
    }

    mod test_duration {
        use super::*;

        macro_rules! test_cases {
            ($($name:ident: (
                $timestamps:expr,
                $expected_ms:expr
            ),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let timestamps = $timestamps;
                        let result = test_duration(&timestamps);
                        assert_eq!(result, Duration::from_millis($expected_ms));
                    }
                )*
            };
        }

        test_cases! {
            empty_timestamps: (
                vec![],
                0
            ),

            single_timestamp: (
                timestamps![],
                0
            ),

            two_timestamps_5_seconds: (
                timestamps![5000],
                5000
            ),

            three_timestamps_7_seconds: (
                timestamps![2000, 5000],
                7000
            ),

            multiple_intervals: (
                timestamps![1000, 500, 2000, 1500],
                5000
            ),
        }
    }

    mod typing_time {
        use super::*;

        #[test]
        fn leaves_out_pauses_over_two_seconds() {
            let timestamps = timestamps![500, 2000, 2001, 300];
            assert_eq!(typing_time(&timestamps), Duration::from_millis(2800));
        }

        #[test]
        fn is_zero_without_gaps() {
            assert_eq!(typing_time(&[]), Duration::ZERO);
            assert_eq!(typing_time(&timestamps![]), Duration::ZERO);
        }
    }

    mod cpm {
        use super::*;

        macro_rules! test_cases {
            ($($name:ident: (inputs: $inputs:expr, duration_secs: $duration_secs:expr, expected: $expected:expr),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let duration = Duration::from_secs($duration_secs);
                        let result = cpm($inputs, duration);
                        assert_eq!(result, $expected);
                    }
                )*
            };
        }

        test_cases! {
            basic_calculation: (inputs: 120, duration_secs: 60, expected: 120.0),
            half_minute: (inputs: 60, duration_secs: 30, expected: 120.0),
            two_minutes: (inputs: 120, duration_secs: 120, expected: 60.0),
            zero_inputs: (inputs: 0, duration_secs: 60, expected: 0.0),
        }

        #[test]
        fn from_timestamps_basic() {
            let timestamps = timestamps![60000];
            assert_eq!(cpm_from_timestamps(&timestamps), 2.0);
        }

        #[test]
        fn from_timestamps_empty() {
            let timestamps: Vec<Instant> = vec![];
            assert!(cpm_from_timestamps(&timestamps).is_nan());
        }

        #[test]
        fn from_timestamps_single() {
            let timestamps = timestamps![];
            assert!(cpm_from_timestamps(&timestamps).is_infinite());
        }
    }

    mod wpm {
        use super::*;

        #[test]
        fn from_cpm() {
            assert_eq!(wpm_from_cpm(100.0), 20.0);
            assert_eq!(wpm_from_cpm(60.0), 12.0);
            assert_eq!(wpm_from_cpm(300.0), 60.0);
            assert_eq!(wpm_from_cpm(0.0), 0.0);
        }

        macro_rules! test_cases {
            ($($name:ident: (inputs: $inputs:expr, duration_secs: $duration_secs:expr, expected: $expected:expr),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let duration = Duration::from_secs($duration_secs);
                        let result = wpm($inputs, duration);
                        assert_eq!(result, $expected);
                    }
                )*
            };
        }

        test_cases! {
            basic_calculation: (inputs: 300, duration_secs: 60, expected: 60.0),
            half_minute: (inputs: 150, duration_secs: 30, expected: 60.0),
            two_minutes: (inputs: 600, duration_secs: 120, expected: 60.0),
            zero_inputs: (inputs: 0, duration_secs: 60, expected: 0.0),
        }

        #[test]
        fn from_timestamps() {
            let timestamps = timestamps![100, 100, 100, 100, 59600];
            let expected_wpm = (6.0 / 60.0) / 5.0 * 60.0;
            assert_eq!(wpm_from_timestamps(&timestamps), expected_wpm);
        }

        #[test]
        fn from_timestamps_empty() {
            let timestamps: Vec<Instant> = vec![];
            assert!(wpm_from_timestamps(&timestamps).is_nan());
        }

        #[test]
        fn from_timestamps_single() {
            let timestamps = timestamps![];
            assert!(wpm_from_timestamps(&timestamps).is_infinite());
        }
    }

    mod consistency {
        use super::*;
        use crate::input::Input::{Character, DeleteLetter};
        use crate::input::InputKind::{Additional, Correct, Incorrect};

        fn gaps_ms(inputs: &[Input], times_ms: &[u64], kinds: &[InputKind]) -> Vec<u128> {
            let start = Instant::now();
            let timestamps: Vec<Instant> = times_ms.iter().map(|&ms| start + Duration::from_millis(ms)).collect();
            rhythm_gaps(inputs, &timestamps, kinds).iter().map(Duration::as_millis).collect()
        }

        #[test]
        fn gaps_end_at_correct_characters() {
            let inputs = [Character('a'), Character('x'), Character('c'), Character('d')];
            let kinds = [Correct, Incorrect, Correct, Additional];
            assert_eq!(gaps_ms(&inputs, &[0, 100, 250, 400], &kinds), [150]);
        }

        #[test]
        fn deletions_and_the_key_after_them_have_no_gap() {
            let inputs = [Character('a'), Character('x'), DeleteLetter, Character('b'), Character('c')];
            let kinds = [Correct, Incorrect, Correct, Correct];
            assert_eq!(gaps_ms(&inputs, &[0, 100, 300, 500, 650], &kinds), [150]);
        }

        #[test]
        fn pauses_longer_than_two_seconds_are_left_out() {
            let inputs = [Character('a'), Character('b'), Character('c')];
            let kinds = [Correct, Correct, Correct];
            assert_eq!(gaps_ms(&inputs, &[0, 2000, 4001], &kinds), [2000]);
        }

        #[test]
        fn rollover_shorter_than_50_ms_is_left_out() {
            let inputs = [Character('a'), Character('b'), Character('c'), Character('d')];
            let kinds = [Correct, Correct, Correct, Correct];
            assert_eq!(gaps_ms(&inputs, &[0, 150, 157, 207], &kinds), [150, 50]);
        }

        #[test]
        fn an_even_rhythm_scores_100() {
            let gaps = [Duration::from_millis(150); 10];
            assert!(consistency_sigma(&gaps) < 1e-12);
            assert_eq!(consistency_score(0.0), 100.0);
        }

        #[test]
        fn twice_as_slow_weighs_like_twice_as_fast() {
            let slower = [100, 200, 100, 200].map(Duration::from_millis);
            let faster = [100, 50, 100, 50].map(Duration::from_millis);
            assert!((consistency_sigma(&slower) - consistency_sigma(&faster)).abs() < 1e-12);
            assert!((consistency_sigma(&slower) - 2f64.ln() / 2.0).abs() < 1e-12);
        }

        #[test]
        fn score_maps_sigma_through_the_log_normal_cov() {
            // sigma 0.247 (session 2905): cov sqrt(e^(0.247^2) - 1) = 0.2508.
            assert!((consistency_score(0.247) - 75.0).abs() < 0.2);
            assert!(consistency_score(f64::NAN).is_nan());
            assert_eq!(consistency_sigma(&[]), 0.0);
        }
    }
}

/// Seconds as `m:ss`, for the timer: 75 is `1:15`, 3600 is `60:00`.
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

#[cfg(test)]
mod clock_tests {
    #[test]
    fn clock_shows_minutes_and_seconds() {
        assert_eq!(super::clock(0.0), "0:00");
        assert_eq!(super::clock(75.9), "1:15");
        assert_eq!(super::clock(3600.0), "60:00");
    }
}
