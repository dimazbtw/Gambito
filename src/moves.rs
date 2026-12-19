//! Reads a list of moves from a screenshot (chess.com, lichess, a PGN in a page...).
//! No general text recognition: at each point of a game only some thirty moves are legal, so it is enough to see which
//! of them looks most like what is written. The picture is cut into words; each legal move is laid over a word letter
//! by letter (shapes from a few common fonts, and the piece shapes of `vision`), and the line of moves that explains the
//! whole list best wins. Words that are no move (numbers, clock times, marks) are skipped at a small cost.
use crate::vision::{fill, silhouette, Templates};
use image::RgbImage;
use shakmaty::{san::SanPlus, Chess, Move, Position};
use std::collections::HashMap;

const GW: usize = 12;
const GH: usize = 16;
const CHARS: &str = "12345678abcdefghxO0-+#=NBRQKCTDSLFA9";
const DIGITS: &str = "1234567890";
/// Knight, bishop, rook, queen, king: drawn, and the letters in English, Portuguese, Spanish, French and German.
const LETTERS: [&str; 6] = ["αβγδε", "NBRQK", "CBTDR", "CATDR", "CFTDR", "SLTDK"];
const FIG: f32 = 0.12; // a figurine is never a perfect match: its fixed cost

/// A connected piece of ink: x0, y0, x1, y1 (the last two not included).
type Mark = (usize, usize, usize, usize);

/// One letter: its ink in a small grid, its shape, and its size and place next to the digits.
#[derive(Clone)]
struct Glyph { ink: [f32; GW * GH], plain: bool, aspect: f32, high: f32, foot: f32 }

impl Glyph {
    /// From the ink of a box (x0, y0, x1, y1), x1 and y1 not included. `h`: height of the digits, `base`: where they stand.
    fn new(ink: &Ink, b: Mark, h: f32, base: f32) -> Option<Glyph> {
        let (x0, y0, x1, y1) = ink.trim(b)?;
        let (w, t) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let mut g = [0f32; GW * GH];
        for j in 0..GH {
            for i in 0..GW {
                // the mean of the area under this cell
                let (ax, bx) = (x0 as f32 + w * i as f32 / GW as f32, x0 as f32 + w * (i + 1) as f32 / GW as f32);
                let (ay, by) = (y0 as f32 + t * j as f32 / GH as f32, y0 as f32 + t * (j + 1) as f32 / GH as f32);
                let (mut s, mut a) = (0.0, 0.0);
                for y in ay as usize..(by.ceil() as usize).min(ink.h) {
                    let fy = by.min(y as f32 + 1.0) - ay.max(y as f32);
                    for x in ax as usize..(bx.ceil() as usize).min(ink.w) {
                        let f = fy * (bx.min(x as f32 + 1.0) - ax.max(x as f32));
                        s += f * ink.v[y * ink.w + x];
                        a += f;
                    }
                }
                g[j * GW + i] = if a > 0.0 { s / a } else { 0.0 };
            }
        }
        // zero mean, unit length: comparing two is a product
        let m = g.iter().sum::<f32>() / g.len() as f32;
        let n = g.iter().map(|v| (v - m) * (v - m)).sum::<f32>().sqrt().max(1e-3);
        let plain = n < 0.22 * (g.len() as f32).sqrt() && m > 0.6;
        for v in &mut g { *v = (*v - m) / n; }
        Some(Glyph { ink: g, plain, aspect: w / t, high: t / h, foot: (base - y1 as f32) / h })
    }

    /// 0 = the same, 1 = nothing alike.
    fn cost(&self, o: &Glyph) -> f32 {
        // a bar or a dot has no pattern of its own: there only its shape and place count
        let same: f32 = if self.plain && o.plain { 1.0 } else { self.ink.iter().zip(&o.ink).map(|(a, b)| a * b).sum() };
        let shape = (self.aspect / o.aspect).ln().abs();
        (0.8 * (1.0 - same) + 0.35 * (shape - 0.12).max(0.0) + 0.8 * ((self.high - o.high).abs() - 0.06).max(0.0) + 0.6 * ((self.foot - o.foot).abs() - 0.06).max(0.0)).min(1.0)
    }
}

/// How much each pixel differs from what is behind it: 0 = background, 1 = text.
struct Ink { v: Vec<f32>, w: usize, h: usize }

