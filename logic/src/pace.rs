//! The pace caret: a second caret moving through the text at a target speed. It restarts at
//! every keystroke, so it shows when the next key is due the way the hit error bar and the
//! consistency measure it: one interval at the target speed after the last key.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::display::DisplayParts;
use crate::input::Input;
use crate::runner::{TestRequirements, TestRunner};
use crate::text::grapheme_count;
use crate::timing::MAX_INTERVAL;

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

/// The pace caret's grapheme position in the shown text (`parts.text`) at `now`. It starts on
/// the character typed last and reaches the next one when that key is due, so the moment it
/// gets there is the moment to hit it; then it moves on at the same speed.
///
/// `None` where the next interval won't count anyway: before the first keystroke, after a
/// deletion (until the next character, where it starts over), once the last key is a pause
/// ago ([`MAX_INTERVAL`]), and past the end of the text.
pub fn pace_caret(runner: &TestRunner, parts: &DisplayParts, wpm: f64, now: Instant) -> Option<f64> {
    let (Some(Input::Character(_)), Some(&last)) = (runner.inputs().last(), runner.timestamps().last()) else {
        return None;
    };
    let since = now.saturating_duration_since(last);
    if since > MAX_INTERVAL {
        return None;
    }
    let position = parts.cursor_grapheme.saturating_sub(1) as f64 + pace_position(since, wpm);
    (position < grapheme_count(&parts.text) as f64).then_some(position)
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

    fn caret(runner: &TestRunner, now: Instant) -> Option<f64> {
        let parts = crate::build_display(runner.expected(), runner.inputs(), runner.correction_mode());
        pace_caret(runner, &parts, 60.0, now)
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn restarts_at_every_keystroke() {
        let mut runner = TestRunner::new("abcdef");
        assert_eq!(caret(&runner, Instant::now()), None);

        let start = Instant::now();
        // 60 wpm: one character every 200 ms. On the typed `a`, at `b` when it is due.
        runner.push(Input::Character('a'), start);
        assert_eq!(caret(&runner, start), Some(0.0));
        assert_eq!(caret(&runner, at(start, 200)), Some(1.0));
        // `b` 300 ms later: the caret jumps back onto it and `c` is due 200 ms after that.
        runner.push(Input::Character('b'), at(start, 300));
        assert_eq!(caret(&runner, at(start, 300)), Some(1.0));
        assert_eq!(caret(&runner, at(start, 500)), Some(2.0));
        // A `now` before the last keystroke (clock skew between callers) is that keystroke.
        assert_eq!(caret(&runner, at(start, 100)), Some(1.0));
    }

    #[test]
    fn a_wrong_key_restarts_it_like_any_other() {
        let mut runner = TestRunner::new("abcdef");
        let start = Instant::now();
        runner.push(Input::Character('a'), start);
        runner.push(Input::Character('x'), at(start, 200));
        assert_eq!(caret(&runner, at(start, 400)), Some(2.0));
    }

    #[test]
    fn hides_after_a_deletion_and_a_pause() {
        let mut runner = TestRunner::new("abcdefghijklmnopqrstuvwxyz");
        let start = Instant::now();
        runner.push(Input::Character('a'), start);
        runner.push(Input::Character('x'), at(start, 200));
        runner.push(Input::DeleteLetter, at(start, 400));
        assert_eq!(caret(&runner, at(start, 500)), None);
        // The next character starts it over there.
        runner.push(Input::Character('b'), at(start, 900));
        assert_eq!(caret(&runner, at(start, 1000)), Some(1.5));
        // Moving on until the last key is a pause ago.
        assert_eq!(caret(&runner, at(start, 900 + 1900)), Some(10.5));
        assert_eq!(caret(&runner, at(start, 900 + 2001)), None);
    }

    #[test]
    fn vanishes_past_the_end() {
        let mut runner = TestRunner::new("abc");
        let start = Instant::now();
        runner.push(Input::Character('a'), start);
        assert_eq!(caret(&runner, at(start, 400)), Some(2.0));
        assert_eq!(caret(&runner, at(start, 600)), None);
    }
}
