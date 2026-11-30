//! The pace caret: a second caret moving through the text at a target speed, so you can see
//! whether you are ahead of or behind it.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::runner::{TestRequirements, TestRunner};
use crate::text::grapheme_count;

/// Which speed the pace caret moves at. In `config.toml`:
/// `pace_caret = "off"`, `"requirement"` (the `min_wpm` requirement) or a wpm number.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(try_from = "RawPaceCaret", into = "RawPaceCaret")]
pub enum PaceCaret {
    #[default]
    Off,
    /// The test's `min_wpm` requirement; off when there is none.
    Requirement,
    Wpm(f64),
}

impl PaceCaret {
    /// Parses `off`, `requirement` or a positive wpm number, as given to `--pace-caret`.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "requirement" => Some(Self::Requirement),
            other => other.parse().ok().and_then(Self::from_wpm),
        }
    }

    fn from_wpm(wpm: f64) -> Option<Self> {
        (wpm.is_finite() && wpm > 0.0).then_some(Self::Wpm(wpm))
    }

    /// The speed to move at, or `None` when the pace caret is off.
    pub fn target_wpm(self, requirements: &TestRequirements) -> Option<f64> {
        match self {
            Self::Off => None,
            Self::Requirement => (requirements.min_wpm > 0.0).then_some(requirements.min_wpm),
            Self::Wpm(wpm) => Some(wpm),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum RawPaceCaret {
    Wpm(f64),
    Name(String),
}

impl TryFrom<RawPaceCaret> for PaceCaret {
    type Error = String;

    fn try_from(raw: RawPaceCaret) -> Result<Self, Self::Error> {
        match raw {
            RawPaceCaret::Wpm(wpm) => {
                Self::from_wpm(wpm).ok_or_else(|| format!("pace_caret must be positive, got {wpm}"))
            }
            RawPaceCaret::Name(name) => match Self::parse(&name) {
                Some(pace) => Ok(pace),
                None => Err(format!(
                    "unknown pace_caret {name:?} (use \"off\", \"requirement\" or a wpm number)"
                )),
            },
        }
    }
}

impl From<PaceCaret> for RawPaceCaret {
    fn from(pace: PaceCaret) -> Self {
        match pace {
            PaceCaret::Off => Self::Name("off".to_owned()),
            PaceCaret::Requirement => Self::Name("requirement".to_owned()),
            PaceCaret::Wpm(wpm) => Self::Wpm(wpm),
        }
    }
}

/// How many graphemes a typist at `wpm` has typed after `elapsed`, counting a word as five
/// characters like the wpm metric does. Fractional, so a frontend can move the caret smoothly.
pub fn pace_position(elapsed: Duration, wpm: f64) -> f64 {
    elapsed.as_secs_f64() * wpm * 5.0 / 60.0
}

/// The pace caret's grapheme position in the test at `now`. `None` before the first keystroke,
/// which starts the pace like it starts the test's clock, and again once it reaches the end of
/// the text, so the caret vanishes there.
pub fn pace_grapheme(runner: &TestRunner, wpm: f64, now: Instant) -> Option<f64> {
    let start = *runner.timestamps().first()?;
    let end = grapheme_count(runner.expected()) as f64;
    let position = pace_position(now.saturating_duration_since(start), wpm);
    (position < end).then_some(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requirements(min_wpm: f64) -> TestRequirements {
        TestRequirements {
            min_wpm,
            min_accuracy: 0.0,
            min_consistency: 0.0,
        }
    }

    #[test]
    fn parses_settings() {
        assert_eq!(PaceCaret::parse("off"), Some(PaceCaret::Off));
        assert_eq!(PaceCaret::parse("Requirement"), Some(PaceCaret::Requirement));
        assert_eq!(PaceCaret::parse("62.5"), Some(PaceCaret::Wpm(62.5)));
        assert_eq!(PaceCaret::parse("0"), None);
        assert_eq!(PaceCaret::parse("fast"), None);
    }

    #[test]
    fn target_wpm_follows_requirement() {
        assert_eq!(PaceCaret::Off.target_wpm(&requirements(40.0)), None);
        assert_eq!(PaceCaret::Wpm(70.0).target_wpm(&requirements(40.0)), Some(70.0));
        assert_eq!(PaceCaret::Requirement.target_wpm(&requirements(40.0)), Some(40.0));
        assert_eq!(PaceCaret::Requirement.target_wpm(&requirements(0.0)), None);
    }

    #[test]
    fn sixty_wpm_is_five_characters_per_second() {
        assert_eq!(pace_position(Duration::from_secs(2), 60.0), 10.0);
        assert_eq!(pace_position(Duration::from_millis(100), 60.0), 0.5);
    }

    #[test]
    fn starts_at_first_keystroke_and_vanishes_at_end() {
        let mut runner = TestRunner::new("abcdef");
        assert_eq!(pace_grapheme(&runner, 60.0, Instant::now()), None);

        let start = Instant::now();
        runner.push(crate::input::Input::Character('a'), start);
        assert_eq!(pace_grapheme(&runner, 60.0, start + Duration::from_millis(400)), Some(2.0));
        // 60 wpm is 5 graphemes a second: on the last one at 1 s, past the end at 1.2 s.
        assert_eq!(pace_grapheme(&runner, 60.0, start + Duration::from_secs(1)), Some(5.0));
        assert_eq!(pace_grapheme(&runner, 60.0, start + Duration::from_millis(1200)), None);
        assert_eq!(pace_grapheme(&runner, 60.0, start + Duration::from_secs(10)), None);
        // A `now` before the first keystroke (clock skew between callers) is the start.
        assert_eq!(pace_grapheme(&runner, 60.0, start - Duration::from_secs(1)), Some(0.0));
    }
}
