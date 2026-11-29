use logic::{InputRules, TestRunner, TypingSession};

pub struct Model {
    session: TypingSession,
    title: Option<String>,
}

impl Model {
    pub fn new(test: impl Into<String>, rules: InputRules, title: Option<String>) -> Self {
        Self {
            session: TypingSession::new(test, rules),
            title,
        }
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
