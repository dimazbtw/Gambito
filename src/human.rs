//! Moves like a person's: Gambito's own network, trained on people's games (see DEVELOPMENT.md). It sees the position
//! as the side to move does, knows the ratings, and gives the odds that a person plays each move.
use shakmaty::{CastlingSide, Chess, EnPassantMode, Move, Position, Role, Square};
use std::sync::OnceLock;

/// The strongest person it plays like (Lichess rating); above this it has not been measured.
pub const MAX: u32 = 2200;
/// How many moves get a look from the engine before one is played.
pub const LOOK: usize = 8;
/// Every game here is taken as a rapid one (1 blitz, 2 rapid, 3 classical).
const RAPID: usize = 2;

const C: usize = 96; // channels
const K: usize = 32; // width of the rating's part and of the last step
const PLANES: usize = 19;
const W: usize = 10; // side of a plane with its border

/// A layer: `i` numbers in, its weights (for each number out, then each in), and what is added to each number out.
struct Layer { i: usize, w: Vec<f32>, b: Vec<f32> }
struct Block { a: Layer, who: Layer, b: Layer, down: Layer, up: Layer }
struct Net { who: Layer, stem: Layer, pos: Vec<f32>, blocks: Vec<Block>, src: Layer, dst: Layer }

/// A 16-bit float (the weights are kept in half the space).
fn half(h: u16) -> f32 {
    let (s, e, f) = (if h >> 15 == 1 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f32 / 1024.0);
    if e == 0 { s * f * 2f32.powi(-14) } else { s * (1.0 + f) * 2f32.powi(e - 15) }
}

struct Weights(&'static [u8]);
impl Weights {
    fn take(&mut self, n: usize) -> Vec<f32> {
        let (a, rest) = self.0.split_at(n * 2);
        self.0 = rest;
        a.chunks_exact(2).map(|b| half(u16::from_le_bytes([b[0], b[1]]))).collect()
    }
    /// `k`: weights between two planes (9 for a 3x3 step, else 1)
    fn layer(&mut self, i: usize, o: usize, k: usize) -> Layer { Layer { i, w: self.take(i * o * k), b: self.take(o) } }
}

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| {
        let mut f = Weights(include_bytes!("../assets/human.net"));
        let net = Net {
            who: f.layer(6, K, 1), stem: f.layer(PLANES, C, 9), pos: f.take(C * 64),
            blocks: (0..8).map(|_| Block { a: f.layer(C, C, 9), who: f.layer(K, C, 1), b: f.layer(C, C, 9), down: f.layer(C, C / 4, 1), up: f.layer(C / 4, C, 1) }).collect(),
            src: f.layer(C, K, 1), dst: f.layer(C, K, 1),
        };
        assert!(f.0.is_empty(), "human.net: wrong size");
        net
    })
}

fn relu(x: &mut [f32]) { for v in x { *v = v.max(0.0); } }

fn linear(l: &Layer, x: &[f32]) -> Vec<f32> {
    l.b.iter().zip(l.w.chunks_exact(l.i)).map(|(b, w)| b + w.iter().zip(x).map(|(w, x)| w * x).sum::<f32>()).collect()
}

/// Each square from itself and the eight around it. `x`: planes of 64 squares.
fn conv3(l: &Layer, x: &[f32]) -> Vec<f32> {
    let mut pad = vec![[0f32; W * W]; l.i];
    for (p, x) in pad.iter_mut().zip(x.chunks_exact(64)) { for r in 0..8 { p[(r + 1) * W + 1..][..8].copy_from_slice(&x[r * 8..][..8]); } }
    let mut y = vec![0f32; l.b.len() * 64];
    for ((y, b), w) in y.chunks_exact_mut(64).zip(&l.b).zip(l.w.chunks_exact(l.i * 9)) {
        y.fill(*b);
        for (p, k) in pad.iter().zip(w.chunks_exact(9)) {
            for (r, y) in y.chunks_exact_mut(8).enumerate() {
                for (j, k) in k.chunks_exact(3).enumerate() {
                    let p: &[f32; W] = p[(r + j) * W..][..W].try_into().unwrap();
                    for f in 0..8 { y[f] += k[0] * p[f] + k[1] * p[f + 1] + k[2] * p[f + 2]; }
                }
            }
        }
    }
    y
}

