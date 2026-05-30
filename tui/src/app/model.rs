use logic::{InputRules, TestRunner};

pub struct Model {
    runner: TestRunner,
    rules: InputRules,
}

impl Model {
    pub fn new(test: impl Into<String>, rules: InputRules) -> Self {
        let test = test.into();
        let runner = TestRunner::new(test);
        Self { runner, rules }
    }

    pub fn rules(&self) -> &InputRules {
        &self.rules
    }

    pub fn runner(&self) -> &TestRunner {
        &self.runner
    }

    pub fn runner_mut(&mut self) -> &mut TestRunner {
        &mut self.runner
    }
}
