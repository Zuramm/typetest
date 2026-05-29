use logic::{correct_input_naive, grapheme_count, output_text, slice_from_grapheme, Input, InputKind};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

use super::model::Model;

pub fn view(frame: &mut Frame, model: &Model) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1)])
        .split(area);

    let test = model.runner().expected();
    let inputs = model.runner().inputs();
    let paragraph = Paragraph::new(Line::from(test_spans(test, inputs))).wrap(Wrap { trim: true });
    frame.render_widget(paragraph, chunks[0]);
}

fn test_spans(test: &str, inputs: &[Input]) -> Vec<Span<'static>> {
    let (positions, corrections, typed, _) = correct_input_naive(test, inputs);
    let mut spans: Vec<Span<'static>> = output_text(&positions, &corrections, &typed)
        .into_iter()
        .map(|(kind, text)| Span::styled(text.to_owned(), style_for_kind(kind)))
        .collect();

    if grapheme_count(&typed) < grapheme_count(test) {
        spans.push(Span::styled(
            slice_from_grapheme(test, grapheme_count(&typed)).to_owned(),
            style_for_kind(InputKind::Missed),
        ));
    }

    spans
}

fn style_for_kind(kind: InputKind) -> Style {
    match kind {
        InputKind::Correct => Style::default(),
        InputKind::Incorrect | InputKind::Additional => {
            Style::default().fg(Color::Red).add_modifier(Modifier::UNDERLINED)
        }
        InputKind::Missed => Style::default().fg(Color::Magenta),
    }
}
