use crossterm::event::KeyEvent;

pub enum Msg {
    Key(KeyEvent),
}
