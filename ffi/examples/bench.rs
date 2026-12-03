//! How long the app's calls take per keystroke and per frame on a long text:
//! `cargo run --release -p typetest-ffi --example bench`.
use std::time::Instant;
use typetest_ffi::{HitReference, Session};

fn main() {
    let words = "the quick brown fox jumps over the lazy dog and keeps running far away ";
    let text: String = words.repeat(6).trim().to_owned(); // ~430 chars
    let session = Session::new(text.clone());
    let (mut key, mut display, mut frame) = (0.0, 0.0, 0.0);
    let mut n = 0;
    for (i, c) in text.chars().enumerate() {
        let typed = if i % 37 == 5 { 'x' } else { c };
        let t = Instant::now();
        session.key_char(typed.to_string(), 0.0);
        key += t.elapsed().as_secs_f64();
        let t = Instant::now();
        session.display();
        display += t.elapsed().as_secs_f64();
        let t = Instant::now();
        session.pace(60.0);
        session.hit_bar(HitReference::Core, 1500.0);
        frame += t.elapsed().as_secs_f64();
        n += 1;
    }
    let ms = |s: f64| s * 1000.0 / n as f64;
    println!("{} chars: key {:.3} ms, display {:.3} ms, per frame (pace + hit bar) {:.3} ms (avg); at the end:", n, ms(key), ms(display), ms(frame));
    let t = Instant::now();
    for _ in 0..20 { session.display(); }
    let d = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
    let t = Instant::now();
    for _ in 0..20 { session.pace(60.0); session.hit_bar(HitReference::Core, 1500.0); }
    let f = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
    println!("  display {:.3} ms, frame {:.3} ms", d, f);
}
