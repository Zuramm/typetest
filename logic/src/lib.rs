mod correction;
mod display;
mod input;
mod input_policy;
mod input_text;
mod language;
mod metadata;
mod metrics;
mod pace;
mod runner;
mod session;
mod config_edit;
mod library;
mod settings;
mod text;
mod timing;
mod wrap;

#[cfg(test)]
mod test_macros;

pub mod generator;

pub use correction::{
    correct_input_naive, correct_input_words, correct_input_words_log, output_text, typed_positions,
    word_display, WordDisplay,
};
pub use display::{build_display, DisplayParts};
pub use input::{DeleteWord, DeleteWordMode, Input, InputKind};
pub use input_policy::{
    CorrectionMode, Difficulty, InputRules, KeyAction, StopOnError, TypingState, map_backspace, map_delete_word, map_key,
};
pub use language::{choose_layout, KeyboardLayout, LanguageTag, LayoutChoice};
pub use metadata::{split_header, HeaderError, HeaderMode, TestMetadata};
pub use metrics::{
    clock, consistency_score, consistency_sigma, cpm, cpm_from_timestamps, test_duration, typing_time, wpm,
    kogasa, rhythm_gaps, wpm_from_cpm, wpm_from_timestamps, InputErrorCounts,
};
pub use pace::{pace_caret, pace_position, PaceCaret};
pub use runner::{
    require_word_list, word_lines, RequirementError, TestMetrics, TestOutcome, TestRequirements, TestRunner,
    WordListError,
};
pub use session::{Keystroke, Step, TypingSession};
pub use config_edit::{ConfigEditor, EditError, EntryKind, GeneralSettings};
pub use library::{
    builtin_generators, check_arguments, with_defaults, Arguments, DrillSection, GeneratorSection, LibraryError,
    LibrarySection, OptionOverrides, ParameterSpec, ParameterValue, ProfileSection, RequirementsSpec, Resolved,
    RulesSpec, Selection, SourceSection, DEFAULT_GENERATOR,
};
pub use settings::{
    default_config_path, expand_home, DisplaySection, InputCliOverrides, InputSection, RequirementCliOverrides,
    RequirementsSection, SettingsError, SettingsLookup, SettingsToml, TextSection,
};
pub use text::{grapheme_count, graphemes, is_whitespace_char, is_whitespace_grapheme, normalize, slice_from_grapheme, standardize_typography};
pub use timing::{
    average, bin, density, drift, histogram, hits, spread, Drift, Hit, Spread, DENSITY_BANDWIDTH,
    HEATMAP_BINS, HitErrorBar, HitReference, HitZone, ACCEPTABLE_RATIO, DRIFT_HITS, MAX_INTERVAL,
    PERFECT_RATIO, TRACK_RATIO, sweep, track_position, zone_at, zone_end,
};
pub use wrap::{cursor_cell, wrap_line_ranges, wrap_line_starts, wrap_line_starts_for_text};
