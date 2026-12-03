//! The hit error bar: four rows under the text, the drift's value over its pointer, a track
//! whose middle is a keystroke exactly on time, and labels for the middle and the edges below. Early keystrokes
//! tick to the left, late ones to the right, and each tick fades out so the rhythm can be read
//! peripherally. Unlabelled marks on the track show where each zone ends.

use std::time::{Duration, Instant};

use logic::{
    average, bin, histogram, spread, zone_end, Drift, Hit, HitReference, HitZone, HEATMAP_BINS,
};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};

/// Odd, so there is a middle column for 0 ms.
pub const WIDTH: u16 = 41;
pub const HEIGHT: u16 = 4;
const HALF: i32 = (WIDTH as i32 - 1) / 2;
const FADE: Duration = Duration::from_millis(1500);

const PERFECT: (u8, u8, u8) = (80, 160, 255);
const ACCEPTABLE: (u8, u8, u8) = (90, 200, 110);
const OFF_BEAT: (u8, u8, u8) = (230, 170, 60);
const FADED: (u8, u8, u8) = (60, 60, 60);

/// Column of a track position (`-1.0..=1.0`), 0-based from the left edge.
fn column(position: f64) -> u16 {
    (HALF + (position * HALF as f64).round() as i32).clamp(0, WIDTH as i32 - 1) as u16
}

/// Whether `column` is the last one of a zone (but not the track's edge).
fn is_zone_end(column: u16) -> bool {
    let distance = (column as i32 - HALF).abs();
    [HitZone::Perfect, HitZone::Acceptable]
        .iter()
        .any(|&zone| distance == (zone_end(zone) * HALF as f64).round() as i32)
}

fn zone_at(column: u16) -> HitZone {
    logic::zone_at((column as i32 - HALF) as f64 / HALF as f64)
}

fn zone_rgb(zone: HitZone) -> (u8, u8, u8) {
    match zone {
        HitZone::Perfect => PERFECT,
        HitZone::Acceptable => ACCEPTABLE,
        HitZone::OffBeat => OFF_BEAT,
    }
}

fn mix(from: (u8, u8, u8), to: (u8, u8, u8), t: f64) -> Color {
    let lerp = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
    Color::Rgb(lerp(from.0, to.0), lerp(from.1, to.1), lerp(from.2, to.2))
}

/// Draws into `area`, which must be [`WIDTH`]×[`HEIGHT`].
pub fn render(
    buffer: &mut Buffer,
    area: Rect,
    reference: HitReference,
    hits: &[Hit],
    drift: Option<Drift>,
    sweep: Option<f64>,
    now: Instant,
) {
    let pointer_y = area.y + 1;
    let track_y = area.y + 2;
    for col in 0..WIDTH {
        let (symbol, color) = if col as i32 == HALF {
            ("┼", Color::White)
        } else if is_zone_end(col) {
            ("┴", mix(zone_rgb(zone_at(col)), FADED, 0.3))
        } else {
            ("─", mix(zone_rgb(zone_at(col)), FADED, 0.6))
        };
        set(buffer, area.x + col, track_y, symbol, color);
    }

    let label_y = area.y + 3;
    let (early, late) = reference.edge_labels();
    let label = Color::Rgb(FADED.0 * 2, FADED.1 * 2, FADED.2 * 2);
    write(buffer, area.x, label_y, &early, label);
    let center = "0ms";
    write(buffer, area.x + HALF as u16 - (center.len() as u16 - 1) / 2, label_y, center, label);
    write(buffer, area.x + WIDTH - late.len() as u16, label_y, &late, label);

    // Oldest first, so a newer tick on the same column wins.
    for hit in hits {
        let age = now.saturating_duration_since(hit.at);
        if age >= FADE {
            continue;
        }
        let t = age.as_secs_f64() / FADE.as_secs_f64();
        let symbol = if t < 1.0 / 3.0 {
            "┃"
        } else if t < 2.0 / 3.0 {
            "│"
        } else {
            "┆"
        };
        set(buffer, area.x + column(hit.position), track_y, symbol, mix(zone_rgb(hit.zone), FADED, t));
    }

    // Where a key pressed now would land; the next keystroke leaves its tick there.
    if let Some(position) = sweep {
        set(buffer, area.x + column(position), track_y, "●", Color::White);
    }

    if let Some(drift) = drift {
        let col = column(drift.position);
        set(buffer, area.x + col, pointer_y, "▼", Color::White);
        // The value centered over the pointer, kept inside the bar.
        let value = drift.label();
        let len = value.chars().count() as u16;
        let start = (col + 1).saturating_sub(len.div_ceil(2)).min(WIDTH - len);
        write(buffer, area.x + start, area.y, &value, Color::White);
    }
}

fn write(buffer: &mut Buffer, x: u16, y: u16, text: &str, color: Color) {
    buffer.set_string(x, y, text, Style::new().fg(color));
}

