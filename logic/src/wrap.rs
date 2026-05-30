use std::ops::Range;

use unicode_width::UnicodeWidthStr;

use crate::text::is_whitespace_grapheme;

fn grapheme_width(g: &str) -> usize {
    g.width()
}

fn width_after_whitespace(graphemes: &[&str], mut i: usize) -> usize {
    while i < graphemes.len() && is_whitespace_grapheme(graphemes[i]) {
        i += 1;
    }
    let word_start = i;
    while i < graphemes.len() && !is_whitespace_grapheme(graphemes[i]) {
        i += 1;
    }
    graphemes[word_start..i]
        .iter()
        .map(|g| grapheme_width(g))
        .sum()
}

/// Grapheme index ranges for each visual row (end is exclusive).
pub fn wrap_line_ranges(graphemes: &[&str], width: u16, trim: bool) -> Vec<Range<usize>> {
    if width == 0 || graphemes.is_empty() {
        return std::iter::once(0..graphemes.len()).collect();
    }

    let max_width = width as usize;
    let mut ranges = Vec::new();
    let mut i = 0;

    while i < graphemes.len() {
        if trim {
            while i < graphemes.len() && is_whitespace_grapheme(graphemes[i]) {
                i += 1;
            }
            if i >= graphemes.len() {
                break;
            }
        }

        let line_start = i;
        let mut line_width = 0;
        let mut last_break = None;

        while i < graphemes.len() {
            let w = grapheme_width(graphemes[i]);
            if line_width + w > max_width {
                let break_at = last_break
                    .filter(|&b| b > line_start)
                    .unwrap_or(i);

                if break_at <= line_start {
                    i += 1;
                    ranges.push(line_start..i);
                } else {
                    ranges.push(line_start..break_at);
                    i = break_at;
                }
                break;
            }

            if is_whitespace_grapheme(graphemes[i]) {
                last_break = Some(i);
                let next_width = width_after_whitespace(graphemes, i + 1);
                if next_width > 0 && line_width + w + next_width > max_width && line_width > 0 {
                    ranges.push(line_start..i);
                    break;
                }
            }
            line_width += w;
            i += 1;
        }

        if i >= graphemes.len() && line_start < graphemes.len() && ranges.last().is_none_or(|r| r.end <= line_start) {
            ranges.push(line_start..graphemes.len());
        }
    }

    if ranges.is_empty() {
        std::iter::once(0..0).collect()
    } else {
        ranges
    }
}

/// Grapheme index where each visual row starts.
pub fn wrap_line_starts(ranges: &[Range<usize>]) -> Vec<usize> {
    if ranges.is_empty() {
        vec![0]
    } else {
        ranges.iter().map(|r| r.start).collect()
    }
}

/// Grapheme index where each visual row starts (computed from [`wrap_line_ranges`]).
pub fn wrap_line_starts_for_text(graphemes: &[&str], width: u16, trim: bool) -> Vec<usize> {
    wrap_line_starts(&wrap_line_ranges(graphemes, width, trim))
}

/// `(column, row)` in terminal cells relative to the text area origin (0-based).
pub fn cursor_cell(
    graphemes: &[&str],
    line_ranges: &[Range<usize>],
    cursor_grapheme: usize,
    width: u16,
) -> (u16, u16) {
    if width == 0 || line_ranges.is_empty() {
        return (0, 0);
    }

    let row = line_ranges
        .partition_point(|range| range.start <= cursor_grapheme)
        .saturating_sub(1);
    let range = &line_ranges[row];
    let col: usize = if cursor_grapheme <= range.start {
        0
    } else {
        let end = cursor_grapheme.min(range.end);
        graphemes[range.start..end]
            .iter()
            .map(|g| grapheme_width(g))
            .sum()
    };

    (col as u16, row as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::graphemes;

    fn line_text(gs: &[&str], range: &Range<usize>) -> String {
        gs[range.start..range.end].concat()
    }

    #[test]
    fn single_line_fits() {
        let gs = graphemes("hello");
        let ranges = wrap_line_ranges(&gs, 10, true);
        assert_eq!(ranges, vec![0..5]);
    }

    #[test]
    fn wraps_at_space() {
        let gs = graphemes("hello world");
        let ranges = wrap_line_ranges(&gs, 6, true);
        assert_eq!(ranges.len(), 2);
        assert_eq!(line_text(&gs, &ranges[0]), "hello");
        assert_eq!(line_text(&gs, &ranges[1]), "world");
    }

    #[test]
    fn hard_breaks_long_word() {
        let gs = graphemes("abcdef");
        let ranges = wrap_line_ranges(&gs, 3, true);
        assert_eq!(ranges, vec![0..3, 3..6]);
        assert_eq!(line_text(&gs, &ranges[0]), "abc");
        assert_eq!(line_text(&gs, &ranges[1]), "def");
    }

    #[test]
    fn trim_skips_leading_whitespace_on_continuation() {
        let gs = graphemes("hello  world");
        let ranges = wrap_line_ranges(&gs, 6, true);
        assert_eq!(ranges.len(), 2);
        assert_eq!(line_text(&gs, &ranges[1]), "world");
    }

    #[test]
    fn cursor_at_start_mid_line_and_end() {
        let gs = graphemes("abcdef");
        let ranges = wrap_line_ranges(&gs, 3, true);
        assert_eq!(cursor_cell(&gs, &ranges, 0, 3), (0, 0));
        assert_eq!(cursor_cell(&gs, &ranges, 2, 3), (2, 0));
        assert_eq!(cursor_cell(&gs, &ranges, 3, 3), (0, 1));
        assert_eq!(cursor_cell(&gs, &ranges, 6, 3), (3, 1));
    }

    #[test]
    fn wide_grapheme_advances_column() {
        let gs = graphemes("你");
        assert_eq!(cursor_cell(&gs, &[0..1], 1, 10), (2, 0));
    }

    #[test]
    fn empty_width_degenerate() {
        let gs = graphemes("hi");
        assert_eq!(wrap_line_ranges(&gs, 0, true), vec![0..2]);
        assert_eq!(cursor_cell(&gs, &[0..2], 1, 0), (0, 0));
    }
}
