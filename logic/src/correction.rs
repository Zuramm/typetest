use itertools::Itertools;
use unicode_segmentation::UnicodeSegmentation;

use crate::input::{Input, InputKind};
use crate::input_text::{GraphemeCommit, InputText};
use crate::text::{grapheme_count, graphemes, is_whitespace_char, is_whitespace_grapheme, normalize};

fn expected_graphemes(expected: &str) -> (String, Vec<String>) {
    let expected = normalize(expected);
    let graphemes = expected
        .graphemes(true)
        .map(str::to_string)
        .collect_vec();
    (expected, graphemes)
}

fn compare_grapheme(expected: Option<&str>, typed: &str) -> InputKind {
    match expected {
        Some(exp) if exp == typed => InputKind::Correct,
        Some(_) => InputKind::Incorrect,
        None => InputKind::Additional,
    }
}

fn push_correction(
    positions: &mut Vec<usize>,
    kinds: &mut Vec<InputKind>,
    index: usize,
    commit: &GraphemeCommit,
    expected: &[String],
) {
    let kind = compare_grapheme(expected.get(index).map(String::as_str), commit.grapheme());
    match commit {
        GraphemeCommit::Added { .. } => {
            positions.push(index);
            kinds.push(kind);
        }
        GraphemeCommit::Updated { .. } => {
            if let Some(last) = kinds.last_mut() {
                *last = kind;
            } else {
                positions.push(index);
                kinds.push(kind);
            }
            if let Some(last_pos) = positions.last_mut() {
                *last_pos = index;
            }
        }
    }
}

pub fn correct_input_naive(
    expected: &str,
    inputs: &[Input],
) -> (Vec<usize>, Vec<InputKind>, String, bool) {
    let mut text = InputText::default();
    let (_expected, expected_graphemes) = expected_graphemes(expected);
    let mut positions = Vec::<usize>::new();
    let mut kinds = Vec::<InputKind>::new();

    for input in inputs {
        match input {
            Input::Character(c) => {
                let commit = text.append(*c);
                push_correction(
                    &mut positions,
                    &mut kinds,
                    commit.index(),
                    &commit,
                    &expected_graphemes,
                );
            }
            Input::DeleteLetter => {
                text.delete_letter();
            }
            Input::DeleteWord => {
                text.delete_word();
            }
        }
    }

    let position = text.grapheme_count();

    for p in position..expected_graphemes.len() {
        positions.push(p);
        kinds.push(InputKind::Missed);
    }

    (
        positions,
        kinds,
        text.into_text(),
        position == expected_graphemes.len(),
    )
}

struct WordReplay {
    positions: Vec<usize>,
    kinds: Vec<InputKind>,
    typed: String,
    expected_pos: usize,
    expected_graphemes: Vec<String>,
}