/// How far each pixel is from the background around it.
fn against(lum: &[f32], w: usize, h: usize) -> Vec<f32> {
    // the background of each little block: the commonest brightness around it (lists have stripes and marked moves)
    const B: usize = 8;
    let (bw, bh) = (w.div_ceil(B), h.div_ceil(B));
    let mut back = vec![0f32; bw * bh];
    for j in 0..bh {
        for i in 0..bw {
            let mut n = [0u32; 32];
            for y in (j * B).saturating_sub(6)..((j + 1) * B + 6).min(h) {
                for x in (i * B).saturating_sub(12)..((i + 1) * B + 12).min(w) { n[lum[y * w + x] as usize / 8] += 1; }
            }
            let k = (0..32).max_by_key(|&k| n[k] + if k > 0 { n[k - 1] / 2 } else { 0 } + if k < 31 { n[k + 1] / 2 } else { 0 }).unwrap();
            back[j * bw + i] = k as f32 * 8.0 + 4.0;
        }
    }
    // the nearest of the backgrounds around, so that the edge of a marked move is no ink
    (0..w * h).map(|i| {
        let (x, y) = (i % w / B, i / w / B);
        (y.saturating_sub(1)..(y + 2).min(bh)).flat_map(|j| (x.saturating_sub(1)..(x + 2).min(bw)).map(move |i| (j, i))).map(|(j, k)| (lum[i] - back[j * bw + k]).abs()).fold(f32::MAX, f32::min)
    }).collect()
}

impl Ink {
    fn new(img: &RgbImage) -> Ink {
        let (w, h) = (img.width() as usize, img.height() as usize);
        // coloured letters (a blunder in red) show best in their strongest channel on dark, in their weakest on light
        let dark = img.pixels().filter(|p| p[1] < 128).count() * 2 > w * h;
        // (the thin fringes of smoothed letters don't count as colour: they cancel out in a blur)
        let soft = image::imageops::blur(img, 1.5);
        let most = |p: &image::Rgb<u8>| (p.0.into_iter().max().unwrap() as f32, p.0.into_iter().min().unwrap() as f32);
        let colour: Vec<f32> = soft.pixels().map(|p| { let (a, b) = most(p); ((a - b - 30.0) / 50.0).clamp(0.0, 1.0) }).collect();
        let channel: Vec<f32> = img.pixels().map(|p| if dark { most(p).0 } else { most(p).1 }).collect();
        let lum: Vec<f32> = img.pixels().map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
        let mut v: Vec<f32> = against(&lum, w, h).into_iter().zip(against(&channel, w, h)).zip(&colour).map(|((a, b), c)| a.max(b * c)).collect();
        let mut strong: Vec<f32> = v.iter().copied().filter(|d| *d > 50.0).collect();
        strong.sort_by(f32::total_cmp);
        let full = strong.get(strong.len() * 8 / 10).copied().unwrap_or(255.0).max(60.0);
        for d in &mut v { *d = ((*d / full - 0.22) / 0.6).clamp(0.0, 1.0); }
        Ink { v, w, h }
    }

    fn trim(&self, (x0, y0, x1, y1): Mark) -> Option<Mark> {
        let on = |x: usize, y: usize| self.v[y * self.w + x] > 0.35;
        let a = (x0..x1).find(|&x| (y0..y1).any(|y| on(x, y)))?;
        let b = (x0..x1).rev().find(|&x| (y0..y1).any(|y| on(x, y)))? + 1;
        let c = (y0..y1).find(|&y| (a..b).any(|x| on(x, y)))?;
        let d = (y0..y1).rev().find(|&y| (a..b).any(|x| on(x, y)))? + 1;
        Some((a, c, b, d))
    }

    /// The connected marks: their boxes (x1, y1 not included).
    fn marks(&self) -> Vec<Mark> {
        let mut seen = vec![false; self.v.len()];
        let mut out = vec![];
        for s in 0..self.v.len() {
            if seen[s] || self.v[s] <= 0.35 { continue; }
            let (mut stack, mut b) = (vec![s], (self.w, self.h, 0, 0));
            seen[s] = true;
            while let Some(i) = stack.pop() {
                let (x, y) = (i % self.w, i / self.w);
                b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
                for ny in y.saturating_sub(1)..(y + 2).min(self.h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(self.w) {
                        let j = ny * self.w + nx;
                        if !seen[j] && self.v[j] > 0.35 { seen[j] = true; stack.push(j); }
                    }
                }
            }
            out.push(b);
        }
        out
    }
}

/// The letters, as a few common fonts draw them (those of Windows that are there, and the app's own).
struct Shapes { glyphs: Vec<(usize, Glyph)> }

