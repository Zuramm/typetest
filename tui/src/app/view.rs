use ratatui::layout::{Alignment, Constraint, Layout, Position};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use logic::build_display;

use super::display::{cursor_position, lines_for_wrap};
use super::model::Model;

const MAX_TEXT_WIDTH: u16 = 80;

pub fn view(frame: &mut Frame, model: &Model) {
    let mut area = frame.area();

    if let Some(title) = model.title() {
        let [title_area, _, rest] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        let title = Paragraph::new(title)
            .style(Style::default().add_modifier(Modifier::BOLD))
            .alignment(Alignment::Center);
        frame.render_widget(title, title_area);
        area = rest;
    }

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

#[cfg(test)]
mod tests {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    use super::*;

    fn render(model: &Model, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| view(frame, model)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn title_is_on_the_top_row_and_text_below() {
        let model = Model::new("abc", Default::default(), Some("batch 3".into()));
        let rows = render(&model, 11, 5);
        assert_eq!(rows[0], "  batch 3  ");
        assert_eq!(rows[1].trim(), "");
        assert!(rows[2..].iter().any(|row| row.trim() == "abc"));
    }

    #[test]
    fn without_title_text_is_centered_in_the_whole_area() {
        let model = Model::new("abc", Default::default(), None);
        let rows = render(&model, 11, 5);
        assert_eq!(rows[2].trim(), "abc");
    }
}
