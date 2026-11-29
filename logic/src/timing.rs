//! The hit error bar: how far each keystroke's timing is from a reference interval, like the
//! timing bar in rhythm games, so rhythm can be read from the corner of the eye.
//!
//! Each typed character after the first is a "hit" whose inter-key interval (IKI) is compared
//! to a reference: a fixed target IKI in [`HitReference::Cadence`] mode, or the previous IKI in
//! [`HitReference::Core`] mode, which rewards smooth changes of speed instead of a fixed one.
//! Positive offsets are late (slower than the reference), negative ones early.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::input::Input;

/// Whether and how to show the hit error bar. In `config.toml`:
/// `hit_error_bar = "off"`, `"on"` (cadence against the pace caret when there is one, core
/// otherwise) or `"core"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HitErrorBar {
    #[default]
    Off,
    On,
    Core,
}

impl HitErrorBar {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            "core" => Some(Self::Core),
            _ => None,
        }
    }

    /// What hits are measured against, given the pace caret's speed; `None` when off.
    pub fn reference(self, pace_wpm: Option<f64>) -> Option<HitReference> {
        match self {
            Self::Off => None,
            Self::On => Some(pace_wpm.map_or(HitReference::Core, HitReference::cadence)),
            Self::Core => Some(HitReference::Core),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitReference {
    /// Against a fixed target inter-key interval.
    Cadence { target_ms: f64 },
    /// Against the previous inter-key interval.
    Core,
}

impl HitReference {
    /// Cadence at `wpm`: a word is five characters, so the target IKI is `12000 / wpm` ms.
    pub fn cadence(wpm: f64) -> Self {
        Self::Cadence {
            target_ms: 12_000.0 / wpm,
        }
    }

    /// Offset at the track's edges in ms, for labelling them. `None` in core mode, where the
    /// reference changes with every keystroke, so the edge is only fixed as a share.
    pub fn edge_ms(self) -> Option<f64> {
        match self {
            Self::Cadence { target_ms } => Some(TRACK_SHARE * target_ms),
            Self::Core => None,
        }
    }

    /// Labels for the track's early and late edge: `-100ms`/`+100ms`, or `-50%`/`+50%` in
    /// core mode.
    pub fn edge_labels(self) -> (String, String) {
        let edge = match self.edge_ms() {
            Some(ms) => format!("{}ms", ms.round()),
            None => format!("{}%", (TRACK_SHARE * 100.0).round()),
        };
        (format!("-{edge}"), format!("+{edge}"))
    }
}

/// Zone boundaries and track half-width, as shares of the reference interval, so the bar feels
/// the same at any speed.
pub const PERFECT_SHARE: f64 = 0.10;
pub const ACCEPTABLE_SHARE: f64 = 0.25;
pub const TRACK_SHARE: f64 = 0.50;

/// Intervals longer than this are pauses, not rhythm, and produce no hit.
pub const MAX_INTERVAL: Duration = Duration::from_secs(2);

/// How many recent hits the drift pointer averages.
pub const DRIFT_HITS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitZone {
    Perfect,
    Acceptable,
    OffBeat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// When the key was pressed, for fading the tick out.
    pub at: Instant,
    /// Interval minus reference interval, in ms; positive is late.
    pub offset_ms: f64,
    /// Where on the track: `-1.0` (early edge) to `1.0` (late edge), clamped.
    pub position: f64,
    pub zone: HitZone,
}

impl Hit {
    fn new(at: Instant, interval_ms: f64, reference_ms: f64) -> Self {
        let offset_ms = interval_ms - reference_ms;
        let share = offset_ms.abs() / reference_ms;
        let zone = if share <= PERFECT_SHARE {
            HitZone::Perfect
        } else if share <= ACCEPTABLE_SHARE {
            HitZone::Acceptable
        } else {
            HitZone::OffBeat
        };
        Self {
            at,
            offset_ms,
            position: (offset_ms / (TRACK_SHARE * reference_ms)).clamp(-1.0, 1.0),
            zone,
        }
    }
}

/// One hit per typed character that has a usable interval before it: not the first keystroke,
/// not one right after a delete (that interval includes correcting), and not after a pause.
pub fn hits(timestamps: &[Instant], inputs: &[Input], reference: HitReference) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut previous_interval_ms: Option<f64> = None;

    for i in 1..inputs.len().min(timestamps.len()) {
        let usable = matches!(inputs[i], Input::Character(_))
            && matches!(inputs[i - 1], Input::Character(_));
        let interval = timestamps[i].saturating_duration_since(timestamps[i - 1]);
        if !usable || interval > MAX_INTERVAL || interval.is_zero() {
            previous_interval_ms = None;
            continue;
        }
        let interval_ms = interval.as_secs_f64() * 1000.0;

        let reference_ms = match reference {
            HitReference::Cadence { target_ms } => Some(target_ms),
            HitReference::Core => previous_interval_ms,
        };
        if let Some(reference_ms) = reference_ms.filter(|&ms| ms > 0.0) {
            hits.push(Hit::new(timestamps[i], interval_ms, reference_ms));
        }
        previous_interval_ms = Some(interval_ms);
    }
    hits
}

/// Mean track position of all hits, for the pointer once the test is over.
pub fn average(hits: &[Hit]) -> Option<f64> {
    drift_of(hits)
}

/// The drift pointer: mean track position of the last [`DRIFT_HITS`] hits.
pub fn drift(hits: &[Hit]) -> Option<f64> {
    drift_of(&hits[hits.len().saturating_sub(DRIFT_HITS)..])
}

fn drift_of(hits: &[Hit]) -> Option<f64> {
    (!hits.is_empty()).then(|| hits.iter().map(|hit| hit.position).sum::<f64>() / hits.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs;

    fn times(start: Instant, gaps_ms: &[u64]) -> Vec<Instant> {
        let mut at = start;
        std::iter::once(start)
            .chain(gaps_ms.iter().map(|&gap| {
                at += Duration::from_millis(gap);
                at
            }))
            .collect()
    }

    fn offsets(hits: &[Hit]) -> Vec<f64> {
        hits.iter().map(|hit| hit.offset_ms.round()).collect()
    }

    #[test]
    fn setting_resolves_reference() {
        assert_eq!(HitErrorBar::Off.reference(Some(60.0)), None);
        assert_eq!(
            HitErrorBar::On.reference(Some(60.0)),
            Some(HitReference::Cadence { target_ms: 200.0 })
        );
        assert_eq!(HitErrorBar::On.reference(None), Some(HitReference::Core));
        assert_eq!(HitErrorBar::Core.reference(Some(60.0)), Some(HitReference::Core));
        assert_eq!(HitErrorBar::parse("Core"), Some(HitErrorBar::Core));
        assert_eq!(HitErrorBar::parse("maybe"), None);
    }

    #[test]
    fn cadence_compares_each_interval_with_the_target() {
        let start = Instant::now();
        let hits = hits(&times(start, &[200, 250, 150]), &inputs!["abcd"], HitReference::cadence(60.0));
        assert_eq!(offsets(&hits), vec![0.0, 50.0, -50.0]);
        assert_eq!(
            hits.iter().map(|hit| hit.zone).collect::<Vec<_>>(),
            vec![HitZone::Perfect, HitZone::Acceptable, HitZone::Acceptable]
        );
        // 50 ms of a 200 ms target is half the track's half-width (100 ms).
        assert_eq!(hits[1].position, 0.5);
    }

    #[test]
    fn core_compares_each_interval_with_the_previous_one() {
        let start = Instant::now();
        let hits = hits(&times(start, &[200, 220, 100]), &inputs!["abcd"], HitReference::Core);
        assert_eq!(offsets(&hits), vec![20.0, -120.0]);
        assert_eq!(hits[1].zone, HitZone::OffBeat);
        assert_eq!(hits[1].position, -1.0);
    }

    #[test]
    fn skips_deletes_the_keystroke_after_them_and_pauses() {
        let start = Instant::now();
        let inputs = inputs!["ab", delete_letter, "bcd"];
        let timestamps = times(start, &[200, 300, 400, 200, 3000]);
        // a→b: hit. b→⌫, ⌫→b: no hit. b→c: hit. c→d: a pause, no hit.
        let hits = hits(&timestamps, &inputs, HitReference::cadence(60.0));
        assert_eq!(offsets(&hits), vec![0.0, 0.0]);
    }

    #[test]
    fn drift_averages_recent_hits() {
        let start = Instant::now();
        assert_eq!(drift(&[]), None);
        let mut gaps = vec![300; 20];
        gaps.extend([100; DRIFT_HITS]);
        let inputs = vec![Input::Character('a'); gaps.len() + 1];
        let hits = hits(&times(start, &gaps), &inputs, HitReference::cadence(60.0));
        // Only the last DRIFT_HITS (all 100 ms early, the early edge) count.
        assert_eq!(drift(&hits), Some(-1.0));
        // The average counts all: 20 at the late edge, 12 at the early one.
        assert_eq!(average(&hits), Some((20.0 - 12.0) / 32.0));
    }

    #[test]
    fn edge_labels_in_ms_for_cadence_and_share_for_core() {
        assert_eq!(HitReference::cadence(60.0).edge_ms(), Some(100.0));
        assert_eq!(
            HitReference::cadence(60.0).edge_labels(),
            ("-100ms".to_owned(), "+100ms".to_owned())
        );
        assert_eq!(HitReference::Core.edge_labels(), ("-50%".to_owned(), "+50%".to_owned()));
    }
}