fn set(buffer: &mut Buffer, x: u16, y: u16, symbol: &str, color: Color) {
    if let Some(cell) = buffer.cell_mut(Position::new(x, y)) {
        cell.set_symbol(symbol).set_style(Style::new().fg(color));
    }
}

/// One printed cell of the end-of-test heatmap: a symbol and its color, if any.
pub type HeatCell = (char, Option<(u8, u8, u8)>);

const HEAT_LOW: (u8, u8, u8) = (40, 40, 90);
const HEAT_MID: (u8, u8, u8) = (80, 160, 255);
const HEAT_HIGH: (u8, u8, u8) = (255, 225, 110);
const HEAT_ROWS: usize = 2;

/// Color of a bin holding `share` (0..=1) of the busiest bin's hits.
fn heat_rgb(share: f64) -> (u8, u8, u8) {
    let lerp = |a: (u8, u8, u8), b: (u8, u8, u8), t: f64| {
        let channel = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
        (channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
    };
    if share < 0.5 {
        lerp(HEAT_LOW, HEAT_MID, share * 2.0)
    } else {
        lerp(HEAT_MID, HEAT_HIGH, (share - 0.5) * 2.0)
    }
}

fn text_cells(row: &mut [HeatCell], start: usize, text: &str, color: (u8, u8, u8)) {
    for (cell, c) in row.iter_mut().skip(start).zip(text.chars()) {
        *cell = (c, Some(color));
    }
}

/// The end-of-test heatmap, one column per bin of the live bar: the average's value and
/// pointer, two rows of blocks colored by how many hits each bin got, a `├──┤` bracket for one
/// standard deviation around the mean with its value, and the edge labels.
pub fn heatmap(reference: HitReference, hits: &[Hit]) -> Vec<Vec<HeatCell>> {
    let width = HEATMAP_BINS;
    let blank = vec![(' ', None); width];
    let label = (FADED.0 * 2, FADED.1 * 2, FADED.2 * 2);
    let white = (255, 255, 255);

    let mut value_row = blank.clone();
    let mut pointer_row = blank.clone();
    if let Some(average) = average(hits) {
        let col = bin(average.position, width);
        pointer_row[col] = ('▼', Some(white));
        let value = average.label();
        let len = value.chars().count();
        text_cells(&mut value_row, (col + 1).saturating_sub(len.div_ceil(2)).min(width - len), &value, white);
    }

    let counts = histogram(hits, width);
    let max = counts.iter().copied().max().unwrap_or(0).max(1);
    let heat_row: Vec<HeatCell> = counts
        .iter()
        .enumerate()
        .map(|(col, &count)| match count {
            0 if col == width / 2 => ('┊', Some(label)),
            0 => (' ', None),
            count => ('█', Some(heat_rgb(count as f64 / max as f64))),
        })
        .collect();

    let mut bracket_row = blank.clone();
    if let Some(spread) = spread(hits) {
        let from = bin(spread.mean_position - spread.std_position, width);
        let to = bin(spread.mean_position + spread.std_position, width);
        if from == to {
            bracket_row[from] = ('│', Some(white));
        } else {
            for cell in &mut bracket_row[from + 1..to] {
                *cell = ('─', Some(white));
            }
            bracket_row[from] = ('├', Some(white));
            bracket_row[to] = ('┤', Some(white));
        }
        // The value next to the bracket, on whichever side has room.
        let value = spread.label();
        let len = value.chars().count();
        if to + 2 + len <= width {
            text_cells(&mut bracket_row, to + 2, &value, label);
        } else if from > len {
            text_cells(&mut bracket_row, from - len - 1, &value, label);
        }
    }

    let mut label_row = blank;
    let (early, late) = reference.edge_labels();
    text_cells(&mut label_row, 0, &early, label);
    text_cells(&mut label_row, width / 2 - 1, "0ms", label);
    text_cells(&mut label_row, width - late.chars().count(), &late, label);

    let mut rows = vec![value_row, pointer_row];
    rows.extend(std::iter::repeat_n(heat_row, HEAT_ROWS));
    rows.extend([bracket_row, label_row]);
    rows
}

/// [`heatmap`] as colored terminal text, for printing with the results.
pub fn heatmap_ansi(reference: HitReference, hits: &[Hit]) -> String {
    use crossterm::style::{Color as Ansi, Stylize};

    heatmap(reference, hits)
        .iter()
        .map(|row| {
            row.iter()
                .map(|&(c, color)| match color {
                    Some((r, g, b)) => c.to_string().with(Ansi::Rgb { r, g, b }).to_string(),
                    None => c.to_string(),
                })
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(at: Instant, position: f64, zone: HitZone) -> Hit {
        Hit {
            at,
            offset_ms: 0.0,
            position,
            zone,
        }
    }

    fn rows(hits: &[Hit], drift: Option<Drift>, now: Instant) -> Vec<String> {
        let area = Rect::new(0, 0, WIDTH, HEIGHT);
        let mut buffer = Buffer::empty(area);
        render(&mut buffer, area, HitReference::cadence(60.0), hits, drift, None, now);
        (0..HEIGHT)
            .map(|y| (0..WIDTH).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn ticks_land_by_position_and_decay() {
        let now = Instant::now();
        let hits = [
            hit(now - Duration::from_millis(1200), -1.0, HitZone::OffBeat),
            hit(now - Duration::from_millis(600), 0.5, HitZone::Acceptable),
            hit(now, 0.0, HitZone::Perfect),
            hit(now - Duration::from_secs(3), 1.0, HitZone::OffBeat),
        ];
        let rows = rows(&hits, Some(Drift { position: 0.25, offset_ms: 25.0 }), now);
        let track: Vec<char> = rows[2].chars().collect();
        // A tick hides the zone-end mark under it.
        assert_eq!(track[0], '┆');
        assert_eq!(track[30], '│');
        assert_eq!(track[20], '┃');
        // Faded out completely: the track shows through.
        assert_eq!(track[40], '─');
        assert_eq!(rows[1].chars().position(|c| c == '▼'), Some(25));
        assert_eq!(rows[0].find("+25ms"), Some(23));
    }

    #[test]
    fn sweep_shows_on_the_track() {
        let area = Rect::new(0, 0, WIDTH, HEIGHT);
        let mut buffer = Buffer::empty(area);
        render(&mut buffer, area, HitReference::cadence(60.0), &[], None, Some(0.5), Instant::now());
        assert_eq!(buffer[(30, 2)].symbol(), "●");
    }

    #[test]
    fn empty_bar_shows_track_zone_ends_and_labels() {
        let rows = rows(&[], None, Instant::now());
        assert_eq!(rows[0].trim(), "");
        assert_eq!(rows[1].trim(), "");
        // Zone ends at 1.125 times faster or slower (3 columns from the middle on the log
        // track) and 1.25 times (6 columns); the edges are double and half speed.
        assert_eq!(rows[2], "──────────────┴──┴──┼──┴──┴──────────────");
        assert_eq!(rows[3], "-100ms             0ms             +200ms");
    }

    #[test]
    fn value_stays_inside_the_bar_at_the_edges() {
        let at = |position: f64, offset_ms: f64| rows(&[], Some(Drift { position, offset_ms }), Instant::now());
        assert!(at(1.0, 140.0)[0].ends_with("+140ms"));
        assert!(at(-1.0, -140.0)[0].starts_with("-140ms"));
    }

    #[test]
    fn zones_widen_from_center() {
        assert_eq!(zone_at(20), HitZone::Perfect);
        assert_eq!(zone_at(23), HitZone::Perfect);
        assert_eq!(zone_at(24), HitZone::Acceptable);
        assert_eq!(zone_at(26), HitZone::Acceptable);
        assert_eq!(zone_at(27), HitZone::OffBeat);
        assert_eq!(zone_at(14), HitZone::Acceptable);
        assert_eq!(zone_at(0), HitZone::OffBeat);
    }

    fn heatmap_text(hits: &[Hit]) -> Vec<String> {
        heatmap(HitReference::cadence(60.0), hits)
            .iter()
            .map(|row| row.iter().map(|&(c, _)| c).collect::<String>())
            .collect()
    }

    #[test]
    fn heatmap_bins_hits_per_column_with_bracket_and_labels() {
        let now = Instant::now();
        let hits = [
            hit(now, -0.5, HitZone::Acceptable),
            hit(now, 0.0, HitZone::Perfect),
            hit(now, 0.0, HitZone::Perfect),
            hit(now, 0.5, HitZone::Acceptable),
        ];
        let rows = heatmap_text(&hits);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[1].chars().position(|c| c == '▼'), Some(20));
        assert_eq!(rows[2], rows[3]);
        let heat: Vec<char> = rows[2].chars().collect();
        assert_eq!((heat[10], heat[20], heat[30], heat[0]), ('█', '█', '█', ' '));
        // Mean 0, standard deviation ~0.35: columns 13 to 27.
        assert_eq!(rows[4].find('├'), Some(13));
        assert_eq!(rows[4].chars().position(|c| c == '┤'), Some(27));
        assert!(rows[4].contains("σ 0ms"));
        assert_eq!(rows[5], "-100ms             0ms             +200ms");
    }

    #[test]
    fn busiest_bin_is_brightest() {
        let now = Instant::now();
        let hits = [hit(now, 0.0, HitZone::Perfect), hit(now, 0.0, HitZone::Perfect), hit(now, 0.5, HitZone::Acceptable)];
        let rows = heatmap(HitReference::Core, &hits);
        assert_eq!(rows[2][20].1, Some(HEAT_HIGH));
        assert_eq!(rows[2][30].1, Some(heat_rgb(0.5)));
        assert_eq!(heat_rgb(0.5), HEAT_MID);
    }
}
