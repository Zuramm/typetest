use itertools::Itertools;
use unicode_segmentation::UnicodeSegmentation;

use crate::input::{DeleteWord, DeleteWordMode, Input, InputKind};
use crate::input_text::{GraphemeCommit, InputText};
use crate::text::{
    grapheme_count, graphemes, is_whitespace_char, is_whitespace_grapheme, last_word_start,
    normalize,
};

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

/// Grapheme count of `typed` left after a delete-word.
fn delete_word_target(typed: &str, expected_graphemes: &[String], rule: DeleteWord) -> usize {
    match rule.mode {
        DeleteWordMode::Text => {
            grapheme_count(&typed[..last_word_start(typed, rule.stop_at_punctuation)])
        }
        DeleteWordMode::Expected => {
            expected_word_delete_start(typed, expected_graphemes, rule.stop_at_punctuation)
        }
    }
}

/// Start of the current expected word, as a typed grapheme index.
///
/// Typed and expected text are aligned by whitespace-separated word, then by position
/// inside the word, so a wrong letter count in an earlier word doesn't shift the target.
/// Trailing whitespace goes with the word before it. With `stop_at_punctuation`, the
/// typed word (and any typed whitespace after it) is measured against the expected word
/// and its trailing whitespace, so typed whitespace standing in for expected punctuation
/// (`80% ` for `80%, `) is deleted on its own.
fn expected_word_delete_start(
    typed: &str,
    expected_graphemes: &[String],
    stop_at_punctuation: bool,
) -> usize {
    let typed = graphemes(typed);
    let mut end = typed.len();
    while end > 0 && is_whitespace_grapheme(typed[end - 1]) {
        end -= 1;
    }
    let start = typed[..end]
        .iter()
        .rposition(|g| is_whitespace_grapheme(g))
        .map_or(0, |i| i + 1);
    if !stop_at_punctuation || start == end {
        return start;
    }

    let word_index = words(&typed[..start]).count();
    let word_starts = word_starts(expected_graphemes);
    let Some(&word_start) = word_starts.get(word_index).or(word_starts.last()) else {
        return start;
    };
    let chunk_end = word_starts
        .iter()
        .find(|&&i| i > word_start)
        .copied()
        .unwrap_or(expected_graphemes.len());
    let chunk = &expected_graphemes[word_start..chunk_end];

    let prefix: String = chunk[..(typed.len() - start).min(chunk.len())].concat();
    start + grapheme_count(&prefix[..last_word_start(&prefix, true)])
}

/// Whitespace-separated words of a grapheme sequence.
fn words<S: AsRef<str>>(graphemes: &[S]) -> impl Iterator<Item = &[S]> {
    graphemes
        .split(|g| is_whitespace_grapheme(g.as_ref()))
        .filter(|word| !word.is_empty())
}

/// Grapheme index where each whitespace-separated word starts.
fn word_starts<S: AsRef<str>>(graphemes: &[S]) -> Vec<usize> {
    (0..graphemes.len())
        .filter(|&i| {
            !is_whitespace_grapheme(graphemes[i].as_ref())
                && (i == 0 || is_whitespace_grapheme(graphemes[i - 1].as_ref()))
        })
        .collect()
}

/// Applies one input to the typed text. Returns the committed grapheme for a character.
fn apply_input(
    text: &mut InputText,
    input: &Input,
    expected_graphemes: &[String],
) -> Option<GraphemeCommit> {
    match input {
        Input::Character(c) => Some(text.append(*c)),
        Input::DeleteLetter => {
            text.delete_letter();
            None
        }
        Input::DeleteWord(rule) => {
            let target = delete_word_target(text.as_str(), expected_graphemes, *rule);
            text.truncate_graphemes(target);
            None
        }
    }
}

