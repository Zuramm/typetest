use logic::{HitReference, InputRules, TestRunner, TypingSession};

pub struct Model {
    session: TypingSession,
    title: Option<String>,
    pace_wpm: Option<f64>,
    hit_reference: Option<HitReference>,
    timer: Option<Timer>,
}

/// A run's time limit, shown next to the title.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timer {
    /// Typing time of the run's earlier tests, in seconds.
    pub typed_before: f64,
    pub limit_minutes: f64,
}

impl Model {
    pub fn new(
        test: impl Into<String>,
        rules: InputRules,
        title: Option<String>,
        pace_wpm: Option<f64>,
        hit_reference: Option<HitReference>,
    ) -> Self {
        Self {
            session: TypingSession::new(test, rules),
            title,
            pace_wpm,
            hit_reference,
            timer: None,
        }
    }

    pub fn with_timer(mut self, timer: Option<Timer>) -> Self {
        self.timer = timer;
        self
    }

    /// `typed / limit` as `m:ss / m:ss`, counting this test up to its last keystroke and
    /// leaving out pauses over 2 s.
    pub fn timer_text(&self) -> Option<String> {
        let timer = self.timer?;
        let typed = timer.typed_before + logic::typing_time(self.runner().timestamps()).as_secs_f64();
        Some(format!("{} / {}", logic::clock(typed), logic::clock(timer.limit_minutes * 60.0)))
    }

    /// What the hit error bar measures against; `None` when it is off.
    pub fn hit_reference(&self) -> Option<HitReference> {
        self.hit_reference
    }

    /// Speed of the pace caret; `None` when it is off.
    pub fn pace_wpm(&self) -> Option<f64> {
        self.pace_wpm
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn runner(&self) -> &TestRunner {
        self.session.runner()
    }

    pub fn session_mut(&mut self) -> &mut TypingSession {
        &mut self.session
    }
}
