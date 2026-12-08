//! UniFFI bindings for non-Rust frontends (the macOS app). A thin facade over `logic` with owned,
//! FFI-friendly types; all typing rules stay in [`logic::TypingSession`].

use std::sync::Mutex;

use logic::{generator, HeaderMode, InputKind, Keystroke, TypingSession};

uniffi::setup_scaffolding!();

mod config;
mod profile;

pub use config::{
    delete_config_entry, library_file, move_config_profile, read_config, save_config_entry, save_general_settings,
    ConfigEntry,
};
pub use profile::{
    load_library, read_state, reset_state, write_state, DrillInfo, GeneratorInfo, Library, Param, ParamKind, ParamValue,
    ProfileInfo, ProfileRun, ProfileStep, ProfileTest, RunOutcome, RunSelection, SourceInfo,
};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("failed to read {path}: {message}")]
    ReadFile { path: String, message: String },
    #[error("{path} is empty")]
    EmptyFile { path: String },
    #[error("a word list needs more than one word")]
    NotAWordList,
    #[error("{message}")]
    Settings { message: String },
    #[error("{message}")]
    Profile { message: String },
}

/// What the hit error bar measures against, see [`logic::HitReference`].
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum HitReference {
    Cadence { target_ms: f64 },
    Core,
}

impl From<logic::HitReference> for HitReference {
    fn from(reference: logic::HitReference) -> Self {
        match reference {
            logic::HitReference::Cadence { target_ms } => Self::Cadence { target_ms },
            logic::HitReference::Core => Self::Core,
        }
    }
}

impl From<HitReference> for logic::HitReference {
    fn from(reference: HitReference) -> Self {
        match reference {
            HitReference::Cadence { target_ms } => Self::Cadence { target_ms },
            HitReference::Core => Self::Core,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HitZone {
    Perfect,
    Acceptable,
    OffBeat,
}

impl From<logic::HitZone> for HitZone {
    fn from(zone: logic::HitZone) -> Self {
        match zone {
            logic::HitZone::Perfect => Self::Perfect,
            logic::HitZone::Acceptable => Self::Acceptable,
            logic::HitZone::OffBeat => Self::OffBeat,
        }
    }
}

/// One keystroke on the hit error bar.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Tick {
    /// How long ago the key was pressed, for fading the tick out.
    pub age_ms: f64,
    /// `-1.0` (early edge) to `1.0` (late edge).
    pub position: f64,
    pub zone: HitZone,
}

/// How wide a pause over [`logic::MAX_INTERVAL`] is drawn on the keystroke plot.
pub const PAUSE_WIDTH_MS: f64 = 400.0;

/// When keys were pressed, see [`Session::keystroke_plot`].
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct KeystrokePlot {
    pub keys: Vec<PlotKey>,
    pub pauses: Vec<Pause>,
}

/// One keystroke on the keystroke plot.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct PlotKey {
    /// Since the first keystroke, with pauses shrunk.
    pub at_ms: f64,
    /// The typed character's verdict when it was typed; `None` for a deletion.
    pub kind: Option<Kind>,
}

/// A pause over [`logic::MAX_INTERVAL`] on the keystroke plot, between two keystrokes.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Pause {
    /// Where it is drawn, [`PAUSE_WIDTH_MS`] wide.
    pub start_ms: f64,
    pub end_ms: f64,
    /// How long it really was.
    pub length_ms: f64,
}

/// Where the hit error bar's pointer is, see [`logic::Drift`].
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Drift {
    /// `-1.0` (early edge) to `1.0` (late edge).
    pub position: f64,
    pub offset_ms: f64,
    /// The offset as shown over the pointer, e.g. `+12ms`.
    pub label: String,
}

