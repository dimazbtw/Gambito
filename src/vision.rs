//! Reads a chess position from a screenshot of a board.
//! Method: find the board by its lines (any colours), cut 64 cells, take each cell's piece
//! silhouette (pixels that differ from the cell's dominant background colour) and match it
//! against known piece shapes: the bundled ones plus shapes the app learned from screenshots the
//! user corrected. White/black comes from how bright the piece pixels are. Move dots and capture rings
//! (the square's colour, evenly darkened) are ignored, and a blob only counts as a piece if it stands
//! like one (centred, tall enough), which drops a mouse cursor on an empty square. Finally the rules of
//! chess fix obvious mistakes (one king per side, no pawns on the first/last rank) and, if the position
//! is still illegal, the cheapest corrections are tried until it is legal.
use crate::i18n::tl;
use image::RgbImage;
use shakmaty::{Color, Role};
use std::collections::HashMap;

pub type Grid = [[Option<(Color, Role)>; 8]; 8]; // [row from top][col from left], as seen in the image
pub type Sils = [[Option<Sil>; 8]; 8];
const N: usize = 24;
const ROLES: [Role; 6] = [Role::Pawn, Role::Knight, Role::Bishop, Role::Rook, Role::Queen, Role::King];

pub fn raster(svg: &[u8], size: u32) -> Vec<u8> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).expect("svg");
    let mut pm = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let s = size as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
    pm.take() // RGBA, premultiplied
}

#[derive(Clone)]
pub struct Sil {
    bits: [bool; N * N],
    aspect: f32,
    pub hf: f32, // bbox height / cell height
    pub wf: f32, // bbox width / cell width
}

fn role_char(r: Role) -> char {
    match r { Role::Pawn => 'P', Role::Knight => 'N', Role::Bishop => 'B', Role::Rook => 'R', Role::Queen => 'Q', Role::King => 'K' }
}

impl Sil {
    /// One text line: `<role> <576 bits> <hf> <wf> <aspect>`
    pub fn to_line(&self, r: Role) -> String {
        let bits: String = self.bits.iter().map(|b| if *b { '1' } else { '0' }).collect();
        format!("{} {} {:.3} {:.3} {:.3}", role_char(r), bits, self.hf, self.wf, self.aspect)
    }

    pub fn from_line(l: &str) -> Option<(Role, Sil)> {
        let mut it = l.split_whitespace();
        let tag = it.next()?.chars().next()?;
        let role = ROLES.into_iter().find(|r| role_char(*r) == tag)?;
        let bits_s = it.next()?;
        if bits_s.len() != N * N { return None; }
        let mut bits = [false; N * N];
        for (i, c) in bits_s.chars().enumerate() { bits[i] = c == '1'; }
        let mut f = || it.next().and_then(|s| s.parse::<f32>().ok());
        Some((role, Sil { bits, hf: f()?, wf: f()?, aspect: f()? }))
    }
}

pub(crate) fn silhouette(mask: &[bool], w: usize, h: usize) -> Option<Sil> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 {
        return None;
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut bits = [false; N * N];
    for ty in 0..N {
        for tx in 0..N {
            let (sx0, sx1) = (x0 + tx * bw / N, (x0 + (tx + 1) * bw / N).max(x0 + tx * bw / N + 1));
            let (sy0, sy1) = (y0 + ty * bh / N, (y0 + (ty + 1) * bh / N).max(y0 + ty * bh / N + 1));
            let (mut on, mut tot) = (0, 0);
            for y in sy0..sy1.min(y1 + 1) {
                for x in sx0..sx1.min(x1 + 1) {
                    tot += 1;
                    on += mask[y * w + x] as usize;
                }
            }
            bits[ty * N + tx] = tot > 0 && on * 2 >= tot;
        }
    }
    Some(Sil { bits, aspect: bw as f32 / bh as f32, hf: bh as f32 / h as f32, wf: bw as f32 / w as f32 })
}

fn score(a: &Sil, b: &Sil) -> f32 {
    let (mut i, mut u) = (0, 0);
    for k in 0..N * N {
        i += (a.bits[k] && b.bits[k]) as u32;
        u += (a.bits[k] || b.bits[k]) as u32;
    }
    i as f32 / u.max(1) as f32 - 0.6 * (a.aspect - b.aspect).abs()
}

#[derive(Clone)]
pub struct Templates {
    base: Vec<(Role, Sil)>,    // bundled: the SVG set + a few common chess.com shapes
    learned: Vec<(Role, Sil)>, // from screenshots the user corrected (kept in %APPDATA%)
}

fn learned_path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Gambito").join("learned.txt"))
}