/// Typed grapheme index each input acted on, one per input: where a character landed, or
/// where a delete cut the typed text back to (its first deleted grapheme, or the text length
/// if nothing was deleted).
pub fn typed_positions(expected: &str, inputs: &[Input]) -> Vec<usize> {
    let mut text = InputText::default();
    let (_expected, expected_graphemes) = expected_graphemes(expected);
    inputs
        .iter()
        .map(|input| match apply_input(&mut text, input, &expected_graphemes) {
            Some(commit) => commit.index(),
            None => text.grapheme_count(),
        })
        .collect()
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
        if let Some(commit) = apply_input(&mut text, input, &expected_graphemes) {
            push_correction(
                &mut positions,
                &mut kinds,
                commit.index(),
                &commit,
                &expected_graphemes,
            );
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
    /// Every typed grapheme's verdict when it was typed (and the letters a space skipped), in
    /// typing order and never undone by deletes, like [`correct_input_naive`] reports them.
    log_positions: Vec<usize>,
    log_kinds: Vec<InputKind>,
    typed: String,
    expected_pos: usize,
    expected_graphemes: Vec<String>,
}

/// Alignment state before a typed grapheme was added, so deleting it restores exactly
/// what it consumed (one expected grapheme, a whole skipped word, or nothing past the end).
struct Step {
    expected_pos: usize,
    kinds_len: usize,
}

fn replay_input_words(expected: &str, inputs: &[Input]) -> WordReplay {
    let mut text = InputText::default();
    let (_expected, expected_graphemes) = expected_graphemes(expected);
    let mut positions = Vec::<usize>::new();
    let mut kinds = Vec::<InputKind>::new();
    let mut expected_pos = 0usize;
    let mut steps = Vec::<Step>::new();
    let mut log_positions = Vec::<usize>::new();
    let mut log_kinds = Vec::<InputKind>::new();

    let undo = |steps: &mut Vec<Step>,
                    positions: &mut Vec<usize>,
                    kinds: &mut Vec<InputKind>,
                    expected_pos: &mut usize| {
        let step = steps.pop().unwrap_or(Step {
            expected_pos: 0,
            kinds_len: 0,
        });
        *expected_pos = step.expected_pos;
        kinds.truncate(step.kinds_len);
        positions.truncate(step.kinds_len);
    };

    for input in inputs {
        match input {
            Input::Character(c) => {
                let c = *c;
                let step = Step {
                    expected_pos,
                    kinds_len: kinds.len(),
                };

                let commit = if is_whitespace_char(c) {
                    if let Some(expected_g) = expected_graphemes.get(expected_pos) {
                        let typed_space = c.to_string();
                        if expected_g == &typed_space {
                            positions.push(expected_pos);
                            kinds.push(InputKind::Correct);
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

                            if let Some(found_g) = expected_graphemes.get(expected_pos) {
                                positions.push(expected_pos);
                                kinds.push(if found_g == &typed_space {
                                    InputKind::Correct
                                } else {
                                    InputKind::Incorrect
                                });
                                expected_pos += 1;
                            } else {
                                positions.push(expected_pos);
                                kinds.push(InputKind::Additional);
                            }
                        } else {
                            positions.push(expected_pos);
                            kinds.push(InputKind::Incorrect);
                            expected_pos += 1;
                        }
                    } else {
                        positions.push(expected_pos);
                        kinds.push(InputKind::Additional);
                    }

                    text.append(c)
                } else {
                    let commit = text.append(c);
                    let at_word_end = expected_graphemes
                        .get(expected_pos)
                        .is_some_and(|g| is_whitespace_grapheme(g));
                    if commit.is_added() && at_word_end {
                        // A letter past the end of the word is extra and stays in this word,
                        // so the space after it still finds the next word.
                        positions.push(expected_pos);
                        kinds.push(InputKind::Additional);
                    } else if commit.is_added() {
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
                    commit
                };

                if commit.is_added() {
                    log_positions.extend_from_slice(&positions[step.kinds_len..]);
                    log_kinds.extend_from_slice(&kinds[step.kinds_len..]);
                    steps.push(step);
                } else if let (Some(&position), Some(&kind)) = (positions.last(), kinds.last()) {
                    // A combining mark changed the last grapheme.
                    if let (Some(last_position), Some(last_kind)) = (log_positions.last_mut(), log_kinds.last_mut()) {
                        *last_position = position;
                        *last_kind = kind;
                    }
                }
            }
            Input::DeleteLetter => {
                if text.delete_letter().is_some() {
                    undo(&mut steps, &mut positions, &mut kinds, &mut expected_pos);
                }
            }
            Input::DeleteWord(rule) => {
                let target = delete_word_target(text.as_str(), &expected_graphemes, *rule);
                for _ in 0..text.truncate_graphemes(target) {
                    undo(&mut steps, &mut positions, &mut kinds, &mut expected_pos);
                }
            }
        }
    }

    WordReplay {
        positions,
        kinds,
        log_positions,
        log_kinds,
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

/// The word-aligned counterpart of [`correct_input_naive`] for metrics and history: every
/// typed grapheme's verdict when it was typed (deleted ones included), the letters a space
/// skipped as missed, then the rest of the text as missed. Done once the last expected
/// grapheme is reached; extra letters at the very end are left to the caller to judge.
pub fn correct_input_words_log(
    expected: &str,
    inputs: &[Input],
) -> (Vec<usize>, Vec<InputKind>, String, bool) {
    let mut replay = replay_input_words(expected, inputs);
    for p in replay.expected_pos..replay.expected_graphemes.len() {
        replay.log_positions.push(p);
        replay.log_kinds.push(InputKind::Missed);
    }
    let is_done = replay.expected_pos == replay.expected_graphemes.len();
    (replay.log_positions, replay.log_kinds, replay.typed, is_done)
}

/// The text to show when typing word by word: each word as typed (right and wrong letters,
/// then extra ones), the letters a space skipped in place as missed, and the rest of the text
/// after the cursor.
pub struct WordDisplay {
    pub graphemes: Vec<(InputKind, String)>,
    /// Index into `graphemes` where the next letter goes.
    pub cursor: usize,
    /// For each expected grapheme (and the end), its index in `graphemes`.
    pub expected_index: Vec<usize>,
}

pub fn word_display(expected: &str, inputs: &[Input]) -> WordDisplay {
    let replay = replay_input_words(expected, inputs);
    let typed = graphemes(&replay.typed);
    let mut shown = Vec::new();
    let mut expected_index = vec![usize::MAX; replay.expected_graphemes.len() + 1];
    let mut typed_iter = typed.iter();
    for (&position, &kind) in replay.positions.iter().zip(&replay.kinds) {
        if kind != InputKind::Additional {
            if let Some(slot) = expected_index.get_mut(position) {
                if *slot == usize::MAX {
                    *slot = shown.len();
                }
            }
        }
        let grapheme = match kind {
            InputKind::Missed => replay.expected_graphemes[position].clone(),
            _ => typed_iter.next().map(|g| g.to_string()).unwrap_or_default(),
        };
        shown.push((kind, grapheme));
    }
    let cursor = shown.len();
    for (slot, grapheme) in expected_index
        .iter_mut()
        .zip(&replay.expected_graphemes)
        .skip(replay.expected_pos)
    {
        *slot = shown.len();
        shown.push((InputKind::Missed, grapheme.clone()));
    }
    let end = replay.expected_graphemes.len();
    expected_index[end] = shown.len();
    // Positions only an extra letter sat on map to the next shown one.
    for i in (0..end).rev() {
        if expected_index[i] == usize::MAX {
            expected_index[i] = expected_index[i + 1];
        }
    }
    WordDisplay {
        graphemes: shown,
        cursor,
        expected_index,
    }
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

    use super::{correct_input_naive, correct_input_words, output_text, typed_positions};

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

            delete_word_text_goes_back_to_whitespace: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word],
                kinds![c c c c c c c c c c c c & - - - - - - - - -],
                "say ",
                false
            ),

            delete_word_text_stops_at_typed_punctuation: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word_punct],
                kinds![c c c c c c c c c c c c & -],
                "say \"hello\")",
                false
            ),

            delete_word_expected: (
                "say \"hello\").",
                inputs!["say \"hellx", delete_word_expected],
                kinds![c c c c c c c c c & - - - - - - - - -],
                "say ",
                false
            ),

            delete_word_expected_stops_at_expected_punctuation: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word_expected_punct],
                kinds![c c c c c c c c c c c c & -],
                "say \"hello\")",
                false
            ),

            delete_word_expected_after_extra_letter_in_earlier_word: (
                "say \"hello\").",
                inputs!["saty \"hellx", delete_word_expected],
                kinds![c c & & & & & & c & & - - - - - - - -],
                "saty ",
                false
            ),

            delete_word_expected_whole_word_after_extra_letter_in_earlier_word: (
                "say \"hello\").",
                inputs!["saty \"hello\")x", delete_word_expected],
                kinds![c c & & & & & & c & & & & + - - - - - - - -],
                "saty ",
                false
            ),

            delete_word_expected_punctuation_after_extra_letter_in_earlier_word: (
                "say \"hello\").",
                inputs!["saty \"hello\")x", delete_word_expected_punct],
                kinds![c c & & & & & & c & & & & +],
                "saty \"hello\")",
                true
            ),

            delete_word_expected_trailing_whitespace_goes_with_word: (
                "hello world",
                inputs!["hello ", delete_word_expected],
                kinds![c c c c c c - - - - - - - - - - -],
                "",
                false
            ),

            delete_word_expected_whitespace_for_expected_punctuation: (
                "80%, x",
                inputs!["80% ", delete_word_expected_punct],
                kinds![c c c & - - -],
                "80%",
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

    mod word_mode {
        use super::*;
        use crate::correction::{correct_input_words_log, word_display};

        fn shown(expected: &str, inputs: &[Input]) -> (String, String, usize) {
            let display = word_display(expected, inputs);
            let text: String = display.graphemes.iter().map(|(_, g)| g.as_str()).collect();
            let marks: String = display
                .graphemes
                .iter()
                .map(|(kind, _)| match kind {
                    InputKind::Correct => '.',
                    InputKind::Incorrect => 'x',
                    InputKind::Additional => '+',
                    InputKind::Missed => '-',
                })
                .collect();
            (text, marks, display.cursor)
        }

        #[test]
        fn extra_letter_stays_in_its_word() {
            let (_, kinds, typed, done) = correct_input_words("ab cd", &inputs!["abx cd"]);
            assert_eq!(kinds, kinds![a b + _ c d]);
            assert_eq!(typed, "abx cd");
            assert!(!done);
            assert_eq!(shown("ab cd", &inputs!["abx cd"]), ("abx cd".into(), "..+...".into(), 6));
        }

        #[test]
        fn space_skips_the_rest_of_a_short_word() {
            // "a" for "ab": b is missed, the next word still lines up.
            assert_eq!(shown("ab cd", &inputs!["a c"]), ("ab cd".into(), ".-..-".into(), 4));
        }

        #[test]
        fn wrong_letters_stay_wrong_and_the_rest_waits() {
            assert_eq!(shown("ab cd", &inputs!["xb"]), ("xb cd".into(), "x.---".into(), 2));
        }

        #[test]
        fn expected_index_maps_text_positions_to_shown_ones() {
            let display = word_display("ab cd", &inputs!["abxx c"]);
            // a b + + _ c d: the space (expected 2) is shown at 4, c at 5, the end at 7.
            assert_eq!(display.expected_index, vec![0, 1, 4, 5, 6, 7]);
        }

        #[test]
        fn log_keeps_deleted_mistakes_like_letter_mode() {
            let (positions, kinds, typed, done) =
                correct_input_words_log("ab cd", &inputs!["x", delete_letter, "a c"]);
            // x (wrong, deleted), a, b skipped by the space, the space, c, then d still to type.
            assert_eq!(kinds, kinds![& a - _ c -]);
            assert_eq!(positions, vec![0, 0, 1, 2, 3, 4]);
            assert_eq!(typed, "a c");
            assert!(!done);
            assert!(correct_input_words_log("ab cd", &inputs!["a cd"]).3);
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
                kinds![a b -],
                "ab",
                false,
            ),

            delete_past_end_space: (
                "abc",
                inputs!["ab ", delete_letter, "c"],
                kinds![a b c],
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
                kinds![- - -],
                "",
                false,
            ),

            delete_word_removes_only_wrong_punctuation: (
                "hello, world",
                inputs!["hello.", delete_word_punct, ", world"],
                kinds![h e l l o , _ w o r l d],
                "hello, world",
                true,
            ),

            delete_word_removes_punctuation_with_space: (
                "hi, yo",
                inputs!["hi, ", delete_word_punct],
                kinds![h i - - - -],
                "hi",
                false,
            ),

            delete_word_keeps_contraction_whole: (
                "don't",
                inputs!["don'x", delete_word],
                kinds![- - - - -],
                "",
                false,
            ),

            delete_word_after_additional_letters: (
                "ab cd",
                inputs!["abxy", delete_word, "ab cd"],
                kinds![a b _ c d],
                "ab cd",
                true,
            ),

            delete_word_text_goes_back_to_whitespace: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word],
                kinds![s a y _ - - - - - - - - -],
                "say ",
                false,
            ),

            delete_word_text_stops_at_typed_punctuation: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word_punct],
                kinds![s a y _ q h e l l o q q -],
                "say \"hello\")",
                false,
            ),

            delete_word_expected: (
                "say \"hello\").",
                inputs!["say \"hellx", delete_word_expected],
                kinds![s a y _ - - - - - - - - -],
                "say ",
                false,
            ),

            delete_word_expected_stops_at_expected_punctuation: (
                "say \"hello\").",
                inputs!["say \"hello\")x", delete_word_expected_punct],
                kinds![s a y _ q h e l l o q q -],
                "say \"hello\")",
                false,
            ),

            delete_word_expected_on_mistake_keeps_word_before_punctuation: (
                "hello, world",
                inputs!["hello.", delete_word_expected_punct],
                kinds![h e l l o - - - - - - -],
                "hello",
                false,
            ),

            delete_word_expected_trailing_whitespace_goes_with_word: (
                "hello world",
                inputs!["hello ", delete_word_expected],
                kinds![- - - - - - - - - - -],
                "",
                false,
            ),

            delete_word_expected_whitespace_for_expected_punctuation: (
                "80%, x",
                inputs!["80% ", delete_word_expected_punct],
                kinds![_ _ _ - - -],
                "80%",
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

    mod typed_positions {
        use super::*;

        #[test]
        fn characters_land_at_their_typed_index() {
            assert_eq!(typed_positions("hello", &inputs!["hx"]), vec![0, 1]);
        }

        #[test]
        fn delete_letter_points_at_removed_grapheme() {
            assert_eq!(
                typed_positions("hello", &inputs!["hx", delete_letter, "e"]),
                vec![0, 1, 1, 1]
            );
        }

        #[test]
        fn delete_word_points_at_first_deleted_grapheme() {
            assert_eq!(
                typed_positions("one two", &inputs!["one tw", delete_word, "t"]),
                vec![0, 1, 2, 3, 4, 5, 4, 4]
            );
        }

        #[test]
        fn delete_on_empty_text_stays_at_zero() {
            assert_eq!(
                typed_positions("hi", &inputs![delete_letter, delete_word]),
                vec![0, 0]
            );
        }

        #[test]
        fn combining_mark_updates_previous_grapheme() {
            let mut input = inputs!["e"];
            input.push(Input::Character('\u{0301}'));
            input.extend(inputs!["x"]);
            assert_eq!(typed_positions("éx", &input), vec![0, 0, 1]);
        }
    }
}
