pub mod generator;

use std::time::{Duration, Instant};

use itertools::Itertools;

#[derive(Debug, PartialEq)]
pub enum Input {
    Character(char),
    DeleteLetter,
    DeleteWord,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum InputKind {
    Correct,
    Incorrect,
    Additional,
    Missed,
}

#[derive(Default)]
pub struct InputText {
    text: String,
}

impl InputText {
    pub fn character(&mut self, c: char) {
        self.text.push(c);
    }

    pub fn delete_letter(&mut self) -> Option<char> {
        self.text.pop()
    }

    pub fn delete_word(&mut self) -> String {
        let mut word: String = String::new();

        while let Some(c) = self.text.pop() {
            if c.is_whitespace() {
                word.insert(0, c);
            } else {
                self.text.push(c);
                break;
            }
       
        }

        while let Some(c) = self.text.pop() {
            if !c.is_whitespace() {
                word.insert(0, c);
            } else {
                self.text.push(c);
                break;
            }
        }

        word
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.text.len()
    }
}

impl From<InputText> for String {
    fn from(value: InputText) -> Self {
        value.text
    }
}

pub fn correct_input_naive(
    expected: &str,
    inputs: &[Input],
) -> (Vec<usize>, Vec<InputKind>, String, bool) {
    let mut text = InputText::default();
    let chars = expected.chars().collect_vec();
    let mut positions = Vec::<usize>::new();
    let mut kinds = Vec::<InputKind>::new();

    for input in inputs {
        match input {
            Input::Character(c) => {
                positions.push(text.cursor());
                if let Some(expected_c) = chars.get(text.cursor()) {
                    if expected_c == c {
                        kinds.push(InputKind::Correct);
                    } else {
                        kinds.push(InputKind::Incorrect);
                    }
                } else {
                    kinds.push(InputKind::Additional);
                }
                text.character(*c);
            }
            Input::DeleteLetter => {
                text.delete_letter();
            }
            Input::DeleteWord => {
                text.delete_word();
            }
        }
    }

    let position = text.cursor();

    for p in position..expected.len() {
        positions.push(p);
        kinds.push(InputKind::Missed);
    }

    (positions, kinds, text.into(), position == expected.len())
}

pub fn correct_input_words(
    expected: &str,
    inputs: &[Input],
) -> (Vec<usize>, Vec<InputKind>, String, bool) {
    let mut text = InputText::default();
    let chars = expected.chars().collect_vec();
    let mut positions = Vec::<usize>::new();
    let mut kinds = Vec::<InputKind>::new();
    let mut expected_pos = 0usize;
    // (pressed position, expected space index) for each typed whitespace
    let mut space_jumps = Vec::<(usize, usize)>::new();

    for input in inputs {
        match input {
            Input::Character(c) => {
                let c = *c;

                if c.is_whitespace() {
                    let pressed = expected_pos;

                    if let Some(&expected_c) = chars.get(expected_pos) {
                        if expected_c == c {
                            positions.push(expected_pos);
                            kinds.push(InputKind::Correct);
                            space_jumps.push((pressed, pressed));
                            expected_pos += 1;
                        } else if !expected_c.is_whitespace() {
                            while chars
                                .get(expected_pos)
                                .is_some_and(|c1| !c1.is_whitespace())
                            {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Missed);
                                expected_pos += 1;
                            }

                            while chars
                                .get(expected_pos)
                                .is_some_and(|c1| c1.is_whitespace() && *c1 != c)
                            {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Missed);
                                expected_pos += 1;
                            }

                            let space_position = expected_pos;
                            if let Some(&found_c) = chars.get(expected_pos) {
                                if found_c == c {
                                    positions.push(expected_pos);
                                    kinds.push(InputKind::Correct);
                                    expected_pos += 1;
                                } else {
                                    positions.push(expected_pos);
                                    kinds.push(InputKind::Incorrect);
                                    expected_pos += 1;
                                }
                                space_jumps.push((pressed, space_position));
                            } else {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Additional);
                                space_jumps.push((pressed, pressed));
                            }
                        } else {
                            positions.push(expected_pos);
                            kinds.push(InputKind::Incorrect);
                            expected_pos += 1;
                            space_jumps.push((pressed, pressed));
                        }
                    } else {
                        positions.push(expected_pos);
                        kinds.push(InputKind::Additional);
                        space_jumps.push((pressed, pressed));
                    }
                } else if let Some(&expected_c) = chars.get(expected_pos) {
                    if expected_c == c {
                        positions.push(expected_pos);
                        kinds.push(InputKind::Correct);
                        expected_pos += 1;
                    } else {
                        positions.push(expected_pos);
                        kinds.push(InputKind::Incorrect);
                        expected_pos += 1;
                    }
                } else {
                    positions.push(expected_pos);
                    kinds.push(InputKind::Additional);
                }

                text.character(c);
            }
            Input::DeleteLetter => {
                let removed = text.delete_letter();

                let mut align_remove = 1;
                if removed.is_some_and(char::is_whitespace) {
                    if let Some((pressed, space_position)) = space_jumps.pop() {
                        align_remove += space_position.saturating_sub(pressed);
                        expected_pos = pressed;
                    }
                } else if expected_pos > 0 {
                    expected_pos -= 1;
                }

                let new_len = kinds.len().saturating_sub(align_remove);
                kinds.truncate(new_len);
                positions.truncate(new_len);
            }
            Input::DeleteWord => {
                let removed = text.delete_word();

                let mut rewind_to = None;
                for c in removed.chars().rev() {
                    let mut align_remove = 1;
                    if c.is_whitespace() {
                        if let Some((pressed, space_position)) = space_jumps.pop() {
                            align_remove += space_position.saturating_sub(pressed);
                            rewind_to = Some(pressed);
                        }
                    }
                    let new_len = kinds.len().saturating_sub(align_remove);
                    kinds.truncate(new_len);
                    positions.truncate(new_len);
                }

                expected_pos = if let Some(pressed) = rewind_to {
                    pressed
                } else {
                    space_jumps
                        .last()
                        .map(|&(_, space_position)| space_position + 1)
                        .unwrap_or(0)
                };
            }
        }
    }

    for p in expected_pos..chars.len() {
        positions.push(p);
        kinds.push(InputKind::Missed);
    }

    let typed: String = text.into();
    let is_done = expected_pos == chars.len()
        && typed.chars().count() <= expected_pos
        && !(typed != expected && typed.chars().all(char::is_whitespace));

    (positions, kinds, typed, is_done)
}