impl From<logic::Drift> for Drift {
    fn from(drift: logic::Drift) -> Self {
        Self {
            position: drift.position,
            offset_ms: drift.offset_ms,
            label: drift.label(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HitBar {
    /// Ticks younger than the requested window, oldest first.
    pub ticks: Vec<Tick>,
    /// Mean of the recent ticks, for the pointer while typing.
    pub drift: Option<Drift>,
    /// Mean of all ticks of the test, for the pointer once it is over.
    pub average: Option<Drift>,
    /// The sweeping cursor: where a key pressed now would land, see [`logic::sweep`].
    pub sweep: Option<f64>,
}

/// One standard deviation around the mean of a test's hits, see [`logic::Spread`].
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Spread {
    pub mean_position: f64,
    pub std_position: f64,
    pub std_ms: f64,
    /// The standard deviation as shown next to its bracket, e.g. `σ 23ms`.
    pub label: String,
}

/// Everything for the end-of-test heatmap that replaces the hit error bar.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HitSummary {
    /// Kernel density at evenly spaced points from the early to the late edge, highest `1.0`.
    pub density: Vec<f64>,
    /// Track position of every hit, for a tick each.
    pub positions: Vec<f64>,
    pub average: Option<Drift>,
    pub spread: Option<Spread>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HitEdgeLabels {
    pub early: String,
    pub late: String,
}

/// Labels for the hit error bar's edges, see [`logic::HitReference::edge_labels`].
/// Seconds as `m:ss`, like the TUI's timer.
#[uniffi::export]
pub fn clock(seconds: f64) -> String {
    logic::clock(seconds)
}

#[uniffi::export]
pub fn hit_edge_labels(reference: HitReference) -> HitEdgeLabels {
    let (early, late) = logic::HitReference::from(reference).edge_labels();
    HitEdgeLabels { early, late }
}

/// How far from the middle the hit error bar's zones end, in track units (`1.0` is the edge),
/// see [`logic::zone_end`].
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct HitZoneEnds {
    pub perfect: f64,
    pub acceptable: f64,
}

#[uniffi::export]
pub fn hit_zone_ends() -> HitZoneEnds {
    HitZoneEnds {
        perfect: logic::zone_end(logic::HitZone::Perfect),
        acceptable: logic::zone_end(logic::HitZone::Acceptable),
    }
}

/// What the app takes from `config.toml` (the same file the CLI and TUI read).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct AppSettings {
    /// Speed of the pace caret; `None` when it is off.
    pub pace_wpm: Option<f64>,
    /// The hit error bar's reference; `None` when it is off.
    pub hit_reference: Option<HitReference>,
    /// Whether the pace caret glides or jumps, see [`logic::DisplaySection::smooth_pace_caret`].
    pub smooth_pace_caret: bool,
}

/// Loads the default `config.toml`; defaults when there is none.
#[uniffi::export]
pub fn load_settings() -> Result<AppSettings, FfiError> {
    let settings = logic::SettingsToml::load(logic::SettingsLookup {
        config_path: None,
        skip_file: false,
    })
    .map_err(|e| FfiError::Settings {
        message: error_chain(&e),
    })?;
    Ok(AppSettings {
        pace_wpm: settings.pace_wpm(),
        hit_reference: settings.hit_reference().map(Into::into),
        smooth_pace_caret: settings.display.smooth_pace_caret,
    })
}

/// `error: cause: cause`, so a TOML parse error says what is wrong.
pub(crate) fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    message
}

/// A test ready to run: its text plus the metadata from the input header.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PreparedTest {
    pub text: String,
    pub title: Option<String>,
    pub language: Option<String>,
}

/// Reads the test from `path` the way the TUI does: trailing whitespace trimmed, an optional
/// metadata header split off, and with `random_words` set, that many words sampled from the
/// file as a word list.
#[uniffi::export]
pub fn prepare_test(path: String, random_words: Option<u32>) -> Result<PreparedTest, FfiError> {
    let input = std::fs::read_to_string(&path).map_err(|e| FfiError::ReadFile {
        path: path.clone(),
        message: e.to_string(),
    })?;
    let input = input.trim_end();
    if input.is_empty() {
        return Err(FfiError::EmptyFile { path });
    }
    // Auto mode never fails: text without a valid header is returned untouched.
    let (metadata, input) = logic::split_header(input, HeaderMode::Auto)
        .unwrap_or((logic::TestMetadata::default(), input));

    let text = match random_words {
        None => input.to_owned(),
        Some(words) => {
            let set = logic::word_lines(input);
            logic::require_word_list(&set).map_err(|_| FfiError::NotAWordList)?;
            generator::random(&mut rand::rng(), &set, words as usize)
        }
    };
    Ok(PreparedTest {
        text,
        title: metadata.title,
        language: metadata.language,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Step {
    Unchanged,
    Changed,
    Done,
    Failed,
}

impl From<logic::Step> for Step {
    fn from(step: logic::Step) -> Self {
        match step {
            logic::Step::Unchanged => Step::Unchanged,
            logic::Step::Changed => Step::Changed,
            logic::Step::Done => Step::Done,
            logic::Step::Failed => Step::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Kind {
    Correct,
    Incorrect,
    Additional,
    Missed,
}

impl From<InputKind> for Kind {
    fn from(kind: InputKind) -> Self {
        match kind {
            InputKind::Correct => Kind::Correct,
            InputKind::Incorrect => Kind::Incorrect,
            InputKind::Additional => Kind::Additional,
            InputKind::Missed => Kind::Missed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Run {
    pub kind: Kind,
    pub text: String,
}

/// The text to draw as runs, see [`logic::build_display`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Display {
    pub runs: Vec<Run>,
    /// Cursor position as a UTF-16 offset into the concatenated runs, ready for NSString APIs.
    pub cursor_utf16: u32,
}

/// Where the pace caret is, see [`logic::pace_caret`]: in front of the grapheme starting at
/// `cursor_utf16`, plus `fraction` of the way through it.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Pace {
    pub cursor_utf16: u32,
    pub fraction: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Metrics {
    pub wpm: f64,
    /// Fraction in `0.0..=1.0`.
    pub accuracy: f64,
    /// Percentage.
    pub consistency: f64,
}

#[derive(uniffi::Object)]
pub struct Session {
    inner: Mutex<TypingSession>,
}

/// The time a key was pressed `ago` seconds before now; now for anything but a positive
/// number.
fn pressed_at(ago: f64) -> std::time::Instant {
    let now = std::time::Instant::now();
    if ago.is_finite() && ago > 0.0 {
        now.checked_sub(std::time::Duration::from_secs_f64(ago)).unwrap_or(now)
    } else {
        now
    }
}

#[uniffi::export]
impl Session {
    #[uniffi::constructor]
    pub fn new(text: String) -> Self {
        Self {
            inner: Mutex::new(TypingSession::new(text, Default::default())),
        }
    }

    /// Feeds every character of `text` (one keystroke may commit several, e.g. from an input
    /// method), stopping early once the test is done or failed. `pressed_ago` is how many
    /// seconds ago the key was pressed, from the key event's time stamp (0 for now).
    pub fn key_char(&self, text: String, pressed_ago: f64) -> Step {
        let at = pressed_at(pressed_ago);
        let mut session = self.lock();
        let mut step = logic::Step::Unchanged;
        for c in text.chars() {
            match session.key_at(Keystroke::Char(c), at) {
                logic::Step::Unchanged => {}
                s @ (logic::Step::Done | logic::Step::Failed) => return s.into(),
                s => step = s,
            }
        }
        step.into()
    }

    pub fn backspace(&self, pressed_ago: f64) -> Step {
        self.lock().key_at(Keystroke::Backspace, pressed_at(pressed_ago)).into()
    }

    pub fn delete_word(&self, pressed_ago: f64) -> Step {
        self.lock().key_at(Keystroke::DeleteWord, pressed_at(pressed_ago)).into()
    }

    pub fn display(&self) -> Display {
        let session = self.lock();
        let runner = session.runner();
        let parts = logic::build_display(runner.expected(), runner.inputs(), runner.correction_mode());
        let cursor_utf16: usize = logic::graphemes(&parts.text)
            .iter()
            .take(parts.cursor_grapheme)
            .map(|g| g.encode_utf16().count())
            .sum();
        Display {
            runs: parts
                .segments
                .iter()
                .map(|(kind, range)| Run {
                    kind: (*kind).into(),
                    text: parts.text[range.clone()].to_owned(),
                })
                .collect(),
            cursor_utf16: cursor_utf16 as u32,
        }
    }

    /// The pace caret for a typist at `wpm`, now; see [`logic::pace_caret`] for when it hides.
    pub fn pace(&self, wpm: f64) -> Option<Pace> {
        let session = self.lock();
        let runner = session.runner();
        let parts = logic::build_display(runner.expected(), runner.inputs(), runner.correction_mode());
        let position = logic::pace_caret(runner, &parts, wpm, std::time::Instant::now())?;
        let index = position.floor();
        let cursor_utf16: usize = logic::graphemes(&parts.text)
            .iter()
            .take(index as usize)
            .map(|g| g.encode_utf16().count())
            .sum();
        Some(Pace {
            cursor_utf16: cursor_utf16 as u32,
            fraction: position - index,
        })
    }

    /// The hit error bar now: ticks pressed within the last `window_ms`, and the drift.
    pub fn hit_bar(&self, reference: HitReference, window_ms: f64) -> HitBar {
        let session = self.lock();
        let runner = session.runner();
        let hits = logic::hits(runner.timestamps(), runner.inputs(), reference.into());
        let now = std::time::Instant::now();
        let ticks = hits
            .iter()
            .map(|hit| Tick {
                age_ms: now.saturating_duration_since(hit.at).as_secs_f64() * 1000.0,
                position: hit.position,
                zone: hit.zone.into(),
            })
            .filter(|tick| tick.age_ms < window_ms)
            .collect();
        HitBar {
            ticks,
            drift: logic::drift(&hits).map(Into::into),
            average: logic::average(&hits).map(Into::into),
            sweep: logic::sweep(runner.timestamps(), runner.inputs(), reference.into(), now),
        }
    }

    /// The whole test's hits for the end-of-test heatmap, its density sampled at `samples`
    /// points with about the detail of the terminal heatmap.
    pub fn hit_summary(&self, reference: HitReference, samples: u32) -> HitSummary {
        let session = self.lock();
        let runner = session.runner();
        let hits = logic::hits(runner.timestamps(), runner.inputs(), reference.into());
        HitSummary {
            density: logic::density(&hits, samples as usize, logic::DENSITY_BANDWIDTH),
            positions: hits.iter().map(|hit| hit.position).collect(),
            average: logic::average(&hits).map(Into::into),
            spread: logic::spread(&hits).map(|spread| Spread {
                mean_position: spread.mean_position,
                std_position: spread.std_position,
                std_ms: spread.std_ms,
                label: spread.label(),
            }),
        }
    }

    /// `None` before the first keystroke, when there is nothing to measure (like the CLI and
    /// TUI, which print no result then).
    /// Seconds from the first to the last keystroke so far, without pauses over 2 s.
    pub fn typed_seconds(&self) -> f64 {
        logic::typing_time(self.lock().runner().timestamps()).as_secs_f64()
    }

    /// Every keystroke on the time since the first one, deletes included, for the plot of
    /// when keys were pressed. Pauses over [`logic::MAX_INTERVAL`] shrink to [`PAUSE_WIDTH_MS`].
    pub fn keystroke_plot(&self) -> KeystrokePlot {
        let session = self.lock();
        let runner = session.runner();
        let (_, kinds, _, _) = runner.correction();
        // The verdicts of the typed characters in typing order, one per `Input::Character`.
        let mut verdicts = kinds.into_iter().filter(|kind| *kind != InputKind::Missed);
        let max_interval_ms = logic::MAX_INTERVAL.as_secs_f64() * 1000.0;
        let mut plot = KeystrokePlot { keys: Vec::new(), pauses: Vec::new() };
        let mut previous: Option<(std::time::Instant, f64)> = None;
        for (input, &at) in runner.inputs().iter().zip(runner.timestamps()) {
            let at_ms = match previous {
                None => 0.0,
                Some((then, then_ms)) => {
                    let gap_ms = (at - then).as_secs_f64() * 1000.0;
                    if gap_ms > max_interval_ms {
                        let end_ms = then_ms + PAUSE_WIDTH_MS;
                        plot.pauses.push(Pause { start_ms: then_ms, end_ms, length_ms: gap_ms });
                        end_ms
                    } else {
                        then_ms + gap_ms
                    }
                }
            };
            let kind = match input {
                logic::Input::Character(_) => verdicts.next().map(Into::into),
                logic::Input::DeleteLetter | logic::Input::DeleteWord(_) => None,
            };
            plot.keys.push(PlotKey { at_ms, kind });
            previous = Some((at, at_ms));
        }
        plot
    }

    pub fn metrics(&self) -> Option<Metrics> {
        let session = self.lock();
        let runner = session.runner();
        if runner.inputs().is_empty() {
            return None;
        }
        let metrics = runner.metrics();
        Some(Metrics {
            wpm: metrics.wpm,
            accuracy: metrics.accuracy,
            consistency: metrics.consistency,
        })
    }
}

impl Session {
    pub(crate) fn with_rules(text: String, rules: logic::InputRules) -> Self {
        Self {
            inner: Mutex::new(TypingSession::new(text, rules)),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, TypingSession> {
        // A panic while holding the lock leaves the session as it was; keep using it.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Keeps the keyboard layout matched to a test's language while the frontend wants it, see
/// the `keyboard` crate: `activate` selects the best enabled layout (keeping the current one if
/// it fits, doing nothing if none does), `deactivate` restores the previous layout.
#[derive(uniffi::Object)]
pub struct KeyboardSwitch {
    language: Option<String>,
    guard: Mutex<Option<keyboard::LayoutGuard>>,
}

#[uniffi::export]
impl KeyboardSwitch {
    #[uniffi::constructor]
    pub fn new(language: Option<String>) -> Self {
        Self {
            language,
            guard: Mutex::new(None),
        }
    }

    /// Selects the layout for the language. Repeated calls while active do nothing.
    pub fn activate(&self) {
        let mut guard = self.guard.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = self.language.as_deref().and_then(keyboard::switch_for_language);
        }
    }

    /// Restores the layout from before `activate`, unless the user changed it in between.
    pub fn deactivate(&self) {
        let guard = self.guard.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(guard);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp(name: &str, contents: &str) -> String {
        let path = std::env::temp_dir().join(format!("typetest-ffi-{}-{name}", std::process::id()));
        std::fs::write(&path, contents).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn prepare_test_trims_and_keeps_verbatim_text() {
        let path = write_temp("verbatim.txt", "the quick fox\n\n");
        assert_eq!(
            prepare_test(path, None).unwrap(),
            PreparedTest { text: "the quick fox".into(), title: None, language: None }
        );
    }

    #[test]
    fn prepare_test_splits_off_header() {
        let path = write_temp("header.txt", "title: batch 3/10\nlanguage: de\n\nhallo welt\n");
        assert_eq!(
            prepare_test(path, None).unwrap(),
            PreparedTest {
                text: "hallo welt".into(),
                title: Some("batch 3/10".into()),
                language: Some("de".into()),
            }
        );
    }

    #[test]
    fn prepare_test_samples_random_words() {
        let path = write_temp("words.txt", "alpha\nbeta\ngamma\n");
        let text = prepare_test(path, Some(2)).unwrap().text;
        let words: Vec<&str> = text.split(' ').collect();
        assert_eq!(words.len(), 2);
        assert!(words.iter().all(|w| ["alpha", "beta", "gamma"].contains(w)));
    }

    #[test]
    fn prepare_test_rejects_single_word_list() {
        let path = write_temp("single.txt", "alpha\n");
        assert!(matches!(prepare_test(path, Some(3)), Err(FfiError::NotAWordList)));
    }

    #[test]
    fn prepare_test_reports_missing_and_empty_files() {
        assert!(matches!(
            prepare_test("/nonexistent/typetest".into(), None),
            Err(FfiError::ReadFile { .. })
        ));
        let path = write_temp("empty.txt", "  \n");
        assert!(matches!(prepare_test(path, None), Err(FfiError::EmptyFile { .. })));
    }

    #[test]
    fn session_tracks_runs_and_cursor() {
        let session = Session::new("äb c".into());
        assert_eq!(session.key_char("ä".into(), 0.0), Step::Changed);
        assert_eq!(session.key_char("x".into(), 0.0), Step::Changed);
        let display = session.display();
        assert_eq!(
            display.runs,
            vec![
                Run { kind: Kind::Correct, text: "ä".into() },
                Run { kind: Kind::Incorrect, text: "x".into() },
                Run { kind: Kind::Missed, text: " c".into() },
            ]
        );
        assert_eq!(display.cursor_utf16, 2);

        assert_eq!(session.backspace(0.0), Step::Changed);
        assert_eq!(session.display().cursor_utf16, 1);
    }

    #[test]
    fn pace_starts_with_first_keystroke() {
        let session = Session::new("äbc".into());
        assert_eq!(session.pace(60.0), None);
        session.key_char("ä".into(), 0.0);
        let pace = session.pace(60.0).unwrap();
        // Right after the first keystroke the pace caret is still on the first grapheme.
        assert_eq!(pace.cursor_utf16, 0);
        assert!((0.0..0.5).contains(&pace.fraction));
    }

    #[test]
    fn hit_bar_has_recent_ticks_and_drift() {
        let session = Session::new("abcd".into());
        assert_eq!(session.hit_bar(HitReference::Core, 2000.0).ticks, vec![]);
        for (c, ago) in [("a", 0.3), ("b", 0.2), ("c", 0.1)] {
            session.key_char(c.into(), ago);
        }
        // Core mode needs two intervals for the first tick.
        let bar = session.hit_bar(HitReference::Core, 2000.0);
        assert_eq!(bar.ticks.len(), 1);
        assert!(bar.drift.is_some());
        assert_eq!(bar.average, bar.drift);
        assert_eq!(session.hit_bar(HitReference::Core, 0.0).ticks, vec![]);
    }

    #[test]
    fn hit_summary_has_density_ticks_and_spread() {
        let session = Session::new("abcde".into());
        assert!(session.hit_summary(HitReference::Core, 50).density.is_empty());
        for (c, ago) in [("a", 0.4), ("b", 0.3), ("c", 0.2), ("d", 0.1)] {
            session.key_char(c.into(), ago);
        }
        let summary = session.hit_summary(HitReference::Core, 50);
        assert_eq!(summary.density.len(), 50);
        assert_eq!(summary.positions.len(), 2);
        assert!(summary.spread.is_some());
    }

    #[test]
    fn keystroke_plot_starts_at_the_first_key() {
        let session = Session::new("abc".into());
        assert!(session.keystroke_plot().keys.is_empty());
        session.key_char("a".into(), 0.3);
        session.key_char("b".into(), 0.1);
        let keys = session.keystroke_plot().keys;
        assert_eq!(keys[0].at_ms, 0.0);
        assert!((keys[1].at_ms - 200.0).abs() < 5.0, "{keys:?}");
    }

    #[test]
    fn keystroke_plot_has_verdicts_as_typed_and_deletions() {
        let session = Session::new("abc".into());
        session.key_char("x".into(), 0.0);
        session.backspace(0.0);
        session.key_char("a".into(), 0.0);
        let kinds: Vec<_> = session.keystroke_plot().keys.iter().map(|key| key.kind).collect();
        assert_eq!(kinds, vec![Some(Kind::Incorrect), None, Some(Kind::Correct)]);
    }

    #[test]
    fn keystroke_plot_shrinks_long_pauses() {
        let session = Session::new("abc".into());
        session.key_char("a".into(), 3.5);
        session.key_char("b".into(), 0.5);
        session.key_char("c".into(), 0.0);
        let plot = session.keystroke_plot();
        assert_eq!(plot.pauses.len(), 1, "{plot:?}");
        let pause = plot.pauses[0];
        assert_eq!((pause.start_ms, pause.end_ms), (0.0, PAUSE_WIDTH_MS));
        assert!((pause.length_ms - 3000.0).abs() < 5.0, "{pause:?}");
        assert_eq!(plot.keys[1].at_ms, PAUSE_WIDTH_MS);
        assert!((plot.keys[2].at_ms - PAUSE_WIDTH_MS - 500.0).abs() < 5.0, "{plot:?}");
    }

    #[test]
    fn keys_are_timed_by_when_they_were_pressed() {
        let session = Session::new("ab".into());
        session.key_char("a".into(), 0.25);
        session.key_char("b".into(), 0.0);
        let timestamps = session.lock().runner().timestamps().to_vec();
        let gap = (timestamps[1] - timestamps[0]).as_secs_f64();
        assert!((0.24..0.26).contains(&gap), "gap {gap}");
    }

    #[test]
    fn key_char_feeds_every_character_and_stops_when_done() {
        let session = Session::new("ab".into());
        assert_eq!(session.metrics(), None);
        assert_eq!(session.key_char("abc".into(), 0.0), Step::Done);
        assert_eq!(session.display().cursor_utf16, 2);
        assert_eq!(session.metrics().unwrap().accuracy, 1.0);
    }
}
