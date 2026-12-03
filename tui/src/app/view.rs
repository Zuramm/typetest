use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use std::time::Instant;

use ratatui::Frame;

use logic::{build_display, drift, hits, pace_caret, sweep};

use super::display::{cursor_position, grapheme_cell, lines_for_wrap, PACE_STYLE};
use super::hit_bar;
use super::model::Model;

const MAX_TEXT_WIDTH: u16 = 80;

pub fn view(frame: &mut Frame, model: &Model, now: Instant) {
    let mut area = frame.area();

    let timer = model.timer_text();
    if model.title().is_some() || timer.is_some() {
        let [title_area, _, rest] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        if let Some(title) = model.title() {
            let title = Paragraph::new(title)
                .style(Style::default().add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            frame.render_widget(title, title_area);
        }
        if let Some(timer) = timer {
            let timer = Paragraph::new(format!("{timer} "))
                .style(Style::default().add_modifier(Modifier::DIM))
                .alignment(Alignment::Right);
            frame.render_widget(timer, title_area);
        }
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
    let parts = build_display(test, inputs, model.runner().correction_mode());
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
        .and_then(|wpm| pace_caret(model.runner(), &parts, wpm, now))
        .and_then(|position| grapheme_cell(&parts, width, position as usize));
    if let Some((col, row)) = pace {
        if row < text_area.height {
            let position = Position::new(text_area.x + col, text_area.y + row);
            if let Some(cell) = frame.buffer_mut().cell_mut(position) {
                cell.set_style(PACE_STYLE);
            }
        }
    }

    // A blank row under the text, then the bar, centered; left out if it doesn't fit.
    if let Some(reference) = model.hit_reference() {
        let bar_y = text_area.bottom() + 1;
        let full = frame.area();
        if area.width >= hit_bar::WIDTH && bar_y + hit_bar::HEIGHT <= full.bottom() {
            let bar = Rect::new(
                area.x + (area.width - hit_bar::WIDTH) / 2,
                bar_y,
                hit_bar::WIDTH,
                hit_bar::HEIGHT,
            );
            let runner = model.runner();
            let hits = hits(runner.timestamps(), runner.inputs(), reference);
            let sweep = sweep(runner.timestamps(), runner.inputs(), reference, now);
            hit_bar::render(frame.buffer_mut(), bar, reference, &hits, drift(&hits), sweep, now);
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
        let model = Model::new("abc", Default::default(), Some("batch 3".into()), None, None);
        let rows = render(&model, 11, 5);
        assert_eq!(rows[0], "  batch 3  ");
        assert_eq!(rows[1].trim(), "");
        assert!(rows[2..].iter().any(|row| row.trim() == "abc"));
    }

    #[test]
    fn timer_shows_typed_time_against_the_limit() {
        use super::super::model::Timer;

        let mut model = Model::new("abc", Default::default(), Some("t".into()), None, None).with_timer(Some(Timer {
            typed_before: 130.0,
            limit_minutes: 15.0,
        }));
        // A single keystroke adds no time yet (first to last keystroke).
        model.session_mut().key(logic::Keystroke::Char('a'));
        let rows = render(&model, 40, 5);
        assert!(rows[0].ends_with("2:10 / 15:00 "), "{:?}", rows[0]);
        assert_eq!(rows[0].trim_start().chars().next(), Some('t'));
    }

    #[test]
    fn without_title_text_is_centered_in_the_whole_area() {
        let model = Model::new("abc", Default::default(), None, None, None);
        let rows = render(&model, 11, 5);
        assert_eq!(rows[2].trim(), "abc");
    }

    #[test]
    fn pace_caret_starts_with_first_keystroke() {
        use std::time::Duration;

        let mut model = Model::new("abcdef", Default::default(), None, Some(60.0), None);
        let now = Instant::now();
        assert_eq!(render_at(&model, 6, 1, now).1, vec![]);

        model.session_mut().key(logic::Keystroke::Char('a'));
        let start = *model.runner().timestamps().first().unwrap();
        // 60 wpm = 5 graphemes per second: after 0.5 s the caret is on the third one.
        assert_eq!(render_at(&model, 6, 1, start + Duration::from_millis(500)).1, vec![(2, 0)]);
        // Past the end of the text there is nothing to highlight.
        assert_eq!(render_at(&model, 6, 1, start + Duration::from_secs(5)).1, vec![]);
    }

    #[test]
    fn hit_error_bar_sits_under_the_text() {
        let model = Model::new("abc", Default::default(), None, None, Some(logic::HitReference::Core));
        let rows = render(&model, 45, 11);
        // The text, a blank row, then the pointer row, the track and the labels.
        let text = rows.iter().position(|row| row.trim() == "abc").unwrap();
        assert_eq!(rows[text + 1].trim(), "");
        assert!(rows[text + 4].contains('┼'));
        assert_eq!(rows[text + 5].trim(), "-50%               0ms              +100%");
    }

    #[test]
    fn hit_error_bar_is_left_out_when_too_narrow() {
        let model = Model::new("abc", Default::default(), None, None, Some(logic::HitReference::Core));
        let rows = render(&model, 30, 11);
        assert!(rows.iter().all(|row| !row.contains('┼')));
    }
}
