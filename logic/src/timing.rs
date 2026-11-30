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

    /// Labels for the track's early and late edge: `-100ms`/`+100ms`, or `-60%`/`+60%` in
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
/// the same at any speed. Full widths: perfect 25%, acceptable 50%, the whole track 120%, so at
/// 60 wpm (200 ms) the track ends at ±120 ms.
pub const PERFECT_SHARE: f64 = 0.125;
pub const ACCEPTABLE_SHARE: f64 = 0.25;
pub const TRACK_SHARE: f64 = 0.60;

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

/// Where the pointer is: the mean of some hits' track positions and of their offsets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drift {
    /// `-1.0` (early edge) to `1.0` (late edge).
    pub position: f64,
    /// Mean offset in ms; positive is late. In core mode, the mean change between intervals.
    pub offset_ms: f64,
}

impl Drift {
    /// The offset as shown over the pointer: `+12ms`, `-8ms` or `0ms`.
    pub fn label(self) -> String {
        match self.offset_ms.round() {
            ms if ms > 0.0 => format!("+{ms}ms"),
            ms if ms < 0.0 => format!("{ms}ms"),
            _ => "0ms".to_owned(),
        }
    }
}

/// The pointer once the test is over: the mean over all hits.
pub fn average(hits: &[Hit]) -> Option<Drift> {
    mean(hits)
}

/// The pointer while typing: the mean over the last [`DRIFT_HITS`] hits.
pub fn drift(hits: &[Hit]) -> Option<Drift> {
    mean(&hits[hits.len().saturating_sub(DRIFT_HITS)..])
}

/// How the hits of a whole test are spread, for the bracket under the end-of-test heatmap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    pub mean_position: f64,
    /// Standard deviation of the track positions.
    pub std_position: f64,
    pub mean_ms: f64,
    /// Standard deviation of the offsets in ms.
    pub std_ms: f64,
}

impl Spread {
    /// The standard deviation as shown next to the bracket: `σ 23ms`.
    pub fn label(self) -> String {
        format!("σ {}ms", self.std_ms.round())
    }
}

pub fn spread(hits: &[Hit]) -> Option<Spread> {
    let mean = mean(hits)?;
    let variance = |value: fn(&Hit) -> f64, mean: f64| {
        hits.iter().map(|hit| (value(hit) - mean).powi(2)).sum::<f64>() / hits.len() as f64
    };
    Some(Spread {
        mean_position: mean.position,
        std_position: variance(|hit| hit.position, mean.position).sqrt(),
        mean_ms: mean.offset_ms,
        std_ms: variance(|hit| hit.offset_ms, mean.offset_ms).sqrt(),
    })
}

/// The bin of a track position among an odd number of `bins`, the middle one being 0 ms, so a
/// terminal column per bin lines up with the live bar.
pub fn bin(position: f64, bins: usize) -> usize {
    let half = (bins.max(1) - 1) / 2;
    (half as f64 + (position * half as f64).round()).clamp(0.0, (bins.max(1) - 1) as f64) as usize
}

/// How many hits fall into each of `bins` (odd) bins across the track.
pub fn histogram(hits: &[Hit], bins: usize) -> Vec<usize> {
    let mut counts = vec![0; bins];
    for hit in hits {
        if let Some(count) = counts.get_mut(bin(hit.position, bins)) {
            *count += 1;
        }
    }
    counts
}

/// Bins of the terminal heatmap, one per column of the live bar.
pub const HEATMAP_BINS: usize = 41;

/// Kernel width for [`density`], in track units: half the spacing of the
/// [`HEATMAP_BINS`] bins, so the smooth heatmap shows about as much detail as the binned one.
pub const DENSITY_BANDWIDTH: f64 = 1.0 / (HEATMAP_BINS - 1) as f64;

/// Gaussian kernel density of the hits' track positions at `samples` evenly spaced points from
/// the early to the late edge, scaled so the highest point is `1.0`. Empty without hits.
pub fn density(hits: &[Hit], samples: usize, bandwidth: f64) -> Vec<f64> {
    if hits.is_empty() || samples == 0 {
        return Vec::new();
    }
    let at = |i: usize| {
        if samples == 1 {
            0.0
        } else {
            -1.0 + 2.0 * i as f64 / (samples - 1) as f64
        }
    };
    let values: Vec<f64> = (0..samples)
        .map(|i| {
            let x = at(i);
            hits.iter()
                .map(|hit| (-0.5 * ((x - hit.position) / bandwidth).powi(2)).exp())
                .sum()
        })
        .collect();
    let max = values.iter().copied().fold(0.0, f64::max);
    values.into_iter().map(|value| value / max).collect()
}

