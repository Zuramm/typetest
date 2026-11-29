use ratatui::layout::{Constraint, Layout, Position};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use logic::build_display;

use super::display::{cursor_position, lines_for_wrap};
use super::model::Model;

const MAX_TEXT_WIDTH: u16 = 80;

pub fn view(frame: &mut Frame, model: &Model) {
    let area = frame.area();

    let width = area.width.min(MAX_TEXT_WIDTH).max(1);
    let [_, h_area, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width),
        Constraint::Fill(1),
    ])
    .areas(area);

    let test = model.runner().expected();
    let inputs = model.runner().inputs();
    let parts = build_display(test, inputs);
    let lines = lines_for_wrap(&parts, width, super::display::style_for_kind);

    let height = (lines.len() as u16).min(h_area.height).max(1);
    let [_, text_area, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height),
        Constraint::Fill(1),
    ])
    .areas(h_area);

    frame.render_widget(Paragraph::new(lines), text_area);

    let (col, row) = cursor_position(&parts, width);
    frame.set_cursor_position(Position::new(text_area.x + col, text_area.y + row));
}
