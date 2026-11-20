use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Character(char),
    DeleteLetter,
    DeleteWord(DeleteWord),
}

/// How far a delete-word reaches back. Recorded on the input so replays don't need settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeleteWord {
    pub mode: DeleteWordMode,
    /// Also stop at punctuation: typed punctuation in [`DeleteWordMode::Text`], expected
    /// punctuation in [`DeleteWordMode::Expected`].
    pub stop_at_punctuation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeleteWordMode {
    /// Delete typed text back to the last whitespace, like other software.
    #[default]
    Text,
    /// Delete back to the start of the current expected word.
    Expected,
}

impl DeleteWordMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "text" => Some(Self::Text),
            "expected" => Some(Self::Expected),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum InputKind {
    Correct,
    Incorrect,
    Additional,
    Missed,
}
