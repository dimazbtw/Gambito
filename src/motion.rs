//! Motion rules, in one place. They come from published animation standards (Emil Kowalski's design-engineering
//! notes, Material motion, Apple's HIG, and what chess.com does with 0.1-0.25 s tokens):
//!  - nothing animates forever: every animation is short (mostly under 300 ms) and ends, so an idle window draws nothing;
//!  - entrances ease out (they start fast, so the screen feels responsive); nothing grows from zero size;
//!  - what is done hundreds of times (moving pieces with the keyboard, legal-move dots) is not decorated;
//!  - celebrations are for rare events (a record, a win);
//!  - "Show animations in Windows" off, or Settings -> Animations off, turns it all down to instant changes.
use eframe::egui::{self, Rect, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(true);

pub fn on() -> bool { ON.load(Ordering::Relaxed) }
pub fn set_on(v: bool) { ON.store(v, Ordering::Relaxed); }

/// The Windows setting "Show animations in Windows" (Accessibility > Visual effects).
#[cfg(windows)]
pub fn system_allows() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" { fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, winini: u32) -> i32; }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut v: i32 = 1;
    // SAFETY: the call writes one BOOL into `v`
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut v, 0) };
    ok == 0 || v != 0
}
#[cfg(not(windows))]
pub fn system_allows() -> bool { true }

/// A strong ease-out (like cubic-bezier(0.23, 1, 0.32, 1)): fast start, long settle.
pub fn ease_out(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4) }

/// Pieces: what the hand does hundreds of times a day, so it is quick. A piece let go settles in 0.1 s; one that travels
/// takes 0.15 to 0.23 s, a little longer the further it goes; a held piece is 12% bigger.
pub const DROP: f64 = 0.1;
pub const ROOK: f64 = 0.2; // the rook of a castling
pub const LIFT: f32 = 1.12;
pub const FALL: f64 = 0.52; // the king falling at checkmate
pub fn slide(from: shakmaty::Square, to: shakmaty::Square) -> f64 {
    let d = |a: u32, b: u32| a.abs_diff(b) as f64;
    let (f, r) = (d(from.file().into(), to.file().into()), d(from.rank().into(), to.rank().into()));
    (0.15 + 0.012 * f.hypot(r)).min(0.23) * slow()
}
/// Dev: GAMBITO_SLOWMO=10 makes the pieces ten times slower, to look at them frame by frame.
pub fn slow() -> f64 {
    static F: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *F.get_or_init(|| std::env::var("GAMBITO_SLOWMO").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0))
}
/// The curve of a sliding piece: softer than `ease_out`, so the eye can follow it.
pub fn ease_slide(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }
/// How far the king has turned (radians) at `k` (0..1): it tips over, hits the board, rebounds a little and lies still.
pub fn fall(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    if k < 0.6 { 1.466 * (k / 0.6).powi(2) } else if k < 0.8 { mix(1.466, 1.344, ease_out((k - 0.6) / 0.2)) } else { mix(1.344, 1.396, (k - 0.8) / 0.2) }
}

/// Ease-out with a small overshoot, for things that "land" (a record, a counter that just changed).
pub fn ease_out_back(t: f32) -> f32 {
    let (c1, c3) = (1.70158f32, 2.70158f32);
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + c3 * t.powi(3) + c1 * t.powi(2)
}

/// A strong ease-in-out (like cubic-bezier(0.77, 0, 0.175, 1)): for things that move across the screen.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 8.0 * t.powi(4) } else { 1.0 - (-2.0 * t + 2.0).powi(4) / 2.0 }
}

