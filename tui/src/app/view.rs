use ratatui::layout::{Alignment, Constraint, Layout, Position};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use std::time::Instant;

use ratatui::Frame;

use logic::{build_display, pace_grapheme};

use super::display::{cursor_position, grapheme_cell, lines_for_wrap, PACE_STYLE};
use super::model::Model;

const MAX_TEXT_WIDTH: u16 = 80;

pub fn view(frame: &mut Frame, model: &Model, now: Instant) {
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

    // Terminal cells can't show a fraction, so the pace caret steps a whole grapheme at a time.
    let pace = model
        .pace_wpm()
        .and_then(|wpm| pace_grapheme(model.runner(), wpm, now))
        .and_then(|position| grapheme_cell(&parts, width, position as usize));
    if let Some((col, row)) = pace {
        if row < text_area.height {
            let position = Position::new(text_area.x + col, text_area.y + row);
            if let Some(cell) = frame.buffer_mut().cell_mut(position) {
                cell.set_style(PACE_STYLE);
            }
        }
    }

    let (col, row) = cursor_position(&parts, width);
    frame.set_cursor_position(Position::new(text_area.x + col, text_area.y + row));
}

#[cfg(test)]
mod tests {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    use super::*;

    fn render(model: &Model, width: u16, height: u16) -> Vec<String> {
        render_at(model, width, height, Instant::now()).0
    }

    /// Rows of text plus the cells drawn with the pace caret's style.
    fn render_at(model: &Model, width: u16, height: u16, now: Instant) -> (Vec<String>, Vec<(u16, u16)>) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| view(frame, model, now)).unwrap();
        let buffer = terminal.backend().buffer();
        let rows = (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        let pace = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .filter(|&(x, y)| buffer[(x, y)].bg == PACE_STYLE.bg.unwrap())
            .collect();
        (rows, pace)
    }

    #[test]
    fn title_is_on_the_top_row_and_text_below() {
        let model = Model::new("abc", Default::default(), Some("batch 3".into()), None);
        let rows = render(&model, 11, 5);
        assert_eq!(rows[0], "  batch 3  ");
        assert_eq!(rows[1].trim(), "");
        assert!(rows[2..].iter().any(|row| row.trim() == "abc"));
    }

    #[test]
    fn without_title_text_is_centered_in_the_whole_area() {
        let model = Model::new("abc", Default::default(), None, None);
        let rows = render(&model, 11, 5);
        assert_eq!(rows[2].trim(), "abc");
    }

    #[test]
    fn pace_caret_starts_with_first_keystroke() {
        use std::time::Duration;

        let mut model = Model::new("abcdef", Default::default(), None, Some(60.0));
        let now = Instant::now();
        assert_eq!(render_at(&model, 6, 1, now).1, vec![]);

        model.session_mut().key(logic::Keystroke::Char('a'));
        let start = *model.runner().timestamps().first().unwrap();
        // 60 wpm = 5 graphemes per second: after 0.5 s the caret is on the third one.
        assert_eq!(render_at(&model, 6, 1, start + Duration::from_millis(500)).1, vec![(2, 0)]);
        // Past the end of the text there is nothing to highlight.
        assert_eq!(render_at(&model, 6, 1, start + Duration::from_secs(5)).1, vec![]);
    }
}
