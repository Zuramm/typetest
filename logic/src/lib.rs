mod correction;
mod input;
mod metrics;

#[cfg(test)]
mod test_macros;

pub mod generator;

pub use correction::{correct_input_naive, correct_input_words, output_text};
pub use input::{Input, InputKind};
pub use metrics::{
    consistency_by_second, cpm, cpm_from_timestamps, test_duration, wpm, wpm_from_cpm,
    wpm_from_timestamps, InputErrorCounts,
};