impl Shapes {
    fn new() -> Shapes {
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
        let mut fonts: Vec<Vec<u8>> = ["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf", "arial.ttf", "arialbd.ttf", "verdanab.ttf", "georgia.ttf", "consola.ttf"].iter().filter_map(|f| std::fs::read(dir.join(f)).ok()).collect();
        fonts.push(include_bytes!("../assets/fonts/Inter.ttf").to_vec());
        fonts.push(include_bytes!("../assets/fonts/Outfit-SemiBold.ttf").to_vec());
        let mut glyphs = vec![];
        for f in fonts {
            let mut opt = resvg::usvg::Options::default();
            opt.fontdb_mut().load_font_data(f);
            let Some(name) = opt.fontdb.faces().next().and_then(|x| x.families.first()).map(|x| x.0.clone()) else { continue };
            opt.font_family = name;
            // every letter in a cell of its own, in one picture
            let (cell, n) = (64usize, CHARS.chars().count());
            let text: String = CHARS.chars().enumerate().map(|(i, c)| format!("<text x=\"{}\" y=\"44\" font-size=\"40\">{c}</text>", i * cell + 12)).collect();
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{cell}\">{text}</svg>", n * cell);
            let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &opt) else { continue };
            let Some(mut pm) = resvg::tiny_skia::Pixmap::new((n * cell) as u32, cell as u32) else { continue };
            resvg::render(&tree, Default::default(), &mut pm.as_mut());
            let ink = Ink { v: pm.pixels().iter().map(|p| p.alpha() as f32 / 255.0).collect(), w: n * cell, h: cell };
            let Some(one) = ink.trim((0, 0, cell, cell)) else { continue };
            let (h, base) = ((one.3 - one.1) as f32, one.3 as f32);
            glyphs.extend(CHARS.chars().enumerate().filter_map(|(i, c)| Some((key(c), Glyph::new(&ink, (i * cell, 0, (i + 1) * cell, cell), h, base)?))));
        }
        Shapes { glyphs }
    }
}

/// A run of marks with no space in it: part of a move, a move, or something else.
#[derive(Debug)]
struct Word { marks: Vec<Mark>, row: usize, dot: bool }

/// A round coloured mark beside a move ("!!", "?"), as chess.com puts them.
fn badge(ink: &Ink, img: &RgbImage, b: &Mark) -> bool {
    let (w, h) = (b.2 - b.0, b.3 - b.1);
    if h < 8 || w * 4 < h * 3 || h * 4 < w * 3 { return false; }
    let (mut on, mut ink_on, mut colours) = (0, 0, [0usize; 3]);
    for y in b.1..b.3 {
        // what lies between the two ends of a row belongs to the disc, the sign on it too
        let row = |x: &usize| ink.v[y * ink.w + x] > 0.35;
        let (Some(l), Some(r)) = ((b.0..b.2).find(row), (b.0..b.2).rev().find(row)) else { continue };
        on += r + 1 - l;
        for x in (l..=r).filter(row) { ink_on += 1; for (c, v) in colours.iter_mut().zip(img.get_pixel(x as u32, y as u32).0) { *c += v as usize; } }
    }
    // strongly coloured as a whole (smoothed letters have fringes too, that cancel out)
    on * 10 > w * h * 7 && ink_on * 10 > on * 8 && colours.iter().max().unwrap() - colours.iter().min().unwrap() > 45 * ink_on
}