impl Templates {
    pub fn new(svgs: &[(Color, Role, Vec<u8>)]) -> Self {
        let mut base = vec![];
        for (_, role, svg) in svgs {
            let px = raster(svg, 96);
            let mask = fill(&px.chunks(4).map(|p| p[3] > 100).collect::<Vec<_>>(), 96, 96);
            base.push((*role, silhouette(&mask, 96, 96).unwrap()));
        }
        base.extend(include_str!("../assets/neo_silhouettes.txt").lines().filter_map(Sil::from_line));
        let learned = learned_path().and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| t.lines().filter_map(Sil::from_line).collect()).unwrap_or_default();
        Templates { base, learned }
    }

    /// Best match score per role (max over every known shape of that role).
    pub(crate) fn scores(&self, s: &Sil) -> [f32; 6] {
        let mut out = [f32::MIN; 6];
        for (r, t) in self.base.iter().chain(self.learned.iter()) {
            let i = ROLES.iter().position(|x| x == r).unwrap();
            out[i] = out[i].max(score(s, t));
        }
        out
    }

    /// Remember these shapes (used after the user corrected a screenshot). Returns how many were stored.
    pub fn learn(&mut self, grid: &Grid, sils: &Sils) -> usize {
        let mut lines = String::new();
        let mut n = 0;
        for r in 0..8 {
            for c in 0..8 {
                if let (Some((_, role)), Some(s)) = (grid[r][c], &sils[r][c]) {
                    lines += &(s.to_line(role) + "\n");
                    self.learned.push((role, s.clone()));
                    n += 1;
                }
            }
        }
        if let Some(p) = learned_path() {
            if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) { let _ = f.write_all(lines.as_bytes()); }
        }
        n
    }
}

fn dist(a: [u8; 3], b: [u8; 3]) -> i32 { (0..3).map(|c| (a[c] as i32 - b[c] as i32).abs()).sum() }

/// Where the board is: (x, y, side of a square) as fractions of a pixel, and the squares whose colour is not that of
/// the others of their kind (the last move, as the sites mark it).
struct Board { x: f32, y: f32, s: f32, odd: Vec<(usize, usize)> }

impl Board {
    /// The pixels of a square: x, y, width, height.
    fn cell(&self, r: usize, c: usize, img: &RgbImage) -> (u32, u32, u32, u32) {
        let at = |o: f32, k: usize, max: u32| ((o + self.s * k as f32).round().max(0.0) as u32).min(max);
        let (x0, x1, y0, y1) = (at(self.x, c, img.width()), at(self.x, c + 1, img.width()), at(self.y, r, img.height()), at(self.y, r + 1, img.height()));
        (x0, y0, x1 - x0, y1 - y0)
    }

    /// Is there a board here? Its squares must have two colours, taking turns. Returns how many squares fit.
    fn check(img: &RgbImage, x: f32, y: f32, s: f32) -> Option<(usize, Board)> {
        let mut board = Board { x, y, s, odd: vec![] };
        let mut own = [[[0u8; 3]; 8]; 8];
        for r in 0..8 {
            for c in 0..8 {
                // near the corners no piece hides the square; a letter or number may be in one or two of them
                let (cx, cy, w, h) = board.cell(r, c, img);
                if w < 8 || h < 8 { return None; }
                let (a, b) = (w / 9, h / 9);
                let px: Vec<[u8; 3]> = [(a, b), (w - 1 - a, b), (a, h - 1 - b), (w - 1 - a, h - 1 - b), (a, h / 4), (w - 1 - a, h / 4)].iter().map(|p| img.get_pixel(cx + p.0, cy + p.1).0).collect();
                own[r][c] = std::array::from_fn(|k| { let mut v: Vec<u8> = px.iter().map(|p| p[k]).collect(); v.sort(); v[3] });
            }
        }
        let kind: [[u8; 3]; 2] = std::array::from_fn(|q| std::array::from_fn(|k| {
            let mut v: Vec<u8> = (0..64).filter(|i| (i / 8 + i % 8) % 2 == q).map(|i| own[i / 8][i % 8][k]).collect();
            v.sort();
            v[16]
        }));
        let apart = dist(kind[0], kind[1]);
        if apart < 30 { return None; }
        let mut fit = 0;
        for r in 0..8 {
            for c in 0..8 {
                let q = (r + c) % 2;
                let d = dist(own[r][c], kind[q]);
                if d * 2 < apart { fit += 1; }
                if d * 10 > apart * 4 || d > 70 { board.odd.push((r, c)); }
            }
        }
        Some((fit, board))
    }
}

