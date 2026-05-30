#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Character(char),
    DeleteLetter,
    DeleteWord,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum InputKind {
    Correct,
    Incorrect,
    Additional,
    Missed,
}
