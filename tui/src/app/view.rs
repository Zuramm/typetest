use ratatui::layout::{Constraint, Direction, Layout, Position};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::display::{build_display, cursor_position, lines_for_wrap};
use super::model::Model;

pub fn view(frame: &mut Frame, model: &Model) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1)])
        .split(area);

    let test = model.runner().expected();
    let inputs = model.runner().inputs();
    let parts = build_display(test, inputs);
    let text_area = chunks[0];
    let width = text_area.width;
    let lines = lines_for_wrap(&parts, width, super::display::style_for_kind);

    frame.render_widget(Paragraph::new(lines), text_area);

    let (col, row) = cursor_position(&parts, width);
    frame.set_cursor_position(Position::new(text_area.x + col, text_area.y + row));
}