/// Finds the board by its lines: on a board seven of them, evenly spaced, cross it from side to side both ways,
/// whatever its colours. The best places are then checked for squares that take turns.
fn find_board(img: &RgbImage) -> Result<Board, String> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let px = |x: usize, y: usize| img.get_pixel(x as u32, y as u32).0;
    // how many pixels change colour across each column and each row
    let (mut ex, mut ey) = (vec![0f32; w + 1], vec![0f32; h + 1]);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            if dist(px(x - 1, y), px(x + 1, y)) > 28 { ex[x] += 1.0; }
            if dist(px(x, y - 1), px(x, y + 1)) > 28 { ey[y] += 1.0; }
        }
    }
    // the best starts for each size of square, along one side
    let comb = |e: &[f32], s: f32| -> Vec<(f32, f32)> {
        let n = e.len() as f32 - 1.0;
        let at = |p: f32| { let i = p.round() as usize; e[i.saturating_sub(1)..(i + 2).min(e.len())].iter().copied().fold(0.0, f32::max) };
        let mut all: Vec<(f32, f32)> = (-1..(n - 8.0 * s + 2.0).max(0.0) as i32).map(|o| {
            let o = o as f32;
            // the weakest lines count most: a page has long lines too, but not seven in a row
            let lines: Vec<f32> = (1..8).map(|k| at(o + s * k as f32)).collect();
            let between = (0..8).map(|k| e[((o + s * (k as f32 + 0.5)).max(0.0) as usize).min(e.len() - 1)]).sum::<f32>() / 8.0;
            let low = lines.iter().copied().fold(f32::MAX, f32::min);
            ((lines.iter().sum::<f32>() / 7.0 + low - between) / (8.0 * s), o)
        }).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut best: Vec<(f32, f32)> = vec![];
        for a in all { if best.len() == 4 { break; } if best.iter().all(|b| (a.1 - b.1).abs() > 2.0) { best.push(a); } }
        best
    };
    let mut places: Vec<(f32, f32, f32, f32)> = vec![];
    let mut s = 18.0;
    while s <= (w.min(h) as f32 + 1.0) / 8.0 {
        let (bx, by) = (comb(&ex, s), comb(&ey, s));
        for a in &bx { for b in &by { places.push((a.0 + b.0, a.1, b.1, s)); } }
        s += 0.125;
    }
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = places.iter().take(1500).filter_map(|p| Some((Board::check(img, p.1, p.2, p.3)?, p.0))).max_by(|a, b| (a.0.0 as f32 + 4.0 * a.1).total_cmp(&(b.0.0 as f32 + 4.0 * b.1)));
    match best {
        Some(((fit, b), _)) if fit >= 52 => Ok(b),
        _ => Err(tl("Não encontrei um tabuleiro nem uma lista de jogadas neste print. A lista tem de começar no lance 1.").into()),
    }
}

struct Cell {
    mask: Vec<bool>,
    w: usize,
    h: usize,
    lum: f32, // how bright the piece is, 0 to 255
}

/// A pixel that is just the square's colour darkened evenly: chess.com's move dots, capture rings and
/// shadows, never a piece (pieces are grey/white/black, so their channels don't scale together).
fn is_shade(p: [u8; 3], bg: [i32; 3]) -> bool {
    if bg.iter().any(|&b| b < 40) { return false; }
    let r: Vec<f32> = (0..3).map(|c| p[c] as f32 / bg[c] as f32).collect();
    let (lo, hi) = (r.iter().cloned().fold(f32::MAX, f32::min), r.iter().cloned().fold(f32::MIN, f32::max));
    lo >= 0.55 && hi <= 0.98 && hi - lo <= 0.06
}

/// Fills what the mask encloses: a white piece on a light square is often just its outline.
pub(crate) fn fill(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut out = vec![false; w * h]; // reached from outside
    let mut stack: Vec<usize> = (0..w * h).filter(|i| (i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1) && !mask[*i]).collect();
    for &i in &stack { out[i] = true; }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h && !mask[ny * w + nx] && !out[ny * w + nx] { out[ny * w + nx] = true; stack.push(ny * w + nx); }
        }
    }
    out.into_iter().map(|o| !o).collect()
}