/// Each square from itself only.
fn conv1(l: &Layer, x: &[f32]) -> Vec<f32> {
    let mut y = vec![0f32; l.b.len() * 64];
    for ((y, b), w) in y.chunks_exact_mut(64).zip(&l.b).zip(l.w.chunks_exact(l.i)) {
        y.fill(*b);
        for (x, w) in x.chunks_exact(64).zip(w) { for s in 0..64 { y[s] += w * x[s]; } }
    }
    y
}

/// The score of every way from a square to another (from * 64 + to), seen by the side to move.
fn run(pos: &Chess, last: Option<(Square, Square)>, me: u32, op: u32, tc: usize) -> Vec<f32> {
    let (n, c) = (net(), pos.turn());
    let mut x = vec![0f32; PLANES * 64];
    for (s, p) in pos.board().iter() { x[(p.role as usize - 1 + if p.color == c { 0 } else { 6 }) * 64 + see(s, pos)] = 1.0; }
    for (i, (col, side)) in [(c, CastlingSide::KingSide), (c, CastlingSide::QueenSide), (!c, CastlingSide::KingSide), (!c, CastlingSide::QueenSide)].into_iter().enumerate() {
        if pos.castles().has(col, side) { x[(12 + i) * 64..][..64].fill(1.0); }
    }
    if let Some(s) = pos.ep_square(EnPassantMode::Legal) { for r in 0..8 { x[16 * 64 + r * 8 + usize::from(s) % 8] = 1.0; } }
    if let Some((a, b)) = last { x[17 * 64 + see(a, pos)] = 1.0; x[18 * 64 + see(b, pos)] = 1.0; }
    let e = (me as f32 - 1700.0) / 500.0;
    let is = |t: usize| (tc == t) as u8 as f32;
    let mut who = linear(&n.who, &[e, e * e, (op as f32 - me as f32) / 200.0, is(1), is(2), is(3)]);
    relu(&mut who);
    let mut h = conv3(&n.stem, &x);
    for (h, p) in h.iter_mut().zip(&n.pos) { *h += p; }
    relu(&mut h);
    for b in &n.blocks {
        let mut y = conv3(&b.a, &h);
        for (y, u) in y.chunks_exact_mut(64).zip(linear(&b.who, &who)) { for v in y { *v += u; } }
        relu(&mut y);
        let y = conv3(&b.b, &y);
        let mean: Vec<f32> = y.chunks_exact(64).map(|p| p.iter().sum::<f32>() / 64.0).collect();
        let mut d = linear(&b.down, &mean);
        relu(&mut d);
        for ((h, y), g) in h.chunks_exact_mut(64).zip(y.chunks_exact(64)).zip(linear(&b.up, &d)) {
            let k = 1.0 / (1.0 + (-g).exp());
            for (h, y) in h.iter_mut().zip(y) { *h += y * k; }
        }
        relu(&mut h);
    }
    let (a, b) = (conv1(&n.src, &h), conv1(&n.dst, &h));
    let mut out = vec![0f32; 4096];
    for (a, b) in a.chunks_exact(64).zip(b.chunks_exact(64)) {
        for (row, a) in out.chunks_exact_mut(64).zip(a) { for (v, b) in row.iter_mut().zip(b) { *v += a * b; } }
    }
    for v in &mut out { *v /= (K as f32).sqrt(); }
    out
}

/// A square as the side to move sees it.
fn see(s: Square, pos: &Chess) -> usize { usize::from(s) ^ if pos.turn().is_white() { 0 } else { 56 } }

/// Every move with the odds that a person of that rating plays it, likeliest first (a pawn always becomes a queen).
pub fn odds(pos: &Chess, last: Option<(Square, Square)>, elo: u32) -> Vec<(Move, f32)> {
    let out = run(pos, last, elo, elo, RAPID);
    let mut v: Vec<(Move, f32)> = pos.legal_moves().into_iter().filter(|m| m.promotion().is_none_or(|r| r == Role::Queen))
        .filter_map(|m| { let s = out[see(m.from()?, pos) * 64 + see(crate::dest(&m), pos)]; Some((m, s)) }).collect();
    let top = v.iter().fold(f32::MIN, |a, x| a.max(x.1));
    for x in &mut v { x.1 = (x.1 - top).exp(); }
    let sum: f32 = v.iter().map(|x| x.1).sum();
    for x in &mut v { x.1 /= sum; }
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v
}

