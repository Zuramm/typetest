use std::time::{Duration, Instant};

use crate::input::InputKind;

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

pub(crate) fn keypresses_each_second(timestamps: &[Instant]) -> Vec<usize> {
    let mut iter = timestamps.iter();
    if let Some(first) = iter.next() {
        let mut history = Vec::<usize>::new();
        let mut start = *first;
        let mut count = 1;

        for &time in iter {
            if time - start >= Duration::from_secs(1) {
                history.push(count);
                count = 1;
                start = time;
            } else {
                count += 1;
            }
        }

        history.push(count);

        history
    } else {
        Vec::new()
    }
}

pub fn consistency_score(raw: f64) -> f64 {
    100.0 * (1.0 - (raw + raw.powi(3) / 3.0 + raw.powi(5) / 5.0).tanh())
}

pub fn consistency_by_second(timestamps: &[Instant]) -> f64 {
    let mut history = keypresses_each_second(timestamps);
    // The last count covers less than a second, where the test happened to end; counted as a
    // whole second it looked like a slow one and made the score jump from test to test.
    if history.len() > 1 {
        history.pop();
    }
    let mean = (history.iter().sum::<usize>() as f64) / (history.len() as f64);
    let standard_deviation = history
        .iter()
        .map(|&count| ((count as f64) - mean).powi(2))
        .sum::<f64>()
        / (history.len() as f64);

    standard_deviation.sqrt() / mean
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

    mod consistency_by_second {
        use super::*;

        macro_rules! test_cases {
            ($($name:ident: (
                $timestamps:expr,
                $expected:expr
            ),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let timestamps: Vec<Instant> = $timestamps;
                        let result = consistency_by_second(&timestamps);
                        println!("keypresses: {:?}", keypresses_each_second(&timestamps));
                        assert!((result - $expected).abs() < 0.01, "result is not as expected\n expected: {}\n   result: {}", $expected, result);
                    }
                )*
            };
        }

        #[test]
        fn empty_timestamps() {
            let timestamps: Vec<Instant> = vec![];
            assert!(consistency_by_second(&timestamps).is_nan());
        }

        test_cases! {
            single_timestamp: (timestamps![], 0.0),
            perfect_consistency: (timestamps![19 * 100], 0.0),
            varying_speed: (timestamps![4 * 400, 800, 6 * 100], 0.2),
            ignores_the_last_partial_second: (timestamps![9 * 100, 100, 9 * 100, 100, 100], 0.0),
            two_seconds_equal_speed: (timestamps![3 * 100], 0.0),
        }
    }

    mod keypresses_each_second {
        use super::*;

        macro_rules! test_cases {
            ($($name:ident: (
                $timestamps:expr,
                $expected:expr
            ),)*) => {
                $(
                    #[test]
                    fn $name() {
                        let timestamps = $timestamps;
                        let result = keypresses_each_second(&timestamps);
                        assert_eq!(result, $expected);
                    }
                )*
            };
        }

        test_cases! {
            empty_timestamps: (
                vec![],
                vec![]
            ),
            single_timestamp: (
                timestamps![],
                vec![1]
            ),
            two_timestamps_same_second: (
                timestamps![500],
                vec![2]
            ),
            two_timestamps_different_seconds: (
                timestamps![1500],
                vec![1, 1]
            ),
            multiple_seconds_with_varying_counts: (
                timestamps![200, 200, 700, 200, 200, 200, 400],
                vec![3, 4, 1]
            ),
            exactly_one_second_apart: (
                timestamps![1000, 1000],
                vec![1, 1, 1]
            ),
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