/// The words of the picture in reading order, its rows (top, bottom, where the letters stand), and the height of its digits.
fn words_of(ink: &Ink, img: &RgbImage, part: usize) -> (Vec<Word>, Vec<(usize, usize, f32)>, f32) {
    let mut marks: Vec<_> = ink.marks().into_iter().filter(|b| b.3 - b.1 < 70 && b.2 - b.0 < 160 && (b.2 - b.0) * (b.3 - b.1) >= 3).collect();
    let mut hs: Vec<usize> = marks.iter().filter(|b| b.3 - b.1 >= 6 && b.2 - b.0 >= 2 && (b.2 - b.0) < 2 * (b.3 - b.1)).map(|b| b.3 - b.1).collect();
    if hs.len() < 4 { return (vec![], vec![], 0.0); }
    hs.sort();
    let h = hs[hs.len() * part / 4] as f32;
    marks.retain(|b| (b.3 - b.1) as f32 <= 1.1 * h || !badge(ink, img, b));
    // rows: from the letters, top to bottom; the small marks (dots, signs) go to the nearest one
    let mid = |b: &Mark| (b.1 + b.3) as f32 / 2.0;
    let mut big: Vec<_> = marks.iter().copied().filter(|b| (b.3 - b.1) as f32 >= 0.6 * h).collect();
    big.sort_by(|a, b| mid(a).total_cmp(&mid(b)));
    let mut rows: Vec<(f32, Vec<Mark>)> = vec![];
    for b in big {
        match rows.last_mut() {
            Some((y, v)) if mid(&b) - *y < 0.7 * h => { v.push(b); *y = v.iter().map(mid).sum::<f32>() / v.len() as f32; }
            _ => rows.push((mid(&b), vec![b])),
        }
    }
    for b in marks.iter().filter(|b| ((b.3 - b.1) as f32) < 0.6 * h) {
        if let Some(r) = rows.iter_mut().min_by(|x, y| (x.0 - mid(b)).abs().total_cmp(&(y.0 - mid(b)).abs())) { if (r.0 - mid(b)).abs() < h { r.1.push(*b); } }
    }
    let (mut out, mut lines): (Vec<Word>, Vec<(usize, usize, f32)>) = (vec![], vec![]);
    for (k, (_, mut v)) in rows.into_iter().enumerate() {
        v.sort();
        // what stands over something else is the same letter ("=", "!", the inside of a drawn piece)
        let mut m: Vec<Mark> = vec![];
        for b in v {
            match m.last_mut() {
                Some(l) if (l.2.min(b.2) as f32 - b.0 as f32) > 0.3 * (b.2 - b.0).min(l.2 - l.0) as f32 => *l = (l.0.min(b.0), l.1.min(b.1), l.2.max(b.2), l.3.max(b.3)),
                _ => m.push(b),
            }
        }
        let foot = { let mut f: Vec<usize> = m.iter().filter(|b| (b.3 - b.1) as f32 >= 0.6 * h).map(|b| b.3).collect(); f.sort(); f.get(f.len() / 2).copied().unwrap_or(0) as f32 };
        lines.push((m.iter().map(|b| b.1).min().unwrap(), m.iter().map(|b| b.3).max().unwrap(), foot));
        let mut open = false;
        for b in m {
            let dot = ((b.2 - b.0) as f32) < 0.36 * h && ((b.3 - b.1) as f32) < 0.36 * h && (foot - b.3 as f32).abs() < 0.3 * h;
            match out.last_mut() {
                Some(w) if open && (b.0 as f32 - w.marks.last().unwrap().2 as f32) < 0.3 * h => { w.marks.push(b); w.dot = dot; }
                _ => out.push(Word { marks: vec![b], row: k, dot }),
            }
            open = !dot; // a dot ends a move number: "1.e4"
        }
    }
    (out, lines, h)
}

const KEYS: &str = "12345678abcdefghxO0-+#=NBRQKCTDSLFA9αβγδε"; // CHARS and the five drawn pieces, knight to king
const NK: usize = 41;
fn key(c: char) -> usize { KEYS.chars().position(|k| k == c).unwrap() }

/// What each letter would cost between two columns of a row; kept, since the same marks are tried in many ways.
struct Page<'a> { ink: &'a Ink, shapes: &'a Shapes, tpl: &'a Templates, h: f32, rows: Vec<(usize, usize, f32)>, own: Vec<(usize, Glyph)>, seen: HashMap<(usize, usize, usize), Option<[f32; NK]>> }

