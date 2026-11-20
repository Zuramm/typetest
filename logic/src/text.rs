use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

pub fn normalize(s: &str) -> String {
    s.nfc().collect()
}

/// Replaces typographic symbols with their plain-keyboard equivalents, e.g. curly
/// quotes `“ ”` become `"`, dashes `– —` become `-` and `…` becomes `...`.
pub fn standardize_typography(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '“' | '”' | '„' | '‟' | '«' | '»' | '″' | '〝' | '〞' => out.push('"'),
            '‘' | '’' | '‚' | '‛' | '‹' | '›' | '′' => out.push('\''),
            '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => out.push('-'),
            '…' => out.push_str("..."),
            '\u{a0}' | '\u{2007}' | '\u{2009}' | '\u{200a}' | '\u{202f}' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

pub fn grapheme_count(s: &str) -> usize {
    s.graphemes(true).count()
}

pub fn graphemes(s: &str) -> Vec<&str> {
    s.graphemes(true).collect()
}

pub fn grapheme_at(s: &str, index: usize) -> Option<&str> {
    s.graphemes(true).nth(index)
}

pub fn grapheme_byte_range(s: &str, index: usize) -> Option<Range<usize>> {
    let mut start = 0usize;
    for (i, g) in s.graphemes(true).enumerate() {
        if i == index {
            return Some(start..start + g.len());
        }
        start += g.len();
    }
    None
}

pub fn slice_from_grapheme(s: &str, index: usize) -> &str {
    grapheme_byte_range(s, index)
        .map(|range| &s[range.start..])
        .unwrap_or("")
}

pub fn is_whitespace_grapheme(g: &str) -> bool {
    !g.is_empty() && g.chars().all(char::is_whitespace)
}

/// Whether a single keypress is word-submitting whitespace (same rule as [`is_whitespace_grapheme`]).
pub fn is_whitespace_char(c: char) -> bool {
    is_whitespace_grapheme(&c.to_string())
}

/// Byte index where the trailing word of `s` starts — what delete-word removes.
///
/// Trailing whitespace goes with the word before it. Without `stop_at_punctuation` a
/// word is everything back to the previous whitespace, so `"hello").` goes in one go.
/// With it, a word is a run of [UAX #29](https://unicode.org/reports/tr29/) word-like
/// segments (containing a letter or digit, so `don't` and `snake_case` stay whole), and
/// every punctuation grapheme is a word of its own, so `hello).` loses `.`, then `)`.
/// Numbers are words too: punctuation between digits is split off, so `1999,5` loses
/// `5` then `,`.
pub fn last_word_start(s: &str, stop_at_punctuation: bool) -> usize {
    let segments = word_segments(s);
    let mut i = segments.len();

    while i > 0 && is_whitespace_grapheme(segments[i - 1].1) {
        i -= 1;
    }

    if !stop_at_punctuation {
        while i > 0 && !is_whitespace_grapheme(segments[i - 1].1) {
            i -= 1;
        }
    } else if let Some(&(start, last)) = i.checked_sub(1).and_then(|j| segments.get(j)) {
        if !is_word_like(last) {
            let last_grapheme = last.graphemes(true).next_back().unwrap_or(last);
            return start + last.len() - last_grapheme.len();
        }
        while i > 0
            && !is_whitespace_grapheme(segments[i - 1].1)
            && is_word_like(segments[i - 1].1)
        {
            i -= 1;
        }
    }

    segments.get(i).map_or(s.len(), |&(start, _)| start)
}

/// UAX #29 word segments, with punctuation between digits (`1,000`, `3.14`) split
/// into its own segment.
fn word_segments(s: &str) -> Vec<(usize, &str)> {
    let mut segments = Vec::new();
    for (start, segment) in s.split_word_bound_indices() {
        let chars: Vec<(usize, char)> = segment.char_indices().collect();
        let mut piece_start = 0;
        for i in 1..chars.len().saturating_sub(1) {
            let (offset, c) = chars[i];
            if !c.is_alphanumeric() && chars[i - 1].1.is_numeric() && chars[i + 1].1.is_numeric() {
                let end = chars[i + 1].0;
                segments.push((start + piece_start, &segment[piece_start..offset]));
                segments.push((start + offset, &segment[offset..end]));
                piece_start = end;
            }
        }
        segments.push((start + piece_start, &segment[piece_start..]));
    }
    segments
}

fn is_word_like(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

pub fn remove_last_grapheme(text: &mut String) -> Option<String> {
    let count = grapheme_count(text);
    if count == 0 {
        return None;
    }

    let byte_start = text
        .graphemes(true)
        .take(count - 1)
        .map(str::len)
        .sum::<usize>();
    let removed = text[byte_start..].to_string();
    text.truncate(byte_start);
    Some(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_composes_decomposed_e_acute() {
        assert_eq!(normalize("e\u{0301}"), "é");
    }

    #[test]
    fn standardize_typography_replaces_symbols() {
        assert_eq!(
            standardize_typography("“Hi,” she said — it’s… fine"),
            "\"Hi,\" she said - it's... fine"
        );
        assert_eq!(standardize_typography("a\u{a0}b 1–2 „x“"), "a b 1-2 \"x\"");
    }

    #[test]
    fn standardize_typography_keeps_plain_text() {
        assert_eq!(standardize_typography("plain \"text\" - café"), "plain \"text\" - café");
    }

    #[test]
    fn grapheme_count_treats_composed_as_one() {
        assert_eq!(grapheme_count("é"), 1);
        assert_eq!(grapheme_count("e\u{0301}"), 1);
        assert_eq!(grapheme_count("café"), 4);
    }

    #[test]
    fn remove_last_grapheme_works() {
        let mut text = normalize("café");
        assert_eq!(super::remove_last_grapheme(&mut text).as_deref(), Some("é"));
        assert_eq!(text, "caf");
    }

    fn last_word(s: &str) -> &str {
        &s[last_word_start(s, true)..]
    }

    fn last_text_word(s: &str) -> &str {
        &s[last_word_start(s, false)..]
    }

    #[test]
    fn last_text_word_goes_back_to_whitespace() {
        assert_eq!(last_text_word("say \"hello\")."), "\"hello\").");
        assert_eq!(last_text_word("hello,"), "hello,");
        assert_eq!(last_text_word("one two  "), "two  ");
        assert_eq!(last_text_word("pi 3.14"), "3.14");
        assert_eq!(last_text_word("   "), "   ");
        assert_eq!(last_text_word("word"), "word");
    }

    #[test]
    fn last_word_splits_trailing_punctuation() {
        assert_eq!(last_word("hello,"), ",");
        assert_eq!(last_word("hello"), "hello");
        assert_eq!(last_word("(hello"), "hello");
        assert_eq!(last_word("one two"), "two");
    }

    #[test]
    fn last_word_includes_trailing_whitespace() {
        assert_eq!(last_word("one two  "), "two  ");
        assert_eq!(last_word("hello, "), ", ");
        assert_eq!(last_word("   "), "   ");
    }

    #[test]
    fn last_word_keeps_word_like_segments_whole() {
        assert_eq!(last_word("say don't"), "don't");
        assert_eq!(last_word("a snake_case"), "snake_case");
        assert_eq!(last_word("a café"), "café");
    }

    #[test]
    fn last_word_treats_numbers_as_words() {
        assert_eq!(last_word("in 1999,"), ",");
        assert_eq!(last_word("1999,5"), "5");
        assert_eq!(last_word("1999,"), ",");
        assert_eq!(last_word("pi 3.14"), "14");
        assert_eq!(last_word("pi 3."), ".");
        assert_eq!(last_word("1,2,3"), "3");
        assert_eq!(last_word("v2"), "v2");
    }

    #[test]
    fn last_word_stops_at_every_punctuation_grapheme() {
        assert_eq!(last_word("say \"hello\")."), ".");
        assert_eq!(last_word("say \"hello\")"), ")");
        assert_eq!(last_word("say \"hello\""), "\"");
        assert_eq!(last_word("wait..."), ".");
        assert_eq!(last_word("a?!"), "!");
        assert_eq!(last_word("x -> "), "> ");
    }

    #[test]
    fn last_word_of_empty_is_empty() {
        assert_eq!(last_word_start("", true), 0);
        assert_eq!(last_word_start("", false), 0);
    }
}
