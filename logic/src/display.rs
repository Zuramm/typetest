use std::ops::Range;

use crate::correction::{correct_input_naive, output_text, word_display};
use crate::input::{Input, InputKind};
use crate::input_policy::CorrectionMode;
use crate::text::{grapheme_count, slice_from_grapheme};

/// What a frontend draws: the typed text followed by the untyped rest of the test, split into
/// runs by [`InputKind`]. The untyped rest is a trailing [`InputKind::Missed`] run.
pub struct DisplayParts {
    pub text: String,
    /// Grapheme index of the cursor in `text`, i.e. the end of the typed part.
    pub cursor_grapheme: usize,
    /// Byte ranges into `text`, in order and covering it completely.
    pub segments: Vec<(InputKind, Range<usize>)>,
    /// For each grapheme of the test (and its end), the index of the grapheme in `text` that
    /// shows it, e.g. to put the pace caret there. The same index letter by letter; word by
    /// word, extra letters push the rest along.
    pub expected_index: Vec<usize>,
}

impl DisplayParts {
    /// Where the test's grapheme `index` is shown in `text`.
    pub fn shown_index(&self, index: usize) -> usize {
        self.expected_index
            .get(index)
            .or(self.expected_index.last())
            .copied()
            .unwrap_or(index)
    }
}

pub fn build_display(test: &str, inputs: &[Input], correction: CorrectionMode) -> DisplayParts {
    match correction {
        CorrectionMode::Letter => letter_display(test, inputs),
        CorrectionMode::Word => word_by_word_display(test, inputs),
    }
}

fn word_by_word_display(test: &str, inputs: &[Input]) -> DisplayParts {
    let display = word_display(test, inputs);
    let mut text = String::new();
    let mut segments: Vec<(InputKind, Range<usize>)> = Vec::new();
    for (kind, grapheme) in &display.graphemes {
        let start = text.len();
        text.push_str(grapheme);
        match segments.last_mut() {
            Some((last, range)) if last == kind => range.end = text.len(),
            _ => segments.push((*kind, start..text.len())),
        }
    }
    DisplayParts {
        text,
        cursor_grapheme: display.cursor,
        segments,
        expected_index: display.expected_index,
    }
}

fn letter_display(test: &str, inputs: &[Input]) -> DisplayParts {
    let (positions, corrections, typed, _) = correct_input_naive(test, inputs);
    let cursor_grapheme = grapheme_count(&typed);
    let remainder = slice_from_grapheme(test, cursor_grapheme);
    let expected_text = crate::text::normalize(test);
    let expected = crate::text::graphemes(&expected_text);

    let mut text = String::new();
    let mut segments: Vec<(InputKind, Range<usize>)> = Vec::new();
    let mut push = |kind: InputKind, grapheme: &str, text: &mut String| {
        let start = text.len();
        text.push_str(grapheme);
        match segments.last_mut() {
            Some((last, range)) if *last == kind => range.end = text.len(),
            _ => segments.push((kind, start..text.len())),
        }
    };
    let mut index = 0;
    for (kind, segment) in output_text(&positions, &corrections, &typed) {
        for grapheme in crate::text::graphemes(segment) {
            // A space typed for a letter would hide that letter; show the letter as wrong.
            let shown = match expected.get(index) {
                Some(letter)
                    if kind == InputKind::Incorrect
                        && crate::text::is_whitespace_grapheme(grapheme)
                        && !crate::text::is_whitespace_grapheme(letter) =>
                {
                    *letter
                }
                _ => grapheme,
            };
            push(kind, shown, &mut text);
            index += 1;
        }
    }
    if !remainder.is_empty() {
        push(InputKind::Missed, remainder, &mut text);
    }

    DisplayParts {
        expected_index: (0..=expected.len()).collect(),
        text,
        cursor_grapheme,
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs;

    fn segment_texts(parts: &DisplayParts) -> Vec<(InputKind, &str)> {
        parts
            .segments
            .iter()
            .map(|(kind, range)| (*kind, &parts.text[range.clone()]))
            .collect()
    }

    #[test]
    fn untouched_text_is_one_missed_run() {
        let parts = build_display("abc", &[], CorrectionMode::Letter);
        assert_eq!(parts.text, "abc");
        assert_eq!(parts.cursor_grapheme, 0);
        assert_eq!(segment_texts(&parts), vec![(InputKind::Missed, "abc")]);
    }

    #[test]
    fn typed_text_replaces_expected_up_to_cursor() {
        let parts = build_display("abcd", &inputs!["ax"], CorrectionMode::Letter);
        assert_eq!(parts.text, "axcd");
        assert_eq!(parts.cursor_grapheme, 2);
        assert_eq!(
            segment_texts(&parts),
            vec![
                (InputKind::Correct, "a"),
                (InputKind::Incorrect, "x"),
                (InputKind::Missed, "cd"),
            ]
        );
    }

    #[test]
    fn cursor_moves_back_after_delete() {
        let parts = build_display("äb", &inputs!["äb", delete_letter], CorrectionMode::Letter);
        assert_eq!(parts.text, "äb");
        assert_eq!(parts.cursor_grapheme, 1);
        assert_eq!(
            segment_texts(&parts),
            vec![(InputKind::Correct, "ä"), (InputKind::Missed, "b")]
        );
    }

    #[test]
    fn word_by_word_keeps_mistakes_in_their_word() {
        // "a" for "ab", then "cdx" for "cd": b shown as missed, x as extra, ef untouched.
        let parts = build_display("ab cd ef", &inputs!["a cdx"], CorrectionMode::Word);
        assert_eq!(parts.text, "ab cdx ef");
        assert_eq!(
            segment_texts(&parts),
            vec![
                (InputKind::Correct, "a"),
                (InputKind::Missed, "b"),
                (InputKind::Correct, " cd"),
                (InputKind::Additional, "x"),
                (InputKind::Missed, " ef"),
            ]
        );
        assert_eq!(parts.cursor_grapheme, 6);
        // The space after "cd" (test grapheme 5) is shown after the extra x.
        assert_eq!(parts.shown_index(5), 6);
        assert_eq!(parts.shown_index(8), 9);
    }

    #[test]
    fn a_wrong_space_shows_the_letter_it_hides() {
        let parts = build_display("the", &inputs!["t "], CorrectionMode::Letter);
        assert_eq!(parts.text, "the");
        assert_eq!(
            segment_texts(&parts),
            vec![(InputKind::Correct, "t"), (InputKind::Incorrect, "h"), (InputKind::Missed, "e")]
        );
        assert_eq!(parts.cursor_grapheme, 2);
    }

    #[test]
    fn letter_by_letter_index_is_the_same() {
        let parts = build_display("ab cd", &inputs!["ab"], CorrectionMode::Letter);
        assert_eq!(parts.shown_index(3), 3);
        assert_eq!(parts.shown_index(99), 5);
    }
}