impl Page<'_> {
    fn at(&mut self, row: usize, x0: usize, x1: usize) -> &Option<[f32; NK]> {
        let (ink, shapes, tpl, h, own, (y0, y1, base)) = (self.ink, self.shapes, self.tpl, self.h, &self.own, self.rows[row]);
        self.seen.entry((row, x0, x1)).or_insert_with(|| {
            let b = ink.trim((x0, y0, x1, y1))?; // None: nothing there
            let mut out = [1f32; NK];
            let w = (b.2 - b.0) as f32 / h;
            let g = Glyph::new(ink, b, h, base)?;
            // two marks are never one letter, nor one piece unless they all but touch (the balls of a queen's crown)
            let gap = |n: usize| (b.0..b.2 - n).any(|x| (b.1..b.3).all(|y| ink.v[y * ink.w + x..][..n].iter().all(|v| *v < 0.15)));
            if w < 1.3 && !gap(1) { for (c, t) in &shapes.glyphs { out[*c] = out[*c].min(g.cost(t)); } }
            if g.high > 0.85 && w > 0.5 && !gap(2) {
                if let Some(s) = figurine(ink, b) {
                    let sc = tpl.scores(&s);
                    // how much like a piece it is, and how much less like this one than like the likeliest
                    let top = sc[1..].iter().copied().fold(f32::MIN, f32::max);
                    let some = (FIG + 1.6 * (0.95 - top)).clamp(FIG, 0.5);
                    for k in 1..6 { out[NK - 6 + k] = (some + 1.6 * (top - sc[k]) + if own.iter().any(|o| o.0 == NK - 6 + k) { 0.3 } else { 0.0 }).min(1.0); } // its look in this picture is known
                }
            }
            for (c, t) in own { out[*c] = out[*c].min(g.cost(t)); }
            Some(out)
        })
    }

    /// Where a letter may begin or end in these marks.
    fn cuts(&self, row: usize, marks: &[Mark]) -> Vec<usize> {
        let (y0, y1, _) = self.rows[row];
        let mut cuts = vec![];
        for b in marks {
            cuts.push(b.0);
            if (b.2 - b.0) as f32 > 0.85 * self.h { // perhaps letters that touch: where there is least ink
                let col = |x: usize| (y0..y1).map(|y| self.ink.v[y * self.ink.w + x]).sum::<f32>();
                let mean = (b.0..b.2).map(col).sum::<f32>() / (b.2 - b.0) as f32;
                cuts.extend((b.0 + 2..b.2 - 1).filter(|&x| { let c = col(x); c < mean && c <= col(x - 1) && c <= col(x + 1) }).flat_map(|x| [x, x + 1]));
            }
            cuts.push(b.2);
        }
        cuts.sort();
        cuts.dedup();
        cuts
    }

    /// The least it costs to lay `word` between the first and the last cut, letter by letter; nothing may be left out.
    /// `path` gets the columns of each letter.
    fn lay(&mut self, row: usize, cuts: &[usize], word: &str, path: Option<&mut Vec<(usize, usize, usize)>>) -> f32 {
        let n = cuts.len();
        let mut from: Vec<Vec<(usize, usize)>> = vec![];
        let mut best = vec![f32::MAX; n];
        best[0] = 0.0;
        for c in word.chars().map(key) {
            let mut next = vec![f32::MAX; n];
            let mut came = vec![(0, 0); if path.is_some() { n } else { 0 }];
            for a in 0..n {
                if best[a] == f32::MAX { continue; }
                // the space between two marks belongs to nobody
                let s = if a > 0 && a + 1 < n && self.at(row, cuts[a], cuts[a + 1]).is_none() { a + 1 } else { a };
                for b in s + 1..n {
                    if (cuts[b] - cuts[s]) as f32 > 2.4 * self.h { break; }
                    let k = best[a] + self.at(row, cuts[s], cuts[b]).map_or(1.0, |k| k[c]) + ((cuts[b] - cuts[s]) as f32 / self.h - 1.3).max(0.0) * if c < NK - 5 { 1.0 } else { 0.0 };
                    if k < next[b] { next[b] = k; if let Some(f) = came.get_mut(b) { *f = (a, s); } }
                }
            }
            best = next;
            from.push(came);
        }
        if let Some(p) = path.filter(|_| best[n - 1] < f32::MAX) {
            let mut b = n - 1;
            for (c, f) in word.chars().rev().map(key).zip(from.iter().rev()) { p.push((c, cuts[f[b].1], cuts[b])); b = f[b].0; }
        }
        best[n - 1]
    }
}

/// The outline of a drawn piece, filled in (white ones are often just a line).
fn figurine(ink: &Ink, b: Mark) -> Option<crate::vision::Sil> {
    let (x0, y0, x1, y1) = ink.trim(b)?;
    let (w, h) = (x1 - x0 + 2, y1 - y0 + 2);
    let mask: Vec<bool> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); x > 0 && y > 0 && x < w - 1 && y < h - 1 && ink.v[(y0 + y - 1) * ink.w + x0 + x - 1] > 0.3 }).collect();
    silhouette(&fill(&mask, w, h), w, h)
}

/// The ways a move may be written, with the pieces written in one way.
fn spellings(san: &str, letters: &str) -> Vec<(String, f32)> {
    let mut out = vec![];
    let bare = san.trim_end_matches(['+', '#']);
    let swap = |s: &str, to: &str| -> String { s.chars().map(|c| "NBRQK".find(c).map_or(c, |i| to.chars().nth(i).unwrap())).collect() };
    for (s, k) in [(san, 0.0), (bare, 0.25)] {
        if k > 0.0 && s == san { continue; }
        if s.starts_with('O') { out.push((s.to_string(), k)); out.push((s.replace('O', "0"), k)); continue; }
        out.push((swap(s, letters), k));
        if san.contains('#') && k == 0.0 { out.push((swap(&s.replace('#', "+"), letters), 0.1)); }
    }
    out
}

#[derive(Clone)]
struct Line { cost: f32, pos: Chess, moves: Vec<(Move, usize, usize)>, paid: f32, left: bool } // moves: with the words each one took; left: the word before was passed over

#[cfg_attr(not(test), allow(dead_code))] // the costs are for tuning, in the tests
pub struct Moves { pub moves: Vec<Move>, pub cost: f32, pub skipped: f32 }

/// What a picture holds.
pub enum Picture {
    Game(Vec<Move>, usize), // a list of moves, and the move at which the board beside it stands (0 if there is none)
    Board(crate::vision::Scan),
    Nothing(String),
}

