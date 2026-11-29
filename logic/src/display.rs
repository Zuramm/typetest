use std::ops::Range;

use crate::correction::{correct_input_naive, output_text};
use crate::input::{Input, InputKind};
use crate::text::{grapheme_count, slice_from_grapheme};

/// What a frontend draws: the typed text followed by the untyped rest of the test, split into
/// runs by [`InputKind`]. The untyped rest is a trailing [`InputKind::Missed`] run.
pub struct DisplayParts {
    pub text: String,
    /// Grapheme index of the cursor in `text`, i.e. the end of the typed part.
    pub cursor_grapheme: usize,
    /// Byte ranges into `text`, in order and covering it completely.
    pub segments: Vec<(InputKind, Range<usize>)>,
}

pub fn build_display(test: &str, inputs: &[Input]) -> DisplayParts {
    let (positions, corrections, typed, _) = correct_input_naive(test, inputs);
    let cursor_grapheme = grapheme_count(&typed);
    let remainder = slice_from_grapheme(test, cursor_grapheme);
    let text = format!("{typed}{remainder}");

    let mut segments: Vec<(InputKind, Range<usize>)> = Vec::new();
    let mut byte_offset = 0;
    for (kind, segment) in output_text(&positions, &corrections, &typed) {
        let len = segment.len();
        segments.push((kind, byte_offset..byte_offset + len));
        byte_offset += len;
    }

    if !remainder.is_empty() {
        let start = typed.len();
        segments.push((InputKind::Missed, start..start + remainder.len()));
    }

    DisplayParts {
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
        let parts = build_display("abc", &[]);
        assert_eq!(parts.text, "abc");
        assert_eq!(parts.cursor_grapheme, 0);
        assert_eq!(segment_texts(&parts), vec![(InputKind::Missed, "abc")]);
    }

    #[test]
    fn typed_text_replaces_expected_up_to_cursor() {
        let parts = build_display("abcd", &inputs!["ax"]);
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
        let parts = build_display("äb", &inputs!["äb", delete_letter]);
        assert_eq!(parts.text, "äb");
        assert_eq!(parts.cursor_grapheme, 1);
        assert_eq!(
            segment_texts(&parts),
            vec![(InputKind::Correct, "ä"), (InputKind::Missed, "b")]
        );
    }
}