fn mean(hits: &[Hit]) -> Option<Drift> {
    let count = hits.len() as f64;
    (!hits.is_empty()).then(|| Drift {
        position: hits.iter().map(|hit| hit.position).sum::<f64>() / count,
        offset_ms: hits.iter().map(|hit| hit.offset_ms).sum::<f64>() / count,
    })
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
        // 60 ms of a 200 ms target is half the track's half-width (120 ms).
        let late = super::hits(&times(start, &[260]), &inputs!["ab"], HitReference::cadence(60.0));
        assert!((late[0].position - 0.5).abs() < 1e-9, "{}", late[0].position);
    }

    #[test]
    fn core_compares_each_interval_with_the_previous_one() {
        let start = Instant::now();
        let hits = hits(&times(start, &[200, 220, 80]), &inputs!["abcd"], HitReference::Core);
        assert_eq!(offsets(&hits), vec![20.0, -140.0]);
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
        let mut gaps = vec![340; 20];
        gaps.extend([60; DRIFT_HITS]);
        let inputs = vec![Input::Character('a'); gaps.len() + 1];
        let hits = hits(&times(start, &gaps), &inputs, HitReference::cadence(60.0));
        // Only the last DRIFT_HITS (all 140 ms early, past the early edge) count.
        let recent = drift(&hits).unwrap();
        assert_eq!(recent.position, -1.0);
        assert_eq!(recent.offset_ms.round(), -140.0);
        // The average counts all: 20 at +140 ms (past the late edge), 12 at -140 ms.
        let all = average(&hits).unwrap();
        assert_eq!(all.position, (20.0 - 12.0) / 32.0);
        assert_eq!(all.offset_ms.round(), 35.0);
    }

    fn hit_at(position: f64, offset_ms: f64) -> Hit {
        Hit {
            at: Instant::now(),
            offset_ms,
            position,
            zone: HitZone::Perfect,
        }
    }

    #[test]
    fn spread_is_mean_and_standard_deviation() {
        assert_eq!(spread(&[]), None);
        let spread = spread(&[hit_at(-0.5, -50.0), hit_at(0.5, 50.0)]).unwrap();
        assert_eq!(spread.mean_position, 0.0);
        assert_eq!(spread.std_position, 0.5);
        assert_eq!(spread.std_ms, 50.0);
        assert_eq!(spread.label(), "σ 50ms");
    }

    #[test]
    fn histogram_bins_line_up_with_the_bar() {
        assert_eq!(bin(0.0, 41), 20);
        assert_eq!(bin(-1.0, 41), 0);
        assert_eq!(bin(1.0, 41), 40);
        assert_eq!(bin(0.5, 41), 30);
        let counts = histogram(&[hit_at(0.0, 0.0), hit_at(0.01, 1.0), hit_at(1.0, 100.0)], 41);
        assert_eq!((counts[20], counts[40], counts.iter().sum::<usize>()), (2, 1, 3));
    }

    #[test]
    fn density_peaks_at_the_hits() {
        assert!(density(&[], 101, DENSITY_BANDWIDTH).is_empty());
        let curve = density(&[hit_at(0.0, 0.0), hit_at(0.0, 0.0), hit_at(0.5, 50.0)], 101, DENSITY_BANDWIDTH);
        assert_eq!(curve.len(), 101);
        assert_eq!(curve[50], 1.0);
        // The single hit at +0.5 makes a peak about half as high; far away it is ~0.
        assert!((curve[75] - 0.5).abs() < 0.01, "{}", curve[75]);
        assert!(curve[0] < 1e-6);
    }

    #[test]
    fn drift_label_shows_signed_ms() {
        let label = |offset_ms| Drift { position: 0.0, offset_ms }.label();
        assert_eq!(label(12.4), "+12ms");
        assert_eq!(label(-7.6), "-8ms");
        assert_eq!(label(0.3), "0ms");
        assert_eq!(label(-0.4), "0ms");
    }

    #[test]
    fn edge_labels_in_ms_for_cadence_and_share_for_core() {
        assert_eq!(HitReference::cadence(60.0).edge_ms(), Some(120.0));
        assert_eq!(
            HitReference::cadence(60.0).edge_labels(),
            ("-120ms".to_owned(), "+120ms".to_owned())
        );
        assert_eq!(HitReference::Core.edge_labels(), ("-60%".to_owned(), "+60%".to_owned()));
    }
}