/// Reads any screenshot: a board, a list of moves, or a whole page with both.
pub fn read_picture(img: &RgbImage, tpl: &Templates) -> Picture {
    let scan = crate::vision::read_board(img, tpl);
    let Ok(s) = &scan else { return match read(img, tpl) { Some(m) => Picture::Game(m.moves, 0), None => Picture::Nothing(scan.err().unwrap()) } };
    // the list is on one side of the board: read each alone, without the pieces and coordinates, that look like moves
    let (x, y, side) = s.area;
    let (r, b) = ((x + side + 3).min(img.width()), (y + side + 3).min(img.height()));
    for (x0, y0, w, h) in [(r, 0, img.width() - r, img.height()), (0, b, img.width(), img.height() - b), (0, 0, x, img.height())] {
        if w < 60 || h < 20 { continue; }
        let Some(m) = read(&image::imageops::crop_imm(img, x0, y0, w, h).to_image(), tpl) else { continue };
        // they belong together if the board shows a position of the game (arrows drawn over it can spoil a few squares)
        let mut pos = Chess::default();
        let mut best = (usize::MAX, 0);
        for n in 0..=m.moves.len() {
            for top in [false, true] {
                let off = (0..64).filter(|i| { let (r, c) = crate::vision::grid_index(i % 8, i / 8, top); s.grid[r][c] != shakmaty::Position::board(&pos).piece_at(shakmaty::Square::new(*i as u32)).map(|p| (p.color, p.role)) }).count();
                if off < best.0 { best = (off, n); }
            }
            if let Some(v) = m.moves.get(n) { pos.play_unchecked(v.clone()); }
        }
        if best.0 <= 8 { return Picture::Game(m.moves, best.1); }
    }
    Picture::Board(scan.unwrap_or_else(|_| unreachable!()))
}

/// The moves written in the picture, from the start of the game; None if it isn't a list of moves.
pub fn read(img: &RgbImage, tpl: &Templates) -> Option<Moves> {
    // the size of the letters: the middle one, or a bigger one if there is much small text (clocks beside the moves)
    let ink = Ink::new(img);
    let (a, b) = (words_of(&ink, img, 2).2, words_of(&ink, img, 3).2);
    let sure = |m: &Moves| 0.47 * m.moves.len() as f32 - m.cost;
    let one = read_at(img, tpl, 2);
    if b < 1.2 * a { return one; }
    one.into_iter().chain(read_at(img, tpl, 3)).max_by(|a, b| sure(a).total_cmp(&sure(b)))
}

fn read_at(img: &RgbImage, tpl: &Templates, part: usize) -> Option<Moves> {
    let mut ink = Ink::new(img);
    let (mut words, mut rows, mut h) = words_of(&ink, img, part);
    if h > 16.0 { // a big screen: the sizes used here are those of a normal one
        let k = h / 11.0;
        let small = image::imageops::resize(img, (img.width() as f32 / k) as u32, (img.height() as f32 / k) as u32, image::imageops::FilterType::Triangle);
        ink = Ink::new(&small);
        (words, rows, h) = words_of(&ink, &small, part);
    }
    if words.len() < 2 || words.len() > 900 { return None; }
    let shapes = Shapes::new();
    let mut page = Page { ink: &ink, shapes: &shapes, tpl, h, rows, own: vec![], seen: HashMap::new() };
    let mut ways: Vec<(Line, &str)> = LETTERS.iter().filter_map(|l| Some((line(&mut page, &words, l)?, *l))).collect();
    let least = ways.iter().map(|w| 1.3 * w.0.cost - 0.3 * w.0.paid).fold(f32::MAX, f32::min);
    // two ways of writing can look as good at first: those go on to the next step
    ways.retain(|w| w.0.cost < least + 0.5 && w.0.cost - w.0.paid < 1.5 * w.0.moves.len() as f32);
    ways.sort_by(|a, b| a.0.cost.total_cmp(&b.0.cost));
    ways.truncate(2);
    // now that most of it is read, the letters of this very picture are the best shapes to read the rest with
    let best = ways.into_iter().filter_map(|(mut best, letters)| {
        page.own.clear();
        for _ in 0..3 {
            page.seen.clear();
            let own = learn(&mut page, &words, &best, letters);
            page.own = own;
            page.seen.clear();
            let again = line(&mut page, &words, letters)?;
            let same = again.moves.len() == best.moves.len() && again.moves.iter().zip(&best.moves).all(|(a, b)| a.0 == b.0);
            best = again;
            if same { break; }
        }
        Some(best)
    }).min_by(|a, b| a.cost.total_cmp(&b.cost))?;
    // what isn't a list of moves (or not from its start) can be read as one, but badly
    (best.moves.len() >= 2 && best.cost - best.paid < 0.47 * best.moves.len() as f32).then(|| Moves { moves: best.moves.into_iter().map(|m| m.0).collect(), cost: best.cost - best.paid, skipped: best.paid })
}

