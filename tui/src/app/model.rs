use logic::{InputRules, TestRunner, TypingSession};

pub struct Model {
    session: TypingSession,
}

impl Model {
    pub fn new(test: impl Into<String>, rules: InputRules) -> Self {
        Self {
            session: TypingSession::new(test, rules),
        }
    }

    pub fn runner(&self) -> &TestRunner {
        self.session.runner()
    }

    pub fn session_mut(&mut self) -> &mut TypingSession {
        &mut self.session
    }
}
