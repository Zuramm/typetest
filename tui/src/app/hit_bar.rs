//! The hit error bar: four rows under the text, the drift's value over its pointer, a track
//! whose middle is a keystroke exactly on time, and labels for the middle and the edges below. Early keystrokes
//! tick to the left, late ones to the right, and each tick fades out so the rhythm can be read
//! peripherally. Unlabelled marks on the track show where each zone ends.

use std::time::{Duration, Instant};

use logic::{Drift, Hit, HitReference, HitZone, ACCEPTABLE_SHARE, PERFECT_SHARE, TRACK_SHARE};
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
    [PERFECT_SHARE, ACCEPTABLE_SHARE]
        .iter()
        .any(|share| distance == (share / TRACK_SHARE * HALF as f64).round() as i32)
}

fn zone_at(column: u16) -> HitZone {
    let share = (column as i32 - HALF).abs() as f64 / HALF as f64 * TRACK_SHARE;
    if share <= PERFECT_SHARE {
        HitZone::Perfect
    } else if share <= ACCEPTABLE_SHARE {
        HitZone::Acceptable
    } else {
        HitZone::OffBeat
    }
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
        render(&mut buffer, area, HitReference::cadence(60.0), hits, drift, now);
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
    fn empty_bar_shows_track_zone_ends_and_labels() {
        let rows = rows(&[], None, Instant::now());
        assert_eq!(rows[0].trim(), "");
        assert_eq!(rows[1].trim(), "");
        // Zone ends at ±10% (4 columns from the middle) and ±25% (10 columns).
        assert_eq!(rows[2], "──────────┴─────┴───┼───┴─────┴──────────");
        assert_eq!(rows[3], "-100ms             0ms             +100ms");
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
        assert_eq!(zone_at(24), HitZone::Perfect);
        assert_eq!(zone_at(25), HitZone::Acceptable);
        assert_eq!(zone_at(30), HitZone::Acceptable);
        assert_eq!(zone_at(31), HitZone::OffBeat);
        assert_eq!(zone_at(0), HitZone::OffBeat);
    }
}
