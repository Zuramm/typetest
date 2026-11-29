use std::ops::Range;

use logic::{
    correct_input_naive, cursor_cell, grapheme_count, graphemes, output_text, slice_from_grapheme,
    wrap_line_ranges, Input, InputKind,
};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub struct DisplayParts {
    pub text: String,
    pub cursor_grapheme: usize,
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

pub fn lines_for_wrap(parts: &DisplayParts, width: u16, style_for_kind: fn(InputKind) -> Style) -> Vec<Line<'static>> {
    let gs = graphemes(&parts.text);
    let line_ranges = wrap_line_ranges(&gs, width, true);

    // Wrap ranges are grapheme indices; segments and slicing are byte offsets.
    let byte_offsets: Vec<usize> = std::iter::once(0)
        .chain(gs.iter().scan(0, |offset, g| {
            *offset += g.len();
            Some(*offset)
        }))
        .collect();

    line_ranges
        .iter()
        .map(|range| byte_offsets[range.start]..byte_offsets[range.end])
        .map(|range| line_from_range(&parts.text, &parts.segments, &range, style_for_kind))
        .collect()
}

pub fn cursor_position(parts: &DisplayParts, width: u16) -> (u16, u16) {
    cell_position(parts, width, parts.cursor_grapheme)
}

/// Cell of the grapheme at `index` in the wrapped text, `None` past its end.
pub fn grapheme_cell(parts: &DisplayParts, width: u16, index: usize) -> Option<(u16, u16)> {
    (index < graphemes(&parts.text).len()).then(|| cell_position(parts, width, index))
}

fn cell_position(parts: &DisplayParts, width: u16, index: usize) -> (u16, u16) {
    let gs = graphemes(&parts.text);
    let line_ranges = wrap_line_ranges(&gs, width, true);
    cursor_cell(&gs, &line_ranges, index, width)
}

fn line_from_range(
    text: &str,
    segments: &[(InputKind, Range<usize>)],
    line_range: &Range<usize>,
    style_for_kind: fn(InputKind) -> Style,
) -> Line<'static> {
    let mut spans = Vec::new();
    let line_start = line_range.start;
    let line_end = line_range.end;

    for &(kind, ref segment_range) in segments {
        let overlap_start = line_start.max(segment_range.start);
        let overlap_end = line_end.min(segment_range.end);
        if overlap_start >= overlap_end {
            continue;
        }
        spans.push(Span::styled(
            text[overlap_start..overlap_end].to_owned(),
            style_for_kind(kind),
        ));
    }

    if spans.is_empty() {
        Line::from("")
    } else {
        Line::from(spans)
    }
}

/// Background of the cell under the pace caret.
pub const PACE_STYLE: Style = Style::new().bg(Color::DarkGray);

pub fn style_for_kind(kind: InputKind) -> Style {
    match kind {
        InputKind::Correct => Style::default(),
        InputKind::Incorrect | InputKind::Additional => {
            Style::default().fg(Color::Red).add_modifier(Modifier::UNDERLINED)
        }
        InputKind::Missed => Style::default().fg(Color::Magenta),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_texts(test: &str, width: u16) -> Vec<String> {
        let parts = build_display(test, &[]);
        lines_for_wrap(&parts, width, style_for_kind)
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn wraps_multibyte_text_at_word_boundaries() {
        let test = "Däumig nannte es „einfach unerhört“, dass die Parteiführung Männer";
        assert_eq!(
            line_texts(test, 20),
            vec!["Däumig nannte es", "„einfach unerhört“,", "dass die", "Parteiführung Männer"]
        );
    }
}