/// A value that glides to its target with an ease-in-out (egui's own animate_value is linear). Retargets from where
/// it is, so it is safe to change the target in the middle of a move. Instant when animations are off.
pub fn glide(ctx: &egui::Context, id: egui::Id, target: f32, secs: f32) -> f32 {
    if !on() { return target; }
    let now = ctx.input(|i| i.time);
    let (from, to, t0) = ctx.data_mut(|d| d.get_temp::<(f32, f32, f64)>(id)).unwrap_or((target, target, now));
    let at = |f: f32, to: f32, t0: f64| { let k = ((now - t0) as f32 / secs).clamp(0.0, 1.0); (f + (to - f) * ease_in_out(k), k) };
    let (mut from, mut to, mut t0) = (from, to, t0);
    if (to - target).abs() > f32::EPSILON {
        let (cur, _) = at(from, to, t0);
        (from, to, t0) = (cur, target, now);
    }
    ctx.data_mut(|d| d.insert_temp(id, (from, to, t0)));
    let (v, k) = at(from, to, t0);
    if k < 1.0 { ctx.request_repaint(); }
    v
}

/// Confetti over `area`: `age` seconds since the event, fades out at 2.5 s. Deterministic (no randomness to store).
pub fn confetti(p: &egui::Painter, area: Rect, age: f32, colors: &[egui::Color32]) {
    if !on() || age >= 2.5 { return; }
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % 1000) as f32 / 1000.0 };
    for _ in 0..70 {
        let x0 = area.left() + next() * area.width();
        let v = 120.0 + next() * 260.0;
        let phase = next() * 100.0;
        let col = colors[(next() * colors.len() as f32) as usize % colors.len()];
        let y = area.top() - 20.0 + v * age + 140.0 * age * age;
        let x = x0 + (age * 3.0 + phase).sin() * 18.0;
        if y < area.bottom() {
            p.rect_filled(Rect::from_center_size(egui::Pos2::new(x, y), Vec2::new(7.0, 4.0)), 1.0, col.gamma_multiply((1.0 - age / 2.5).max(0.0)));
        }
    }
}

/// A placeholder row while something loads (a pulse, not a spinner): a badge and two bars.
pub fn skeleton_row(p: &egui::Painter, row: Rect, time: f64) {
    let pulse = if on() { 0.5 + 0.5 * (time * 4.2).sin() as f32 } else { 0.5 };
    let c = egui::Color32::from_rgb(51, 49, 45).lerp_to_gamma(egui::Color32::from_rgb(69, 66, 62), pulse);
    p.rect_filled(Rect::from_min_size(egui::Pos2::new(row.left() + 14.0, row.center().y - 14.0), Vec2::splat(28.0)), 8.0, c);
    p.rect_filled(Rect::from_min_size(egui::Pos2::new(row.left() + 56.0, row.center().y - 12.0), Vec2::new(row.width() * 0.34, 10.0)), 5.0, c);
    p.rect_filled(Rect::from_min_size(egui::Pos2::new(row.left() + 56.0, row.center().y + 5.0), Vec2::new(row.width() * 0.52, 8.0)), 4.0, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_0_and_end_at_1() {
        for f in [ease_out, ease_out_back] { assert!(f(0.0).abs() < 1e-6 && (f(1.0) - 1.0).abs() < 1e-6); }
        assert!(ease_out(0.2) > 0.5, "an ease-out is already well along at 20%");
        assert!(ease_out_back(0.6) > 1.0, "the back curve overshoots");
        assert!(ease_in_out(0.25) < 0.25 && ease_in_out(0.75) > 0.75 && (ease_in_out(0.5) - 0.5).abs() < 1e-6, "slow-fast-slow");
    }

    #[test]
    fn the_king_falls_and_lies_still() {
        assert_eq!(fall(-1.0), 0.0);
        assert!((fall(0.6) - 1.466).abs() < 1e-3 && fall(0.8) < fall(0.6) && (fall(1.0) - 1.396).abs() < 1e-3);
        use shakmaty::Square;
        assert!(slide(Square::E2, Square::E4) < slide(Square::A1, Square::H8) && slide(Square::A1, Square::H8) <= 0.23 * slow());
    }
}