/// The mean shape of each letter where this line of moves says it is (drawn pieces: one for white, one for black).
fn learn(page: &mut Page, words: &[Word], l: &Line, letters: &str) -> Vec<(usize, Glyph)> {
    let mut sum: HashMap<(usize, usize), (Glyph, f32, bool)> = HashMap::new();
    let mut pos = Chess::default();
    for (n, (m, i, k)) in l.moves.iter().enumerate() {
        let san = SanPlus::from_move(pos.clone(), m.clone()).to_string();
        pos.play_unchecked(m.clone());
        let row = words[*i].row;
        let marks: Vec<Mark> = words[*i..i + k].iter().flat_map(|w| w.marks.iter().copied()).collect();
        let cuts = page.cuts(row, &marks);
        let Some((way, _)) = spellings(&san, letters).into_iter().map(|(s, k)| { let c = k + page.lay(row, &cuts, &s, None); (s, c) }).min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        let mut path = vec![];
        page.lay(row, &cuts, &way, Some(&mut path));
        for (c, x0, x1) in path {
            if page.at(row, x0, x1).is_none_or(|k| k[c] > if c < NK - 5 { 0.35 } else { 0.99 }) { continue; }
            let (y0, y1, base) = page.rows[row];
            let Some(g) = Glyph::new(page.ink, (x0, y0, x1, y1), page.h, base) else { continue };
            let sure = c < NK - 5 || page.at(row, x0, x1).is_some_and(|k| k[NK - 5..].iter().all(|v| k[c] <= *v));
            let e = sum.entry((c, if c >= NK - 5 { n % 2 } else { 0 })).or_insert_with(|| (Glyph { ink: [0.0; GW * GH], plain: g.plain, aspect: 0.0, high: 0.0, foot: 0.0 }, 0.0, false));
            for (a, b) in e.0.ink.iter_mut().zip(&g.ink) { *a += b; }
            e.0.aspect += g.aspect;
            e.0.high += g.high;
            e.0.foot += g.foot;
            e.1 += 1.0;
            e.2 |= sure;
        }
    }
    // a piece seen once, that looks more like another, proves nothing
    sum.into_iter().filter(|(_, g)| g.2 || g.1 > 1.0).map(|((c, _), (mut g, n, _))| {
        let len = g.ink.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
        for v in &mut g.ink { *v /= len; }
        (g.aspect, g.high, g.foot) = (g.aspect / n, g.high / n, g.foot / n);
        (c, g)
    }).collect()
}