/// The moves a person may well play: never empty when there is a legal one.
pub fn likely(pos: &Chess, last: Option<(Square, Square)>, elo: u32) -> Vec<(Move, f32)> {
    let mut v = odds(pos, last, elo);
    let n = v.iter().take(LOOK).filter(|x| x.1 > 0.01).count();
    v.truncate(n.max(1));
    v
}

/// On its own the network gives away more than people do, above all at high ratings: how much of the mistakes to hold back.
fn caution(elo: u32) -> f64 {
    let p = [(1000.0, 0.01), (1500.0, 0.03), (1900.0, 0.05), (2300.0, 0.08)];
    let (e, k) = (elo as f64, p.iter().position(|x| elo as f64 <= x.0).unwrap_or(3).max(1));
    let (a, b) = (p[k - 1], p[k]);
    a.1 + (b.1 - a.1) * (e - a.0) / (b.0 - a.0)
}

/// How likely each move is when part of the mistakes is held back. `lost`: the winning chances (0..100) each gives away.
pub fn weights(odds: &[(Move, f32)], lost: &[f64], elo: u32) -> Vec<f64> {
    odds.iter().zip(lost).map(|(x, l)| x.1 as f64 * (-caution(elo) * l).exp()).collect()
}

/// Picks one by its weight; `r` is 0..1, at random.
pub fn pick(w: &[f64], r: f64) -> usize {
    let mut r = r * w.iter().sum::<f64>();
    w.iter().position(|w| { r -= w; r < 0.0 }).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(fen: &str) -> Chess { fen.parse::<shakmaty::fen::Fen>().unwrap().into_position(shakmaty::CastlingMode::Standard).unwrap() }

    // The sample of the approved design: 35% of people rated 1450 castle here and lose a knight.
    #[test]
    fn people_castle_into_trouble() {
        let p = at("r3kb1r/ppp2ppp/2np1q2/8/3PP1b1/P1N2N2/1PP1B1PP/R2QK2R w KQkq - 1 11");
        let o = odds(&p, Some((Square::D8, Square::F6)), 1450);
        assert!((o.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-4);
        assert!(o[0].0.is_castle() && (0.33..0.37).contains(&o[0].1), "{:?}", o[0]);
    }

    #[test]
    fn mistakes_are_held_back_more_at_high_ratings() {
        assert!((caution(1000) - 0.01).abs() < 1e-9 && (caution(1700) - 0.04).abs() < 1e-9 && caution(2200) > 0.07 && caution(2200) < 0.08);
        assert_eq!((pick(&[0.5, 0.3, 0.2], 0.0), pick(&[0.5, 0.3, 0.2], 0.6), pick(&[0.5, 0.3, 0.2], 0.99)), (0, 1, 2));
    }

    // Against PyTorch, when the training folder is there: cargo test --release same_as_torch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn same_as_torch() {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string("../human/runs/check.json").unwrap()).unwrap();
        let (mut worst, mut t) = (0f64, std::time::Duration::ZERO);
        for q in v.as_array().unwrap() {
            let p = at(q["fen"].as_str().unwrap());
            let n = |k: &str| q[k].as_u64().unwrap() as u32;
            let sq = |i: usize| { let s = q["last"][i].as_u64().unwrap() as u32; (s < 64).then(|| Square::new(s ^ if p.turn().is_white() { 0 } else { 56 })) };
            let t0 = std::time::Instant::now();
            let o = run(&p, sq(0).zip(sq(1)), n("me"), n("op"), n("tc") as usize);
            t += t0.elapsed();
            for (a, b) in o.iter().zip(q["out"].as_array().unwrap()) { worst = worst.max((*a as f64 - b.as_f64().unwrap()).abs()); }
        }
        println!("{} positions, worst difference {worst:.4}, {:?} each", v.as_array().unwrap().len(), t / v.as_array().unwrap().len() as u32);
        assert!(worst < 0.05);
    }
}