fn read_cell(img: &RgbImage, cx: u32, cy: u32, cw: u32, ch: u32) -> Option<Cell> {
    let (ix, iy) = (cw * 4 / 100, ch * 4 / 100);
    let (x0, y0, w, h) = (cx + ix, cy + iy, (cw - 2 * ix) as usize, (ch - 2 * iy) as usize);
    let px = |x: usize, y: usize| img.get_pixel(x0 + x as u32, y0 + y as u32).0;
    // background = most common colour in the cell that also shows along its edge (a big piece with a
    // capture ring around it can outnumber the square's own colour, but it doesn't touch the edge)
    let mut hist: HashMap<[u8; 3], (u32, u32)> = HashMap::new();
    let band = (w.min(h) / 40).max(2);
    for y in 0..h {
        for x in 0..w {
            let p = px(x, y);
            let e = hist.entry([p[0] >> 3, p[1] >> 3, p[2] >> 3]).or_default();
            e.0 += 1;
            e.1 += (x < band || y < band || x >= w - band || y >= h - band) as u32;
        }
    }
    let edge = (2 * band * (w + h)) as u32;
    let bq = hist.iter().filter(|(_, n)| n.1 * 20 >= edge).max_by_key(|(_, n)| n.0)
        .or_else(|| hist.iter().max_by_key(|(_, n)| n.0))?.0.to_owned();
    let bg = [(bq[0] as i32) * 8 + 4, (bq[1] as i32) * 8 + 4, (bq[2] as i32) * 8 + 4];
    // a textured square (wood, marble) strays from its own colour: see how far along its edge
    let off = |p: [u8; 3]| (0..3).map(|c| (p[c] as i32 - bg[c]).abs()).sum::<i32>();
    let mut rim: Vec<i32> = (0..w).flat_map(|x| [(x, 1), (x, h - 2)]).chain((0..h).flat_map(|y| [(1, y), (w - 2, y)])).map(|(x, y)| off(px(x, y))).collect();
    rim.sort();
    let least = (rim[rim.len() * 19 / 20] * 5 / 4).clamp(60, 170);
    let mut mask = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = px(x, y);
            mask[y * w + x] = off(p) > least && !is_shade(p, bg);
        }
    }
    // blobs (4-connected) with their bounding boxes
    let mut label = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    let mut boxes = vec![(0, 0, 0, 0)];
    for s in 0..w * h {
        if !mask[s] || label[s] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let (mut stack, mut cnt, mut bb) = (vec![s], 0, (w, h, 0, 0));
        label[s] = id;
        while let Some(i) = stack.pop() {
            cnt += 1;
            let (x, y) = (i % w, i / w);
            bb = (bb.0.min(x), bb.1.min(y), bb.2.max(x), bb.3.max(y));
            let mut nb = vec![];
            if x > 0 { nb.push(i - 1) }
            if x + 1 < w { nb.push(i + 1) }
            if y > 0 { nb.push(i - w) }
            if y + 1 < h { nb.push(i + w) }
            for j in nb {
                if mask[j] && label[j] == 0 {
                    label[j] = id;
                    stack.push(j);
                }
            }
        }
        // a thin frame along the edges (chess.com's hover border while dragging) is not a piece
        let edges = (bb.0 == 0) as u8 + (bb.1 == 0) as u8 + (bb.2 == w - 1) as u8 + (bb.3 == h - 1) as u8;
        let fill = cnt as f32 / ((bb.2 - bb.0 + 1) * (bb.3 - bb.1 + 1)) as f32;
        if edges >= 3 && fill < 0.3 { cnt = 0; }
        sizes.push(cnt);
        boxes.push(bb);
    }
    let biggest = *sizes.iter().max().unwrap();
    if (biggest as f32) < 0.05 * (w * h) as f32 {
        return None; // empty square
    }
    // keep the biggest blob (+ comparable ones): drops the coordinate letters in the corners
    let keep: Vec<bool> = fill(&label.iter().map(|&l| l != 0 && sizes[l as usize] > 0 && sizes[l as usize] * 100 >= biggest * 15).collect::<Vec<_>>(), w, h);
    // a piece stands in the middle of its square, from its upper half down to near the bottom;
    // a mouse cursor or a stray mark on an empty square doesn't
    let (mut bx0, mut by0, mut bx1, mut by1) = (w, h, 0, 0);
    for (l, b) in sizes.iter().zip(&boxes).skip(1) {
        if *l > 0 && l * 100 >= biggest * 15 { bx0 = bx0.min(b.0); by0 = by0.min(b.1); bx1 = bx1.max(b.2); by1 = by1.max(b.3); }
    }
    let (fw, fh) = (w as f32, h as f32);
    let centre = (bx0 + bx1) as f32 / 2.0 / fw;
    if (by1 - by0) as f32 / fh < 0.4 || by0 as f32 > 0.45 * fh || (by1 as f32) < 0.7 * fh || (centre - 0.5).abs() > 0.2 {
        return None;
    }
    let (mut bright, mut tot, mut colour) = (0, 0u32, 0);
    for i in 0..w * h {
        if keep[i] {
            let p = px(i % w, i / w);
            let lum = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
            tot += 1;
            bright += lum;
            colour += (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as u32;
        }
    }
    if colour > 90 * tot { return None; } // no set has pieces this bright: an arrow or another mark
    Some(Cell { mask: keep, w, h, lum: bright as f32 / tot.max(1) as f32 })
}

pub struct Scan {
    pub grid: Grid,
    pub sils: Sils,
    pub turn: Option<Color>, // whose move it is, if the last move is marked
    pub area: (u32, u32, u32), // where the board is in the picture: x, y, side
}

pub fn read_board(img: &RgbImage, tpl: &Templates) -> Result<Scan, String> {
    let board = find_board(img)?;
    let mut grid: Grid = Default::default();
    let mut sils: Sils = Default::default();
    let mut sc = [[[0f32; 6]; 8]; 8];
    let mut lum: Vec<(f32, usize, usize)> = vec![];
    for r in 0..8u32 {
        for c in 0..8u32 {
            let (x, y, w, h) = board.cell(r as usize, c as usize, img);
            if let Some(cell) = read_cell(img, x, y, w, h) {
                if let Some(s) = silhouette(&cell.mask, cell.w, cell.h) {
                    let (ru, cu) = (r as usize, c as usize);
                    lum.push((cell.lum, ru, cu));
                    sc[ru][cu] = tpl.scores(&s);
                    let best = (0..6).max_by(|a, b| sc[ru][cu][*a].total_cmp(&sc[ru][cu][*b])).unwrap();
                    grid[ru][cu] = Some((Color::Black, ROLES[best]));
                    sils[ru][cu] = Some(s);
                }
            }
        }
    }
    // the two sides: where the brightness of the pieces splits best in two (any set of pieces)
    lum.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mean = |v: &[(f32, usize, usize)]| v.iter().map(|l| l.0).sum::<f32>() / v.len() as f32;
    let cut = (1..lum.len()).max_by(|&a, &b| { let f = |k: usize| k as f32 * (lum.len() - k) as f32 * (mean(&lum[k..]) - mean(&lum[..k])).powi(2); f(a).total_cmp(&f(b)) })
        .filter(|&k| mean(&lum[k..]) - mean(&lum[..k]) > 40.0).unwrap_or_else(|| lum.iter().filter(|l| l.0 < 130.0).count());
    for l in &lum[cut..] { if let Some(p) = &mut grid[l.1][l.2] { p.0 = Color::White; } }
    enforce_rules(&mut grid, &sc);
    repair(&mut grid, &sc);
    // two marked squares, one of them empty: the piece on the other has just moved
    let turn = match board.odd[..] {
        [a, b] => match (grid[a.0][a.1], grid[b.0][b.1]) { (Some(p), None) | (None, Some(p)) => Some(!p.0), _ => None },
        _ => None,
    };
    Ok(Scan { grid, sils, turn, area: (board.x.max(0.0) as u32, board.y.max(0.0) as u32, (board.s * 8.0).ceil() as u32) })
}