fn line(page: &mut Page, words: &[Word], letters: &str) -> Option<Line> {
    let (n, h) = (words.len(), page.h);
    // the space between a word and the one before it, in heights of a digit
    let gap = |i: usize| if i == 0 || words[i].row != words[i - 1].row || words[i - 1].dot { f32::MAX } else { (words[i].marks[0].0 as f32 - words[i - 1].marks.last().unwrap().2 as f32) / h };
    // what it costs to pass over a word: little for a number, more for anything that could have been a move
    let skip: Vec<f32> = words.iter().map(|w| {
        if w.dot { return 0.1; }
        let number: f32 = w.marks.iter().map(|m| page.at(w.row, m.0, m.2).map_or(1.0, |k| DIGITS.chars().map(|c| k[key(c)]).fold(1.0, f32::min))).sum();
        let wide = (w.marks.last().unwrap().2 - w.marks[0].0) as f32 / h;
        (0.1 + number).min(0.45 * (wide / 0.65).max(1.0)).min(1.2) // long words are only text
    }).collect();
    let mut at: Vec<Vec<Line>> = vec![vec![]; n + 1];
    at[0].push(Line { cost: 0.0, pos: Chess::default(), moves: vec![], paid: 0.0, left: false });
    for i in 0..n {
        let mut now = std::mem::take(&mut at[i]);
        now.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        let mut kept: Vec<Line> = vec![];
        for l in now { if kept.len() < 24 && !kept.iter().any(|k| k.left == l.left && k.pos == l.pos) { kept.push(l); } }
        let number = words[i].dot || skip[i] < 0.5;
        for l in &kept {
            // the rest of a move can't be passed over for free ("O-O" out of "O-O-O")
            let c = skip[i] + if !number && !l.left && gap(i) < 0.6 { 0.7 } else { 0.0 };
            at[i + 1].push(Line { cost: l.cost + c, paid: l.paid + c, left: !number, ..l.clone() });
        }
        if words[i].dot { continue; }
        let legal: Vec<Vec<(Move, Vec<(String, f32)>)>> = kept.iter().map(|l| l.pos.legal_moves().into_iter().map(|m| { let s = SanPlus::from_move(l.pos.clone(), m.clone()).to_string(); (m, spellings(&s, letters)) }).collect()).collect();
        let mut marks: Vec<Mark> = vec![];
        for k in 0..5.min(n - i) {
            let w = &words[i + k];
            if w.dot || k > 0 && gap(i + k) > 1.1 { break; }
            marks.extend(w.marks.iter().copied());
            let wide = (marks.last().unwrap().2 - marks[0].0) as f32 / h;
            if wide > 9.0 { break; }
            let cuts = page.cuts(w.row, &marks);
            let mut known: HashMap<&str, f32> = HashMap::new();
            for (l, all) in kept.iter().zip(&legal) {
                // nor the beginning of one ("f6" out of "Nf6")
                let cut = if l.left && gap(i) < 1.1 { 0.7 } else { 0.0 };
                for (m, ways) in all {
                    let c = cut + ways.iter().map(|(s, k)| k + *known.entry(s).or_insert_with(|| page.lay(w.row, &cuts, s, None))).fold(f32::MAX, f32::min);
                    if c > (0.45 * (wide / 0.65).max(2.0)).min(0.5 * ways[0].0.chars().count() as f32) { continue; }
                    let mut moves = l.moves.clone();
                    moves.push((m.clone(), i, k + 1));
                    at[i + k + 1].push(Line { cost: l.cost + c, pos: l.pos.clone().play(m.clone()).unwrap(), moves, paid: l.paid, left: false });
                }
            }
        }
    }
    at[n].iter().min_by(|a, b| a.cost.total_cmp(&b.cost)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every picture in a folder: GAMBITO_MOVES=<folder> cargo test moves_folder -- --ignored --nocapture
    #[test]
    #[ignore]
    fn moves_folder() {
        let tpl = Templates::new(&crate::skin::known_shapes());
        for e in std::fs::read_dir(std::env::var("GAMBITO_MOVES").unwrap()).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "png") || !p.with_extension("txt").exists() { continue; }
            let t = std::time::Instant::now();
            let got = read(&image::open(&p).unwrap().to_rgb8(), &tpl);
            let want = std::fs::read_to_string(p.with_extension("txt")).unwrap();
            let (text, info) = got.map_or((String::new(), String::new()), |m| (sans(&m.moves), format!("cost {:.1} skipped {:.1}", m.cost, m.skipped)));
            let ok = text.split(' ').zip(want.split(' ')).take_while(|(a, b)| a == b).count();
            println!("{} {}: {ok}/{} {info} {:.2}s{}", if text == want.trim() { "OK " } else { "BAD" }, p.file_stem().unwrap().to_string_lossy(), want.split(' ').count(), t.elapsed().as_secs_f32(), if text == want.trim() { String::new() } else { format!("\n   {text}") });
        }
    }

    // What any picture is taken for: GAMBITO_PICTURES=<folder> cargo test pictures_folder -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pictures_folder() {
        let tpl = Templates::new(&crate::skin::known_shapes());
        for p in std::fs::read_dir(std::env::var("GAMBITO_PICTURES").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")) {
            let t = std::time::Instant::now();
            let what = match read_picture(&image::open(&p).unwrap().to_rgb8(), &tpl) {
                Picture::Game(m, at) => format!("game, at {at} of {}: {}", m.len(), sans(&m)),
                Picture::Board(s) => format!("board {}, {:?} to move", crate::vision::grid_to_fen(&s.grid, crate::vision::white_on_top(&s.grid), true), s.turn),
                Picture::Nothing(_) => "nothing".into(),
            };
            println!("PIC {} {:.1}s {what}", p.file_stem().unwrap().to_string_lossy(), t.elapsed().as_secs_f32());
        }
    }

    // A real chess.com move list: dark, with drawn pieces
    #[test]
    fn real_move_list() {
        let img = image::load_from_memory(include_bytes!("../tests_data/chesscom_moves.png")).unwrap().to_rgb8();
        let Picture::Game(m, 0) = read_picture(&img, &Templates::new(&crate::skin::known_shapes())) else { panic!("not read") };
        assert_eq!(sans(&m), "d4 d5 Bf4 Nc6 Nf3 Nf6 e3 Nb4 a3 e6 axb4 Bxb4+ c3 Bxc3+ bxc3 Qd6 Bxd6 cxd6 Qa4+ Bd7 Qb4 O-O-O Qxd6 Ne4 Qa3 Nxf2 Kxf2");
    }

    fn sans(moves: &[Move]) -> String {
        let mut pos = Chess::default();
        moves.iter().map(|m| { let s = SanPlus::from_move(pos.clone(), m.clone()).to_string(); pos.play_unchecked(m.clone()); s }).collect::<Vec<_>>().join(" ")
    }
}
