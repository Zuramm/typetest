use std::io;
use std::path::PathBuf;

use logic::{HeaderError, RequirementError, SettingsError, WordListError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TuiError {
    #[error("input file is empty: {}", .0.display())]
    EmptyFile(PathBuf),

    #[error("no input — pipe text into typetest-tui on stdin, or pass a file argument")]
    EmptyInput,

    #[error("failed to read input file {path}: {source}")]
    ReadFile {
        path: PathBuf,
        source: io::Error,
    },

    #[error("no words in input — provide at least two non-empty lines")]
    NoWords,

    #[error("test canceled")]
    Canceled,

    #[error("test failed (difficulty rules)")]
    DifficultyFailed,

    #[error("wpm too low: {actual:.1} (need at least {required:.1})")]
    WpmTooLow { actual: f64, required: f64 },

    #[error("accuracy too low: {actual:.1}% (need at least {required:.1}%)")]
    AccuracyTooLow { actual: f64, required: f64 },

    #[error("consistency too low: {actual:.1}% (need at least {required:.1}%)")]
    ConsistencyTooLow { actual: f64, required: f64 },

    #[error("terminal error: {0}")]
    Io(#[from] io::Error),

    #[error(transparent)]
    Settings(#[from] SettingsError),

    #[error(transparent)]
    Header(#[from] HeaderError),

    #[error(transparent)]
    Profile(#[from] profiles::ProfileError),
}

impl From<RequirementError> for TuiError {
    fn from(err: RequirementError) -> Self {
        match err {
            RequirementError::WpmTooLow { actual, required } => {
                TuiError::WpmTooLow { actual, required }
            }
            RequirementError::AccuracyTooLow { actual, required } => {
                TuiError::AccuracyTooLow { actual, required }
            }
            RequirementError::ConsistencyTooLow { actual, required } => {
                TuiError::ConsistencyTooLow { actual, required }
            }
        }
    }
}

impl From<WordListError> for TuiError {
    fn from(_: WordListError) -> Self {
        TuiError::NoWords
    }
}

impl TuiError {
    pub fn exit_code(&self) -> i32 {
        match self {
            TuiError::EmptyFile(_)
            | TuiError::EmptyInput
            | TuiError::ReadFile { .. }
            | TuiError::NoWords
            | TuiError::Settings(_)
            | TuiError::Header(_)
            | TuiError::Profile(_) => 2,
            TuiError::Canceled => 130,
            TuiError::DifficultyFailed => 13,
            TuiError::WpmTooLow { .. } => 10,
            TuiError::AccuracyTooLow { .. } => 11,
            TuiError::ConsistencyTooLow { .. } => 12,
            TuiError::Io(_) => 1,
        }
    }
}
