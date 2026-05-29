use itertools::Itertools;

use crate::input::{Input, InputKind};

#[derive(Default)]
struct InputText {
    text: String,
}

impl InputText {
    fn character(&mut self, c: char) {
        self.text.push(c);
    }

    fn delete_letter(&mut self) -> Option<char> {
        self.text.pop()
    }

    fn delete_word(&mut self) -> String {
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

    fn cursor(&self) -> usize {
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
                } else {
                    expected_pos = expected_pos.saturating_sub(1);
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

#[cfg(test)]
mod tests {
    use crate::{inputs, kinds};
    use crate::input::{Input, InputKind};

    use super::{correct_input_naive, correct_input_words};

    mod correct_input_naive {
        use super::*;

        macro_rules! test_cases {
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
                kinds![- - - - -],
                "",
                false
            ),

            correct_simple: (
                "hello",
                inputs!["hello"],
                kinds![h e l l o],
                "hello",
                true
            ),

            incorrect_simple: (
                "hello",
                inputs!["hxlyo"],
                kinds![h & l & o],
                "hxlyo",
                true
            ),

            additional_simple: (
                "hello",
                inputs!["hellor"],
                kinds![h e l l o +],
                "hellor",
                false
            ),

            with_delete_letter: (
                "hello",
                inputs!["hx", delete_letter, "el"],
                kinds![h & e l - -],
                "hel",
                false
            ),

            empty_input_with_delete_letter: (
                "",
                inputs![delete_letter],
                kinds![],
                "",
                true
            ),

            with_delete_word: (
                "hello world",
                inputs!["hello wx", delete_word, "wo"],
                kinds![h e l l o _ w & w o - - -],
                "hello wo",
                false
            ),

            empty_input_with_delete_word: (
                "",
                inputs![delete_word],
                kinds![],
                "",
                true
            ),

            with_delete_word_with_double_space_before: (
                "hello world",
                inputs!["hello  w", delete_word, delete_letter, "wo"],
                kinds![h e l l o _ & & w o - - -],
                "hello wo",
                false
            ),

            with_delete_word_with_double_space_after: (
                "hello",
                inputs!["hello  ", delete_word],
                kinds![h e l l o + + - - - - -],
                "",
                false
            ),

            delete_word_from_beginning: (
                "test word",
                inputs!["tesx", delete_word, "test"],
                kinds![t e s & t e s t - - - - -],
                "test",
                false
            ),
        }
    }

    mod correct_input_words {
        use super::*;

        macro_rules! test_cases {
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
                kinds![- - - - -],
                "",
                false
            ),

            correct_simple: (
                "hello",
                inputs!["hello"],
                kinds![h e l l o],
                "hello",
                true
            ),

            incorrect_simple: (
                "hello",
                inputs!["hxlyo"],
                kinds![h & l & o],
                "hxlyo",
                true
            ),

            additional_simple: (
                "hello",
                inputs!["hellor"],
                kinds![h e l l o +],
                "hellor",
                false
            ),

            with_delete_letter: (
                "hello",
                inputs!["hx", delete_letter, "el"],
                kinds![h e l - -],
                "hel",
                false
            ),

            empty_input_with_delete_letter: (
                "",
                inputs![delete_letter],
                kinds![],
                "",
                true
            ),

            with_delete_word: (
                "hello world",
                inputs!["hello wx", delete_word, "wo"],
                kinds![h e l l o _ w o - - -],
                "hello wo",
                false
            ),

            empty_input_with_delete_word: (
                "",
                inputs![delete_word],
                kinds![],
                "",
                true
            ),

            delete_word_from_beginning: (
                "test word",
                inputs!["tesx", delete_word, "test"],
                kinds![t e s t - - - - -],
                "test",
                false
            ),

            skip_word_with_space: (
                "one two",
                inputs!["on two"],
                kinds![o n - _ t w o],
                "on two",
                true,
            ),

            skip_word_with_other_whitespace: (
                "one\ttwo",
                inputs!["on "],
                kinds![o n - - & - -],
                "on ",
                false
            ),

            skip_word_with_delete_word: (
                "one two three",
                inputs!["on twp", delete_word, "two three"],
                kinds![o n - _ t w o _ t h r e e],
                "on two three",
                true,
            ),

            space_skips_final_character: (
                "abc",
                inputs!["ab "],
                kinds![a b - +],
                "ab ",
                true,
            ),

            word_skip_does_not_finish_early: (
                "one two",
                inputs!["  "],
                kinds![- - - _ - - - +],
                "  ",
                false,
            ),

            corrected_text_after_skip: (
                "one two",
                inputs!["on ", delete_letter, "e two"],
                kinds![o n e _ t w o],
                "one two",
                true,
            ),

            delete_correct_space: (
                "hello world",
                inputs!["hello ", delete_letter],
                kinds![h e l l o - - - - - -],
                "hello",
                false,
            ),

            delete_wrong_whitespace: (
                "one\ttwo",
                inputs!["on ", delete_letter],
                kinds![o n - - - - -],
                "on",
                false,
            ),

            delete_additional_space_after_skip: (
                "abc",
                inputs!["ab ", delete_letter],
                kinds![a b - -],
                "ab",
                false,
            ),

            delete_past_end_space: (
                "abc",
                inputs!["ab ", delete_letter, "c"],
                kinds![a b - c],
                "abc",
                true,
            ),

            delete_leading_skip_space: (
                "one two",
                inputs![" ", delete_letter],
                kinds![- - - - - - -],
                "",
                false,
            ),

            delete_word_past_end_space: (
                "abc",
                inputs!["ab ", delete_word],
                kinds![a -],
                "",
                false,
            ),
        }
    }
}