pub fn output_text<'a>(
    positions: &[usize],
    corrections: &[InputKind],
    typed: &'a str,
) -> Vec<(InputKind, &'a str)> {
    assert_eq!(positions.len(), corrections.len());

    let mut errors = Vec::<InputKind>::new();
    errors.resize(typed.len(), InputKind::Missed);

    for (&position, &correction) in positions.iter().zip(corrections.iter()) {
        if position < errors.len() {
            errors[position] = correction;
        }
    }

    let mut output = Vec::<(InputKind, &str)>::new();
    let mut group_kind = InputKind::Correct;
    let mut group_start = 0;

    for (position, kind) in errors.into_iter().enumerate() {
        if group_kind != kind {
            if group_start < position {
                output.push((group_kind, &typed[group_start..position]));
            }
            group_kind = kind;
            group_start = position;
        }
    }

    if group_start < typed.len() {
        output.push((group_kind, &typed[group_start..]));
    }

    output
}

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

fn keypresses_each_second(timestamps: &[Instant]) -> Vec<usize> {
    let mut iter = timestamps.iter();
    if let Some(first) = iter.next() {
        let mut history = Vec::<usize>::new();
        let mut start = *first;
        let mut count = 1;

        for &time in iter {
            if (time - start).as_secs_f64() >= 1.0 {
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

pub fn consistency_by_second(timestamps: &[Instant]) -> f64 {
    let history = keypresses_each_second(timestamps);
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
    use super::*;

    macro_rules! inputs {
        (@single $c:literal) => {
            inputs!(@literal $c)
        };
        (@single delete_letter) => { vec![Input::DeleteLetter] };
        (@single delete_word) => { vec![Input::DeleteWord] };

        (@literal $s:expr) => {{
            let s: &str = $s;
            s.chars().map(Input::Character).collect::<Vec<_>>()
        }};

        () => {
            Vec::<Input>::new()
        };

        ($($input:tt),* $(,)?) => {{
            let mut result = Vec::new();
            $(
                result.extend(inputs!(@single $input));
            )*
            result
        }};
    }

    macro_rules! correction {
        () => {
            Vec::<InputKind>::new()
        };

        ($($symbol:tt)*) => {
            vec![
                $(
                    match stringify!($symbol) {
                        "&" => InputKind::Incorrect,
                        "+" => InputKind::Additional,
                        "-" => InputKind::Missed,
                        _ => InputKind::Correct,
                    }
                ),*
            ]
        };
    }

    macro_rules! timestamps {
        () => {{
            let start = Instant::now();
            vec![start]
        }};

        (@build_durations $durations:ident) => {};

        (@build_durations $durations:ident, $count:literal * $duration:literal $(, $($rest:tt)*)?) => {
            for _ in 0..$count {
                $durations.push($duration);
            }
            timestamps!(@build_durations $durations $(, $($rest)*)?);
        };

        (@build_durations $durations:ident, $duration:literal $(, $($rest:tt)*)?) => {
            $durations.push($duration);
            timestamps!(@build_durations $durations $(, $($rest)*)?);
        };

        ($($input:tt)*) => {{
            let start = Instant::now();
            let mut durations = Vec::new();
            timestamps!(@build_durations durations, $($input)*);
            let mut result = vec![start];
            let mut current = start;
            for duration in durations {
                current += Duration::from_millis(duration);
                result.push(current);
            }
            result
        }};
    }

    #[test]
    fn test_timestamps_macro() {
        let ts1 = timestamps![100, 200, 300];
        assert_eq!(ts1.len(), 4); // start + 3 durations

        let ts2 = timestamps![4 * 200];
        assert_eq!(ts2.len(), 5); // start + 4 durations

        let ts3 = timestamps![2 * 100, 500, 3 * 50];
        assert_eq!(ts3.len(), 7); // start + 2 + 1 + 3 durations
    }

    mod correct_input_naive {
        use super::*;

        macro_rules! test_cases  {
            ($($name:ident: $value:expr,)*) => {
            $(
                #[test]
                fn $name() {
                    let (expected_text, inputs, expected_kinds, expected_output, expected_done): (&str, Vec<Input>, Vec<InputKind>, &str, bool) = $value;
                    let (_, kinds, output, is_done) = correct_input_naive(expected_text, &inputs);
                    assert_eq!(expected_kinds, kinds);
                    assert_eq!(expected_output, &output);
                    assert_eq!(expected_done, is_done);
                }
            )*
            }
        }

        test_cases! {
            empty_input: (
                "hello",
                inputs![],
                correction![- - - - -],
                "",
                false
            ),

            correct_simple: (
                "hello",
                inputs!["hello"],
                correction![h e l l o],
                "hello",
                true
            ),

            incorrect_simple: (
                "hello",
                inputs!["hxlyo"],
                correction![h & l & o],
                "hxlyo",
                true
            ),

            additional_simple: (
                "hello",
                inputs!["hellor"],
                correction![h e l l o +],
                "hellor",
                false
            ),

            with_delete_letter: (
                "hello",
                inputs!["hx", delete_letter, "el"],
                correction![h & e l - -],
                "hel",
                false
            ),

            empty_input_with_delete_letter: (
                "",
                inputs![delete_letter],
                correction![],
                "",
                true
            ),

            with_delete_word: (
                "hello world",
                inputs!["hello wx", delete_word, "wo"],
                correction![h e l l o _ w & w o - - -],
                "hello wo",
                false
            ),

            empty_input_with_delete_word: (
                "",
                inputs![delete_word],
                correction![],
                "",
                true
            ),

            with_delete_word_with_double_space_before: (
                "hello world",
                inputs!["hello  w", delete_word, delete_letter, "wo"],
                correction![h e l l o _ & & w o - - -],
                "hello wo",
                false
            ),

            with_delete_word_with_double_space_after: (
                "hello",
                inputs!["hello  ", delete_word],
                correction![h e l l o + + - - - - -],
                "",
                false
            ),

            delete_word_from_beginning: (
                "test word",
                inputs!["tesx", delete_word, "test"],
                correction![t e s & t e s t - - - - -],
                "test",
                false
            ),
        }
    }

    mod correct_input_words {
        use super::*;

        macro_rules! test_cases  {
            ($($name:ident: $value:expr,)*) => {
            $(
                #[test]
                fn $name() {
                    let (expected_text, inputs, expected_kinds, expected_output, expected_done): (&str, Vec<Input>, Vec<InputKind>, &str, bool) = $value;
                    let (positions, kinds, output, is_done) = correct_input_words(expected_text, &inputs);
                    assert_eq!(positions.len(), kinds.len());
                    assert_eq!(expected_kinds, kinds);
                    assert_eq!(expected_output, &output);
                    assert_eq!(expected_done, is_done);
                }
            )*
            }
        }

        test_cases! {
            empty_input: (
                "hello",
                inputs![],
                correction![- - - - -],
                "",
                false
            ),

            correct_simple: (
                "hello",
                inputs!["hello"],
                correction![h e l l o],
                "hello",
                true
            ),

            incorrect_simple: (
                "hello",
                inputs!["hxlyo"],
                correction![h & l & o],
                "hxlyo",
                true
            ),

            additional_simple: (
                "hello",
                inputs!["hellor"],
                correction![h e l l o +],
                "hellor",
                false
            ),

            with_delete_letter: (
                "hello",
                inputs!["hx", delete_letter, "el"],
                correction![h e l - -],
                "hel",
                false
            ),

            empty_input_with_delete_letter: (
                "",
                inputs![delete_letter],
                correction![],
                "",
                true
            ),

            with_delete_word: (
                "hello world",
                inputs!["hello wx", delete_word, "wo"],
                correction![h e l l o _ w o - - -],
                "hello wo",
                false
            ),

            empty_input_with_delete_word: (
                "",
                inputs![delete_word],
                correction![],
                "",
                true
            ),

            delete_word_from_beginning: (
                "test word",
                inputs!["tesx", delete_word, "test"],
                correction![t e s t - - - - -],
                "test",
                false
            ),

            skip_word_with_space: (
                "one two",
                inputs!["on two"],
                correction![o n - _ t w o],
                "on two",
                true,
            ),

            skip_word_with_other_whitespace: (
                "one\ttwo",
                inputs!["on "],
                correction![o n - - & - -],
                "on ",
                false
            ),

            skip_word_with_delete_word: (
                "one two three",
                inputs!["on twp", delete_word, "two three"],
                correction![o n - _ t w o _ t h r e e],
                "on two three",
                true,
            ),

            space_skips_final_character: (
                "abc",
                inputs!["ab "],
                correction![a b - +],
                "ab ",
                true,
            ),

            word_skip_does_not_finish_early: (
                "one two",
                inputs!["  "],
                correction![- - - _ - - - +],
                "  ",
                false,
            ),

            corrected_text_after_skip: (
                "one two",
                inputs!["on ", delete_letter, "e two"],
                correction![o n e _ t w o],
                "one two",
                true,
            ),

            delete_correct_space: (
                "hello world",
                inputs!["hello ", delete_letter],
                correction![h e l l o - - - - - -],
                "hello",
                false,
            ),

            delete_wrong_whitespace: (
                "one\ttwo",
                inputs!["on ", delete_letter],
                correction![o n - - - - -],
                "on",
                false,
            ),

            delete_additional_space_after_skip: (
                "abc",
                inputs!["ab ", delete_letter],
                correction![a b - -],
                "ab",
                false,
            ),

            delete_past_end_space: (
                "abc",
                inputs!["ab ", delete_letter, "c"],
                correction![a b - c],
                "abc",
                true,
            ),

            delete_leading_skip_space: (
                "one two",
                inputs![" ", delete_letter],
                correction![- - - - - - -],
                "",
                false,
            ),

            delete_word_past_end_space: (
                "abc",
                inputs!["ab ", delete_word],
                correction![a -],
                "",
                false,
            ),
        }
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
                correction![],
                correct: 0,
                incorrect: 0,
                additional: 0,
                missed: 0
            ),

            single_correct: (
                correction![c],
                correct: 1,
                incorrect: 0,
                additional: 0,
                missed: 0
            ),

            single_incorrect: (
                correction![&],
                correct: 0,
                incorrect: 1,
                additional: 0,
                missed: 0
            ),

            single_additional: (
                correction![+],
                correct: 0,
                incorrect: 0,
                additional: 1,
                missed: 0
            ),

            single_missed: (
                correction![-],
                correct: 0,
                incorrect: 0,
                additional: 0,
                missed: 1
            ),

            mixed_input: (
                correction![c c & + - - c],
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
        use std::time::{Duration, Instant};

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
        use std::time::{Duration, Instant};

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
        use std::time::{Duration, Instant};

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
        use std::time::{Duration, Instant};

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
            varying_speed: (timestamps![4 * 400, 800, 6 * 100], 0.54),
            two_seconds_equal_speed: (timestamps![3 * 100], 0.0),
        }
    }

    mod keypresses_each_second {
        use super::*;
        use std::time::{Duration, Instant};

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
