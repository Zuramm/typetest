use crate::text::{
    grapheme_at, grapheme_count, is_whitespace_grapheme, normalize, remove_last_grapheme,
};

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

    pub fn delete_word(&mut self) -> Vec<String> {
        let mut removed = Vec::new();

        while self
            .last_grapheme()
            .is_some_and(is_whitespace_grapheme)
        {
            if let Some(g) = self.delete_letter() {
                removed.push(g);
            }
        }

        while self
            .last_grapheme()
            .is_some_and(|g| !is_whitespace_grapheme(g))
        {
            if let Some(g) = self.delete_letter() {
                removed.push(g);
            }
        }

        removed.reverse();
        removed
    }

    pub fn grapheme_count(&self) -> usize {
        grapheme_count(&self.text)
    }

    #[allow(dead_code)]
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
    fn append_ascii_produces_added_and_increments_index() {
        let mut text = InputText::default();
        let a = text.append('a');
        let b = text.append('b');
        assert!(matches!(a, GraphemeCommit::Added { index: 0, .. }));
        assert!(matches!(b, GraphemeCommit::Added { index: 1, .. }));
        assert_eq!(text.grapheme_count(), 2);
    }
}
