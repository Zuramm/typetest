use crate::text::{grapheme_at, grapheme_byte_range, grapheme_count, normalize, remove_last_grapheme};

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

#[derive(Default)]
pub struct InputText {
    text: String,
}

impl InputText {
    pub fn append(&mut self, c: char) -> GraphemeCommit {
        let prev_count = grapheme_count(&self.text);
        let prev_last = self.last_grapheme().map(str::to_string);

        self.text.push(c);
        self.text = normalize(&self.text);

        let new_count = grapheme_count(&self.text);
        let grapheme = self.last_grapheme().unwrap_or("").to_string();

        if new_count > prev_count {
            GraphemeCommit::Added {
                index: new_count - 1,
                grapheme,
            }
        } else {
            GraphemeCommit::Updated {
                index: prev_count.saturating_sub(1),
                grapheme: if grapheme.is_empty() {
                    prev_last.unwrap_or_default()
                } else {
                    grapheme
                },
            }
        }
    }

    pub fn delete_letter(&mut self) -> Option<String> {
        remove_last_grapheme(&mut self.text)
    }

    /// Keeps the first `count` graphemes, returning how many were removed.
    pub fn truncate_graphemes(&mut self, count: usize) -> usize {
        let removed = self.grapheme_count().saturating_sub(count);
        if let Some(range) = grapheme_byte_range(&self.text, count) {
            self.text.truncate(range.start);
        }
        removed
    }

    pub fn grapheme_count(&self) -> usize {
        grapheme_count(&self.text)
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    fn last_grapheme(&self) -> Option<&str> {
        grapheme_at(&self.text, grapheme_count(&self.text).saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
