use logic::{HitReference, InputRules, TestRunner, TypingSession};

pub struct Model {
    session: TypingSession,
    title: Option<String>,
    pace_wpm: Option<f64>,
    hit_reference: Option<HitReference>,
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
        }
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
