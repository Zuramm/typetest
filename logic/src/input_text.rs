use unicode_segmentation::UnicodeSegmentation;

use crate::text::{grapheme_byte_range, grapheme_count, normalize};

pub enum GraphemeCommit {
    Added { index: usize, grapheme: String },
    Updated { index: usize, grapheme: String },
}

impl GraphemeCommit {
    pub fn index(&self) -> usize {
        match self {
            Self::Added { index, .. } | Self::Updated { index, .. } => *index,
        }
    }

    pub fn grapheme(&self) -> &str {
        match self {
            Self::Added { grapheme, .. } | Self::Updated { grapheme, .. } => grapheme,
        }
    }

    pub fn is_added(&self) -> bool {
        matches!(self, Self::Added { .. })
    }
}

/// Typed text, NFC-normalized and grapheme-aware. Appending only looks at the last grapheme,
/// which is all a new character can change, and the grapheme count is kept, so replaying a
/// test's inputs stays linear in its length.
#[derive(Default)]
pub struct InputText {
    text: String,
    count: usize,
}

impl InputText {
    pub fn append(&mut self, c: char) -> GraphemeCommit {
        let prev_count = self.count;
        let tail_start = self.last_grapheme_start();
        let prev_last = &self.text[tail_start..];
        let prev_last_owned = (!prev_last.is_empty()).then(|| prev_last.to_owned());

        let mut tail = prev_last.to_owned();
        tail.push(c);
        let tail = normalize(&tail);
        self.text.truncate(tail_start);
        self.text.push_str(&tail);
        self.count = prev_count - usize::from(prev_last_owned.is_some()) + grapheme_count(&tail);

        let grapheme = self.last_grapheme().unwrap_or("").to_string();
        if self.count > prev_count {
            GraphemeCommit::Added {
                index: self.count - 1,
                grapheme,
            }
        } else {
            GraphemeCommit::Updated {
                index: prev_count.saturating_sub(1),
                grapheme: if grapheme.is_empty() {
                    prev_last_owned.unwrap_or_default()
                } else {
                    grapheme
                },
            }
        }
    }

    pub fn delete_letter(&mut self) -> Option<String> {
        let start = self.last_grapheme_start();
        if start == self.text.len() {
            return None;
        }
        let removed = self.text.split_off(start);
        self.count -= 1;
        Some(removed)
    }

    /// Keeps the first `count` graphemes, returning how many were removed.
    pub fn truncate_graphemes(&mut self, count: usize) -> usize {
        let removed = self.count.saturating_sub(count);
        if let Some(range) = grapheme_byte_range(&self.text, count) {
            self.text.truncate(range.start);
            self.count = count;
        }
        removed
    }

    pub fn grapheme_count(&self) -> usize {
        self.count
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    fn last_grapheme(&self) -> Option<&str> {
        self.text.graphemes(true).next_back()
    }

    /// Byte index where the last grapheme starts; the text's length when it is empty.
    fn last_grapheme_start(&self) -> usize {
        self.text
            .grapheme_indices(true)
            .next_back()
            .map_or(self.text.len(), |(start, _)| start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appending_matches_normalizing_the_whole_text() {
        let cases = [
            "plain words here",
            "cafe\u{0301} e\u{0301}\u{0323} a\u{0308}\u{0304}",
            "\u{1100}\u{1161}\u{11A8} \u{1100}\u{1161}",
            "🇩🇪🇺🇸🇫",
            "👩\u{200D}💻 👍🏽 x",
            "a\r\nb",
            "e\u{0301}\u{0301}",
        ];
        for case in cases {
            let mut text = InputText::default();
            let mut typed = String::new();
            for c in case.chars() {
                text.append(c);
                typed.push(c);
                let whole = normalize(&typed);
                assert_eq!(text.as_str(), whole, "{case:?} after {typed:?}");
                assert_eq!(text.grapheme_count(), grapheme_count(&whole), "{case:?} after {typed:?}");
            }
            while text.delete_letter().is_some() {
                assert_eq!(text.grapheme_count(), grapheme_count(text.as_str()));
            }
            assert_eq!((text.as_str(), text.grapheme_count()), ("", 0));
        }
    }

    #[test]
    fn append_precomposed_produces_added() {
        let mut text = InputText::default();
        let commit = text.append('é');
        assert!(matches!(commit, GraphemeCommit::Added { index: 0, .. }));
        assert_eq!(commit.grapheme(), "é");
    }

    #[test]
    fn append_e_then_acute_produces_updated_at_zero() {
        let mut text = InputText::default();
        let first = text.append('e');
        assert!(matches!(first, GraphemeCommit::Added { index: 0, .. }));

        let second = text.append('\u{0301}');
        assert!(matches!(second, GraphemeCommit::Updated { index: 0, .. }));
        assert_eq!(second.grapheme(), "é");
        assert_eq!(text.as_str(), "é");
    }

    #[test]
    fn truncate_graphemes_keeps_prefix() {
        let mut text = InputText::default();
        "café x".chars().for_each(|c| {
            text.append(c);
        });
        assert_eq!(text.truncate_graphemes(4), 2);
        assert_eq!(text.as_str(), "café");
        assert_eq!(text.truncate_graphemes(9), 0);
        assert_eq!(text.as_str(), "café");
    }

    #[test]
    fn append_ascii_produces_added_and_increments_index() {
        let mut text = InputText::default();
        let a = text.append('a');
        let b = text.append('b');
        assert!(matches!(a, GraphemeCommit::Added { index: 0, .. }));
        assert!(matches!(b, GraphemeCommit::Added { index: 1, .. }));
        assert_eq!(text.grapheme_count(), 2);
    }
}