/// Legal with either side to move (the caller picks the side later).
fn legal(g: &Grid, wt: bool) -> bool {
    use shakmaty::{fen::Fen, CastlingMode, Chess};
    [true, false].iter().any(|&w| grid_to_fen(g, wt, w).parse::<Fen>().ok().and_then(|f| f.into_position::<Chess>(CastlingMode::Standard).ok()).is_some())
}

/// Still illegal after the basic rules (an extra pawn, a 17th piece, an impossible check...)? Try the
/// cheapest corrections: a cell read as another role it also resembled (cost = how much worse that
/// match is), or a cell dropped (cost = how piece-like it looked). One correction, then two.
fn repair(grid: &mut Grid, sc: &[[[f32; 6]; 8]; 8]) {
    let wt = white_on_top(grid);
    if legal(grid, wt) { return; }
    let mut edits: Vec<(f32, usize, usize, Option<(Color, Role)>)> = vec![];
    for r in 0..8 {
        for c in 0..8 {
            let Some((col, role)) = grid[r][c] else { continue };
            if role == Role::King { continue; }
            let cur = sc[r][c][ROLES.iter().position(|x| *x == role).unwrap()];
            edits.push((cur.max(0.0) + 0.05, r, c, None));
            for (i, alt) in ROLES.iter().enumerate() {
                if *alt != role && *alt != Role::King { edits.push(((cur - sc[r][c][i]).max(0.0), r, c, Some((col, *alt)))); }
            }
        }
    }
    edits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let try_with = |es: &[&(f32, usize, usize, Option<(Color, Role)>)]| {
        let mut g = *grid;
        for e in es { g[e.1][e.2] = e.3; }
        legal(&g, wt).then_some(g)
    };
    if let Some(g) = edits.iter().find_map(|e| try_with(&[e])) { *grid = g; return; }
    let top = &edits[..edits.len().min(16)];
    let mut pairs: Vec<(f32, usize, usize)> = vec![];
    for i in 0..top.len() {
        for j in i + 1..top.len() {
            if (top[i].1, top[i].2) != (top[j].1, top[j].2) { pairs.push((top[i].0 + top[j].0, i, j)); }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(g) = pairs.iter().find_map(|&(_, i, j)| try_with(&[&top[i], &top[j]])) { *grid = g; }
}

/// Chess rules as a sanity net over the raw shape matches: exactly one king per side,
/// and no pawns on the first or last rank.
fn enforce_rules(grid: &mut Grid, sc: &[[[f32; 6]; 8]; 8]) {
    let king = 5;
    // pawns can't stand on the first/last rank: rows 0 and 7 in the image, whichever side is on top
    for r in [0usize, 7] {
        for c in 0..8 {
            if let Some((col, Role::Pawn)) = grid[r][c] {
                let best = (0..6).filter(|i| ROLES[*i] != Role::Pawn).max_by(|a, b| sc[r][c][*a].total_cmp(&sc[r][c][*b])).unwrap();
                grid[r][c] = Some((col, ROLES[best]));
            }
        }
    }
    for color in [Color::White, Color::Black] {
        let cells: Vec<(usize, usize)> = (0..64).map(|i| (i / 8, i % 8)).filter(|&(r, c)| grid[r][c].map_or(false, |p| p.0 == color)).collect();
        if cells.is_empty() { continue; }
        // the cell that looks more like a king than like anything else keeps (or gets) the king
        let like = |p: &(usize, usize)| sc[p.0][p.1][king] - sc[p.0][p.1][..king].iter().copied().fold(f32::MIN, f32::max);
        let top = *cells.iter().max_by(|a, b| like(a).total_cmp(&like(b))).unwrap();
        for &(r, c) in &cells {
            if (r, c) == top {
                grid[r][c] = Some((color, Role::King));
            } else if grid[r][c] == Some((color, Role::King)) {
                let best = (0..6).filter(|i| *i != king).max_by(|a, b| sc[r][c][*a].total_cmp(&sc[r][c][*b])).unwrap();
                grid[r][c] = Some((color, ROLES[best]));
            }
        }
    }
}

pub fn white_on_top(g: &Grid) -> bool {
    let (mut top, mut bot) = (0, 0);
    for r in 0..8 {
        for c in 0..8 {
            if let Some((Color::White, _)) = g[r][c] {
                if r < 4 { top += 1 } else { bot += 1 }
            }
        }
    }
    top > bot
}

pub fn grid_to_fen(g: &Grid, white_top: bool, white_to_move: bool) -> String {
    let at = |r: usize, c: usize| if white_top { g[7 - r][7 - c] } else { g[r][c] }; // r,c: rank 8 -> 1, file a -> h
    let mut fen = String::new();
    for r in 0..8 {
        let mut empty = 0;
        for c in 0..8 {
            match at(r, c) {
                None => empty += 1,
                Some((col, role)) => {
                    if empty > 0 {
                        fen += &empty.to_string();
                        empty = 0;
                    }
                    let ch = role_char(role).to_ascii_lowercase();
                    fen.push(if col == Color::White { ch.to_ascii_uppercase() } else { ch });
                }
            }
        }
        if empty > 0 {
            fen += &empty.to_string();
        }
        if r < 7 {
            fen.push('/');
        }
    }
    // castling rights guessed from king/rook on their home squares
    let is = |r, c, col, role| at(r, c) == Some((col, role));
    let mut cas = String::new();
    if is(7, 4, Color::White, Role::King) {
        if is(7, 7, Color::White, Role::Rook) { cas.push('K') }
        if is(7, 0, Color::White, Role::Rook) { cas.push('Q') }
    }
    if is(0, 4, Color::Black, Role::King) {
        if is(0, 7, Color::Black, Role::Rook) { cas.push('k') }
        if is(0, 0, Color::Black, Role::Rook) { cas.push('q') }
    }
    if cas.is_empty() {
        cas.push('-');
    }
    format!("{fen} {} {cas} - 0 1", if white_to_move { 'w' } else { 'b' })
}

/// Index into the image-oriented grid for a board square (file 0..8 = a..h, rank 0..8 = 1..8).
pub fn grid_index(file: usize, rank: usize, white_top: bool) -> (usize, usize) {
    let (r, c) = (7 - rank, file);
    if white_top { (7 - r, 7 - c) } else { (r, c) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::Role::*;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn bundled_templates() -> Templates { Templates::new(&crate::skin::known_shapes()) }

    // Writes assets/neo_silhouettes.txt from the real screenshot (labels typed by hand below). Run once:
    //   cargo test gen_neo -- --ignored
    #[test]
    #[ignore]
    fn gen_neo_silhouettes() {
        let img = image::open("tests_data/chesscom_neo_flipped.png").unwrap().to_rgb8();
        let board = find_board(&img).unwrap();
        let (bx, by, cw, ch) = board.cell(0, 0, &img);
        let truth: Vec<Vec<char>> = "4r1k1/1Q3p1p/4q3/p7/5b2/2N4P/PP3PP1/3R2K1".split("/").map(|r| r.chars().flat_map(|c| if c.is_ascii_digit() { vec!['.'; c.to_digit(10).unwrap() as usize] } else { vec![c] }).collect()).collect();
        let mut lines: Vec<String> = vec![];
        for r in 0..8u32 { for c in 0..8u32 {
            let Some(cell) = read_cell(&img, bx + c * cw, by + r * ch, cw, ch) else { continue };
            let s = silhouette(&cell.mask, cell.w, cell.h).unwrap();
            let t = truth[7 - r as usize][7 - c as usize].to_ascii_uppercase();
            let role = ROLES.into_iter().find(|x| role_char(*x) == t).unwrap();
            let l = s.to_line(role);
            if !lines.iter().any(|x| x.split(' ').nth(1) == l.split(' ').nth(1) && x.starts_with(t)) { lines.push(l); }
        } }
        std::fs::write("assets/neo_silhouettes.txt", lines.join("
") + "
").unwrap();
        println!("wrote {} shapes", lines.len());
    }

    // Real chess.com screenshot (Neo pieces, board flipped, white pieces at the top).
    #[test]
    fn real_chesscom_screenshot() {
        let img = image::open("tests_data/chesscom_neo_flipped.png").unwrap().to_rgb8();
        let g = read_board(&img, &bundled_templates()).unwrap().grid;
        let wt = white_on_top(&g);
        for row in g.iter() {
            println!("{}", row.iter().map(|c| match c { None => ".".to_string(), Some((col, r)) => { let ch = format!("{:?}", r).chars().next().unwrap(); let ch = if *r == Knight { "n".chars().next().unwrap() } else { ch }; if *col == Color::White { ch.to_ascii_uppercase().to_string() } else { ch.to_ascii_lowercase().to_string() } } }).collect::<Vec<_>>().join(" "));
        }
        let fen = grid_to_fen(&g, wt, false);
        println!("white_on_top={wt}
fen={fen}");
        assert!(wt);
        assert!(fen.starts_with("4r1k1/1Q3p1p/4q3/p7/5b2/2N4P/PP3PP1/3R2K1 "), "{fen}");
    }

    // Every board in a folder, next to a .txt with its position: GAMBITO_BOARDS=<folder> cargo test boards_folder -- --ignored --nocapture
    #[test]
    #[ignore]
    fn boards_folder() {
        let tpl = bundled_templates();
        for e in std::fs::read_dir(std::env::var("GAMBITO_BOARDS").unwrap()).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "png") || !p.with_extension("txt").exists() { continue; }
            let (t, want) = (std::time::Instant::now(), std::fs::read_to_string(p.with_extension("txt")).unwrap());
            let got = read_board(&image::open(&p).unwrap().to_rgb8(), &tpl).map_or_else(|e| e, |s| grid_to_fen(&s.grid, white_on_top(&s.grid), true));
            let ok = got.split(' ').next() == want.split(' ').next();
            if let Ok(s) = read_board(&image::open(&p).unwrap().to_rgb8(), &tpl) { if want.ends_with("hl") { println!("turn {:?}, really {}", s.turn, want.split(' ').nth(1).unwrap()); } }
            println!("{} {} {:.2}s{}", if ok { "OK " } else { "BAD" }, p.file_stem().unwrap().to_string_lossy(), t.elapsed().as_secs_f32(), if ok { String::new() } else { format!("  {got}\n      {want}") });
        }
    }

    // Draws a synthetic chess.com-style board from the bundled SVGs and reads it back.
    #[test]
    fn roundtrip() {
        let shapes = crate::skin::known_shapes();
        let tpl = Templates::new(&shapes);
        // Lichess's pieces on chess.com's green, and Gambito's own on its own green
        for (data, light_c, dark_c) in [(&shapes[..12], [238, 238, 210], [118, 150, 86]), (&shapes[12..], [235, 236, 208], [115, 149, 82])] {
        for flip in [false, true] {
            let mut img = RgbImage::new(880, 880);
            for p in img.pixels_mut() { *p = image::Rgb([48, 46, 43]); }
            let fen: shakmaty::fen::Fen = START.parse().unwrap();
            let setup = fen.as_setup().clone();
            for r in 0..8u32 {
                for c in 0..8u32 {
                    let light = (r + c) % 2 == 0;
                    let col = if light { light_c } else { dark_c };
                    for y in 0..100 { for x in 0..100 { img.put_pixel(40 + c * 100 + x, 40 + r * 100 + y, image::Rgb(col)); } }
                    let (fr, ff) = if flip { (r, 7 - c) } else { (7 - r, c) };
                    let sq = shakmaty::Square::from_coords(shakmaty::File::new(ff), shakmaty::Rank::new(fr));
                    if let Some(pc) = setup.board.piece_at(sq) {
                        let d = &data.iter().find(|(cc, rr, _)| *cc == pc.color && *rr == pc.role).unwrap().2;
                        let px = raster(d, 92);
                        for y in 0..92u32 { for x in 0..92u32 {
                            let i = ((y * 92 + x) * 4) as usize;
                            let a = px[i + 3] as f32 / 255.0;
                            let (ox, oy) = (40 + c * 100 + 4 + x, 40 + r * 100 + 4 + y);
                            let bg = img.get_pixel(ox, oy).0;
                            let mix = |k: usize| (px[i + k] as f32 + bg[k] as f32 * (1.0 - a)) as u8;
                            img.put_pixel(ox, oy, image::Rgb([mix(0), mix(1), mix(2)]));
                        } }
                    }
                }
            }
            let g = read_board(&img, &tpl).unwrap().grid;
            let wt = white_on_top(&g);
            assert_eq!(wt, flip);
            assert_eq!(grid_to_fen(&g, wt, true), START, "flip={flip}");
        }
        }
    }

    /// Windows cursors as text: B = black outline, W = white fill.
    const ARROW: &str = "B...........|BB..........|BWB.........|BWWB........|BWWWB.......|BWWWWB......|BWWWWWB.....|BWWWWWWB....|BWWWWWWWB...|BWWWWWWWWB..|BWWWWWWWWWB.|BWWWWWWBBBBB|BWWWBWWB....|BWWBBWWB....|BWB..BWWB...|BB...BWWB...|B.....BWWB..|......BWWB..|.......BB...";
    const HAND: &str = ".....BB.........|....BWWB........|....BWWB........|....BWWB........|....BWWB........|....BWWBBB......|....BWWBWWBBB...|....BWWBWWBWWBB.|BBB.BWWBWWBWWBWB|BWWBBWWWWWWWWBWB|BWWWBWWWWWWWWWWB|.BWWBWWWWWWWWWWB|..BWWWWWWWWWWWWB|..BWWWWWWWWWWWB.|...BWWWWWWWWWWB.|...BWWWWWWWWWB..|....BWWWWWWWWB..|....BWWWWWWWWB..|....BBBBBBBBBB..";

    fn stamp(img: &mut RgbImage, shape: &str, x0: u32, y0: u32, s: u32) {
        for (y, row) in shape.split('|').enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let col = match ch { 'B' => [0, 0, 0], 'W' => [255, 255, 255], _ => continue };
                for dy in 0..s { for dx in 0..s { img.put_pixel(x0 + x as u32 * s + dx, y0 + y as u32 * s + dy, image::Rgb(col)); } }
            }
        }
    }

    /// Darkens (or tints) pixels by `a` towards `col`, like a translucent overlay.
    fn blend(img: &mut RgbImage, x: u32, y: u32, col: [f32; 3], a: f32) {
        let p = img.get_pixel_mut(x, y);
        for c in 0..3 { p.0[c] = (p.0[c] as f32 * (1.0 - a) + col[c] * a).round() as u8; }
    }

    // The real screenshot again, with what chess.com and Windows put on top of a board: move dots on the
    // empty squares, capture rings, last-move highlights, the hand cursor over a piece and the arrow on
    // an empty square (both at 1x and 2x size). It must still read the same position.
    #[test]
    fn screenshot_with_cursor_and_hints() {
        let base = image::open("tests_data/chesscom_neo_flipped.png").unwrap().to_rgb8();
        let board = find_board(&base).unwrap();
        let (bx, by, cw, ch) = board.cell(0, 0, &base);
        let truth: Vec<Vec<char>> = "4r1k1/1Q3p1p/4q3/p7/5b2/2N4P/PP3PP1/3R2K1".split('/').map(|r| r.chars().flat_map(|c| if c.is_ascii_digit() { vec!['.'; c.to_digit(10).unwrap() as usize] } else { vec![c] }).collect()).collect();
        let empty = |r: u32, c: u32| truth[7 - r as usize][7 - c as usize] == '.'; // white is on top in this picture
        let tpl = bundled_templates();
        for s in [1u32, 2] {
            let mut img = base.clone();
            for r in 0..8u32 {
                for c in 0..8u32 {
                    let (ox, oy) = (bx + c * cw, by + r * ch);
                    let (mx, my) = (ox as f32 + cw as f32 / 2.0, oy as f32 + ch as f32 / 2.0);
                    let sq = base.get_pixel(ox + cw / 2, oy + 3).0; // the square's own colour
                    for y in oy..oy + ch {
                        for x in ox..ox + cw {
                            // hints and highlights sit under the pieces: only the square's background changes
                            if (0..3).map(|k| (base.get_pixel(x, y).0[k] as i32 - sq[k] as i32).abs()).sum::<i32>() > 24 { continue; }
                            let d = ((x as f32 - mx).powi(2) + (y as f32 - my).powi(2)).sqrt() / cw as f32;
                            if empty(r, c) && (2..6).contains(&r) && d < 0.16 { blend(&mut img, x, y, [0.0; 3], 0.14); } // move dot
                            if !empty(r, c) && r == 6 && (0.41..0.5).contains(&d) { blend(&mut img, x, y, [0.0; 3], 0.14); } // capture ring
                            if (r, c) == (3, 3) || (r, c) == (0, 4) { blend(&mut img, x, y, [255.0, 255.0, 51.0], 0.5); } // last move
                        }
                    }
                }
            }
            stamp(&mut img, HAND, bx + cw + cw / 2 - 8 * s, by + ch / 2 - 4 * s, s); // over the white king (g1)
            stamp(&mut img, ARROW, bx + 3 * cw + cw / 3, by + 3 * ch + ch / 3, s); // empty e4
            stamp(&mut img, HAND, bx + 3 * cw + cw * 3 / 4, by + 5 * ch + ch / 3, s); // half over the black queen (e6), half outside
            let g = read_board(&img, &tpl).unwrap().grid;
            let fen = grid_to_fen(&g, white_on_top(&g), false);
            assert!(fen.starts_with("4r1k1/1Q3p1p/4q3/p7/5b2/2N4P/PP3PP1/3R2K1 "), "scale {s}: {fen}");
        }
    }

    // A cursor that turns one empty square into a "pawn" (a 9th pawn) must not make the position illegal.
    #[test]
    fn repair_drops_the_extra_piece() {
        let fen: shakmaty::fen::Fen = START.parse().unwrap();
        let setup = fen.as_setup().clone();
        let mut g: Grid = Default::default();
        let mut sc = [[[0f32; 6]; 8]; 8];
        for r in 0..8 { for c in 0..8 {
            let sq = shakmaty::Square::from_coords(shakmaty::File::new(c as u32), shakmaty::Rank::new(7 - r as u32));
            if let Some(p) = setup.board.piece_at(sq) {
                g[r][c] = Some((p.color, p.role));
                sc[r][c][ROLES.iter().position(|x| *x == p.role).unwrap()] = 0.9;
            }
        } }
        g[4][4] = Some((Color::White, Pawn)); // the cursor, read as a weak pawn
        sc[4][4] = [0.35, 0.3, 0.3, 0.2, 0.2, 0.1];
        repair(&mut g, &sc);
        assert_eq!(grid_to_fen(&g, false, true), START);
    }
}
