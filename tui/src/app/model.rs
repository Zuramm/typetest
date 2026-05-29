use logic::TestRunner;

pub struct Model {
    runner: TestRunner,
}

impl Model {
    pub fn new(test: impl Into<String>) -> Self {
        let test = test.into();
        let runner = TestRunner::new(test);
        Self { runner }
    }

    pub fn runner(&self) -> &TestRunner {
        &self.runner
    }

    pub fn runner_mut(&mut self) -> &mut TestRunner {
        &mut self.runner
    }
}