fn replay_input_words(expected: &str, inputs: &[Input]) -> WordReplay {
    let mut text = InputText::default();
    let (_expected, expected_graphemes) = expected_graphemes(expected);
    let mut positions = Vec::<usize>::new();
    let mut kinds = Vec::<InputKind>::new();
    let mut expected_pos = 0usize;
    let mut space_jumps = Vec::<(usize, usize)>::new();

    for input in inputs {
        match input {
            Input::Character(c) => {
                let c = *c;

                if is_whitespace_char(c) {
                    let pressed = expected_pos;

                    if let Some(expected_g) = expected_graphemes.get(expected_pos) {
                        let typed_space = c.to_string();
                        if expected_g == &typed_space {
                            positions.push(expected_pos);
                            kinds.push(InputKind::Correct);
                            space_jumps.push((pressed, pressed));
                            expected_pos += 1;
                        } else if !is_whitespace_grapheme(expected_g) {
                            while expected_graphemes
                                .get(expected_pos)
                                .is_some_and(|g| !is_whitespace_grapheme(g))
                            {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Missed);
                                expected_pos += 1;
                            }

                            while expected_graphemes.get(expected_pos).is_some_and(|g| {
                                is_whitespace_grapheme(g) && g != &typed_space
                            }) {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Missed);
                                expected_pos += 1;
                            }

                            let space_position = expected_pos;
                            if let Some(found_g) = expected_graphemes.get(expected_pos) {
                                if found_g == &typed_space {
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

                    text.append(c);
                } else {
                    let commit = text.append(c);
                    if commit.is_added() {
                        push_correction(
                            &mut positions,
                            &mut kinds,
                            expected_pos,
                            &commit,
                            &expected_graphemes,
                        );
                        if expected_graphemes.get(expected_pos).is_some() {
                            expected_pos += 1;
                        }
                    } else {
                        push_correction(
                            &mut positions,
                            &mut kinds,
                            commit.index(),
                            &commit,
                            &expected_graphemes,
                        );
                    }
                }
            }
            Input::DeleteLetter => {
                let removed = text.delete_letter();

                let mut align_remove = 1;
                if removed
                    .as_deref()
                    .is_some_and(is_whitespace_grapheme)
                {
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
                for g in removed.iter().rev() {
                    let mut align_remove = 1;
                    if is_whitespace_grapheme(g) {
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
                }
                .min(expected_graphemes.len());
            }
        }
    }

    WordReplay {
        positions,
        kinds,
        typed: text.into_text(),
        expected_pos,
        expected_graphemes,
    }
}

fn word_start_index(expected_graphemes: &[String], expected_pos: usize) -> usize {
    expected_graphemes[..expected_pos]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, g)| is_whitespace_grapheme(g))
        .map(|(i, _)| i + 1)
        .unwrap_or(0)
}

fn typed_current_word(typed: &str) -> String {
    let gs = graphemes(typed);
    let start = gs
        .iter()
        .enumerate()
        .rev()
        .find(|(_, g)| is_whitespace_grapheme(g))
        .map(|(i, _)| i + 1)
        .unwrap_or(0);
    gs[start..].iter().copied().collect()
}

fn expected_word_at(expected_graphemes: &[String], word_start: usize) -> String {
    expected_graphemes[word_start..]
        .iter()
        .take_while(|g| !is_whitespace_grapheme(g))
        .map(String::as_str)
        .collect()
}

/// Whether nothing has been typed yet for the in-progress word (since the last whitespace).
pub fn current_word_is_empty(expected: &str, inputs: &[Input]) -> bool {
    let replay = replay_input_words(expected, inputs);
    typed_current_word(&replay.typed).is_empty()
}

/// Whether the in-progress word (since the last whitespace) has errors.
pub fn current_word_has_errors(expected: &str, inputs: &[Input]) -> bool {
    let replay = replay_input_words(expected, inputs);
    let word_start = word_start_index(&replay.expected_graphemes, replay.expected_pos);

    let has_error_kinds = replay
        .positions
        .iter()
        .zip(replay.kinds.iter())
        .any(|(&pos, kind)| {
            pos >= word_start
                && pos < replay.expected_pos
                && matches!(kind, InputKind::Incorrect | InputKind::Missed)
        });
    if has_error_kinds {
        return true;
    }

    let typed_word = typed_current_word(&replay.typed);
    if typed_word.is_empty() {
        return false;
    }

    typed_word != expected_word_at(&replay.expected_graphemes, word_start)
}

/// Classification of the grapheme produced by pressing `c` (after normalization).
pub fn keystroke_kind(expected: &str, inputs: &[Input], c: char) -> Option<InputKind> {
    let mut trial = inputs.to_vec();
    trial.push(Input::Character(c));
    replay_input_words(expected, &trial).kinds.last().copied()
}

pub fn correct_input_words(
    expected: &str,
    inputs: &[Input],
) -> (Vec<usize>, Vec<InputKind>, String, bool) {
    let expected_normalized = normalize(expected);
    let mut replay = replay_input_words(expected, inputs);

    for p in replay.expected_pos..replay.expected_graphemes.len() {
        replay.positions.push(p);
        replay.kinds.push(InputKind::Missed);
    }

    let typed_grapheme_count = grapheme_count(&replay.typed);
    let is_done = replay.expected_pos == replay.expected_graphemes.len()
        && typed_grapheme_count <= replay.expected_pos
        && !(replay.typed != expected_normalized && replay.typed.chars().all(char::is_whitespace));

    (replay.positions, replay.kinds, replay.typed, is_done)
}

pub fn output_text<'a>(
    positions: &[usize],
    corrections: &[InputKind],
    typed: &'a str,
) -> Vec<(InputKind, &'a str)> {
    assert_eq!(positions.len(), corrections.len());

    let grapheme_ranges = graphemes(typed)
        .iter()
        .scan(0usize, |start, g| {
            let range = *start..*start + g.len();
            *start += g.len();
            Some(range)
        })
        .collect_vec();

    let mut errors = vec![InputKind::Missed; grapheme_ranges.len()];

    for (&position, &correction) in positions.iter().zip(corrections.iter()) {
        if position < errors.len() {
            errors[position] = correction;
        }
    }

    let mut output = Vec::<(InputKind, &str)>::new();
    let mut group_kind = InputKind::Correct;
    let mut group_start = 0;

    for (index, kind) in errors.into_iter().enumerate() {
        if group_kind != kind {
            if group_start < index {
                let start = grapheme_ranges[group_start].start;
                let end = grapheme_ranges[index].start;
                output.push((group_kind, &typed[start..end]));
            }
            group_kind = kind;
            group_start = index;
        }
    }

    if group_start < grapheme_ranges.len() {
        let start = grapheme_ranges[group_start].start;
        output.push((group_kind, &typed[start..]));
    }

    output
}

#[cfg(test)]
mod tests {
    use crate::{inputs, kinds};
    use crate::input::{Input, InputKind};

    use super::{correct_input_naive, correct_input_words, output_text};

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

            delete_word_on_mistake_at_word_start_keeps_previous_word: (
                "hello world",
                inputs!["hello x", delete_word],
                kinds![h e l l o _ & - - - - -],
                "hello ",
                false
            ),
        }

        #[test]
        fn multibyte_correct() {
            let (_, kinds, output, done) = correct_input_naive("café", &inputs!["café"]);
            assert_eq!(kinds, kinds![c a f e]);
            assert_eq!(output, "café");
            assert!(done);
        }

        #[test]
        fn decomposed_expected_precomposed_typed() {
            let (_, kinds, output, done) =
                correct_input_naive("e\u{0301}", &inputs!["é"]);
            assert_eq!(kinds, vec![InputKind::Correct]);
            assert_eq!(output, "é");
            assert!(done);
        }

        #[test]
        fn decomposed_entry_rescores_to_correct() {
            let mut input = inputs!["e"];
            input.push(Input::Character('\u{0301}'));
            let (_, kinds, output, done) = correct_input_naive("é", &input);
            assert_eq!(kinds, vec![InputKind::Correct]);
            assert_eq!(output, "é");
            assert!(done);
        }

        #[test]
        fn output_text_multibyte() {
            let (pos, kinds, typed, _) = correct_input_naive("é", &inputs!["é"]);
            let out = output_text(&pos, &kinds, &typed);
            assert_eq!(out, vec![(InputKind::Correct, "é")]);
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

        #[test]
        fn multibyte_with_output_text() {
            let (pos, kinds, typed, done) = correct_input_words("café", &inputs!["café"]);
            assert!(done);
            assert_eq!(output_text(&pos, &kinds, &typed), vec![(InputKind::Correct, "café")]);
        }

        #[test]
        fn mismatched_whitespace_marks_incorrect() {
            let (_, kinds, _, _) = correct_input_words("one\ttwo", &inputs!["one two"]);
            assert!(kinds.contains(&InputKind::Incorrect));
        }

        #[test]
        fn decomposed_entry_rescores_to_correct() {
            let mut input = inputs!["e"];
            input.push(Input::Character('\u{0301}'));
            let (_, kinds, output, done) = correct_input_words("é", &input);
            assert_eq!(kinds, vec![InputKind::Correct]);
            assert_eq!(output, "é");
            assert!(done);
        }
    }
}
