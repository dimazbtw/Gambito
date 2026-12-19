//! How the board looks: boards (flat colours or a texture), piece sets and the themes that bundle them with a sound
//! pack. The Gambito pieces are one drawing (assets/pieces/gambito) in several materials: the files have {tokens}
//! where the colours go. Everything that draws a board goes through `draw_board`, the mini-games included.
use crate::{App, GOLD, GOLD_BG, LINE, UV};
use eframe::egui::{self, Color32, CornerRadius, Mesh, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use shakmaty::{Color, Piece, Role};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub(crate) struct Board { pub name: &'static str, pub light: Color32, pub dark: Color32, tex: Option<(&'static str, &'static [u8])> }

const fn flat(name: &'static str, l: [u8; 3], d: [u8; 3]) -> Board {
    Board { name, light: Color32::from_rgb(l[0], l[1], l[2]), dark: Color32::from_rgb(d[0], d[1], d[2]), tex: None }
}
const fn textured(name: &'static str, l: [u8; 3], d: [u8; 3], key: &'static str, webp: &'static [u8]) -> Board {
    Board { name, light: Color32::from_rgb(l[0], l[1], l[2]), dark: Color32::from_rgb(d[0], d[1], d[2]), tex: Some((key, webp)) }
}
/// The order is what settings.json keeps ("theme"): add new ones at the end.
pub(crate) static BOARDS: [Board; 12] = [
    flat("Verde", [235, 236, 208], [115, 149, 82]),
    flat("Castanho", [240, 217, 181], [181, 136, 99]),
    flat("Azul", [222, 227, 230], [140, 162, 173]),
    flat("Dourado", [236, 222, 186], [176, 136, 68]),
    flat("Cinzento", [224, 224, 224], [140, 140, 146]),
    textured("Nogueira", [240, 216, 173], [138, 91, 56], "walnut", include_bytes!("../assets/boards/walnut.webp")),
    textured("Mármore", [241, 239, 234], [100, 121, 115], "marble", include_bytes!("../assets/boards/marble.webp")),
    textured("Ónix", [233, 215, 171], [95, 87, 79], "onyx", include_bytes!("../assets/boards/onyx.webp")),
    textured("Gelo", [233, 244, 250], [127, 167, 198], "ice", include_bytes!("../assets/boards/ice.webp")),
    textured("Lava", [214, 197, 175], [110, 74, 59], "lava", include_bytes!("../assets/boards/lava.webp")),
    textured("Oceano", [239, 224, 189], [58, 137, 150], "ocean", include_bytes!("../assets/boards/ocean.webp")),
    textured("Galáxia", [221, 217, 243], [91, 99, 173], "galaxy", include_bytes!("../assets/boards/galaxy.webp")),
];

/// The colours of one side of a set: outline, shaded side, body (top, bottom), lit edge, inner lines, their width, eyes.
struct Mat { o: &'static str, s: &'static str, a: &'static str, b: &'static str, h: &'static str, d: &'static str, w: &'static str, e: &'static str }
const fn mat(c: [&'static str; 6], w: &'static str, e: &'static str) -> Mat { Mat { o: c[0], s: c[1], a: c[2], b: c[3], h: c[4], d: c[5], w, e } }
/// "pieces" in settings.json. None = the cburnett drawings.
static SETS: [(&str, Option<[Mat; 2]>); 4] = [
    ("Gambito", Some([
        mat(["#4d4a46", "#cfcac2", "#ffffff", "#f3f0ea", "#ffffff", "#8f8981"], "2.4", "#4d4a46"),
        mat(["#262422", "#3f3c3a", "#6b6764", "#514e4b", "#8b8682", "#2b2927"], "2.4", "#262422")])),
    ("Madeira", Some([
        mat(["#5a3816", "#d8ae74", "#fff0d0", "#f3d7a6", "#fffaea", "#a87a40"], "2.4", "#5a3816"),
        mat(["#1c0c07", "#2b130b", "#5f3020", "#431f13", "#8f5238", "#190a05"], "2.4", "#1c0c07")])),
    ("Ouro", Some([
        mat(["#4a3208", "#d9c8a0", "#fffaf0", "#f2e6c9", "#ffffff", "#c9921e"], "3", "#c9921e"),
        mat(["#0a0908", "#17151a", "#37343a", "#232127", "#6a6570", "#f0bb45"], "3", "#f0bb45")])),
    ("Tradicionais", None),
];
pub(crate) const SET_COUNT: usize = SETS.len();
pub(crate) fn set_name(k: usize) -> &'static str { SETS[k].0 }

/// A look chosen with one click: name, board, pieces, sound pack.
pub(crate) const THEMES: [(&str, usize, usize, usize); 7] = [("Clássico", 0, 0, 0), ("Nogueira", 5, 1, 1), ("Ónix e ouro", 7, 2, 0),
    ("Gelo", 8, 0, 2), ("Lava", 9, 2, 1), ("Oceano", 10, 1, 2), ("Galáxia", 11, 0, 0)];

static BOARD: AtomicUsize = AtomicUsize::new(0);
static SET: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn board() -> usize { BOARD.load(Relaxed).min(BOARDS.len() - 1) }
pub(crate) fn set() -> usize { SET.load(Relaxed).min(SETS.len() - 1) }
pub(crate) fn set_board(k: usize) { BOARD.store(k, Relaxed); }
pub(crate) fn set_set(k: usize) { SET.store(k, Relaxed); }
pub(crate) fn light() -> Color32 { BOARDS[board()].light }
pub(crate) fn dark() -> Color32 { BOARDS[board()].dark }

/// The last move and the selected square: a clear yellow on flat colours, a warmer one that lets the grain through.
pub(crate) fn highlight() -> Color32 {
    if BOARDS[board()].tex.is_some() { Color32::from_rgba_unmultiplied(245, 197, 51, 125) } else { Color32::from_rgba_unmultiplied(255, 255, 51, 128) }
}

macro_rules! cburnett {
    ($c:ident, $r:ident, $($pc:ident $pr:ident $f:literal),*) => { match ($c, $r) { $((Color::$pc, Role::$pr) => &include_bytes!(concat!("../assets/pieces/cburnett/", $f, ".svg"))[..]),* } };
}
fn piece_svg(set: usize, c: Color, r: Role) -> Vec<u8> {
    let Some(mats) = &SETS[set].1 else {
        return cburnett!(c, r, White Pawn "wP", White Knight "wN", White Bishop "wB", White Rook "wR", White Queen "wQ", White King "wK",
            Black Pawn "bP", Black Knight "bN", Black Bishop "bB", Black Rook "bR", Black Queen "bQ", Black King "bK").to_vec();
    };
    let t = match r {
        Role::Pawn => include_str!("../assets/pieces/gambito/P.svg"), Role::Knight => include_str!("../assets/pieces/gambito/N.svg"),
        Role::Bishop => include_str!("../assets/pieces/gambito/B.svg"), Role::Rook => include_str!("../assets/pieces/gambito/R.svg"),
        Role::Queen => include_str!("../assets/pieces/gambito/Q.svg"), Role::King => include_str!("../assets/pieces/gambito/K.svg"),
    };
    let m = &mats[c.is_black() as usize];
    [("{O}", m.o), ("{S}", m.s), ("{A}", m.a), ("{B}", m.b), ("{H}", m.h), ("{D}", m.d), ("{W}", m.w), ("{E}", m.e)]
        .iter().fold(t.to_string(), |s, (k, v)| s.replace(k, v)).into_bytes()
}

/// The shapes the screenshot reader knows: the cburnett set (Lichess's default) and Gambito's own.
pub(crate) fn known_shapes() -> Vec<(Color, Role, Vec<u8>)> {
    [3, 0].into_iter().flat_map(|s| Color::ALL.into_iter().flat_map(move |c| Role::ALL.into_iter().map(move |r| (c, r, piece_svg(s, c, r))))).collect()
}

/// Sharp at their own size and smooth when drawn smaller (avatars, small boards).
pub(crate) const SMOOTH: egui::TextureOptions = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };

fn piece_tex(ctx: &egui::Context, set: usize, c: Color, r: Role, px: u32) -> TextureHandle {
    let img = egui::ColorImage::from_rgba_premultiplied([px as usize; 2], &crate::vision::raster(&piece_svg(set, c, r), px));
    ctx.load_texture(format!("piece{set}{c:?}{r:?}"), img, SMOOTH)
}
fn webp(bytes: &[u8]) -> image::RgbImage { image::load_from_memory(bytes).expect("board texture").to_rgb8() }
fn upload(ctx: &egui::Context, name: &str, im: &image::RgbImage) -> TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgb([im.width() as usize, im.height() as usize], im), SMOOTH)
}

/// The textures of the chosen look. They are made again when the look changes or the board is drawn at another size.
pub(crate) struct Looks {
    made: (usize, u32),          // the piece set and the size in pixels of App::tex
    want: (u32, f64),            // the size asked for by the board on screen, and since when
    board: Option<(usize, TextureHandle)>,
    swatch: [Option<TextureHandle>; BOARDS.len()], // a 2 x 2 corner of each textured board, for Settings
    sample: std::collections::HashMap<(usize, Color, Role), TextureHandle>, // pieces of the other sets, for Settings
}
impl Looks {
    pub fn new() -> Self { Looks { made: (usize::MAX, 0), want: (96, 0.0), board: None, swatch: Default::default(), sample: Default::default() } }
}

impl App {
    /// Makes the piece textures at the size they are drawn, so every edge falls on real pixels. While the window is
    /// being resized the old ones are stretched; the new ones are made when the size has settled.
    pub(crate) fn fit_pieces(&mut self, px: u32) {
        let px = px.clamp(48, 320);
        if self.looks.want.0 != px { self.looks.want = (px, self.time); }
        let first = self.looks.made.1 == 0;
        if self.looks.made == (set(), px) { return; }
        if !first && self.looks.made.0 == set() && self.time - self.looks.want.1 < 0.15 {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(160));
            return;
        }
        for c in Color::ALL { for r in Role::ALL { self.tex.insert((c, r), piece_tex(&self.ctx, set(), c, r, px)); } }
        self.looks.made = (set(), px);
    }

    /// The look changed: the pieces are made again, at the size they had.
    pub(crate) fn refit_pieces(&mut self) { self.fit_pieces(self.looks.want.0) }

    /// The board texture of the chosen look (None for flat colours), decoded once.
    fn board_tex(&mut self) -> Option<egui::TextureId> {
        let (k, (key, bytes)) = (board(), BOARDS[board()].tex?);
        if self.looks.board.as_ref().is_none_or(|b| b.0 != k) { self.looks.board = Some((k, upload(&self.ctx, key, &webp(bytes)))); }
        self.looks.board.as_ref().map(|b| b.1.id())
    }

    /// The 64 squares, with softened outer corners.
    pub(crate) fn draw_board(&mut self, p: &egui::Painter, rect: Rect) {
        let (r, cell) = (corner(rect), rect.width() / 8.0);
        if let Some(id) = self.board_tex() {
            p.add(egui::epaint::RectShape::filled(rect, r, Color32::WHITE).with_texture(id, UV));
            return;
        }
        let b = &BOARDS[board()];
        p.rect_filled(rect, r, b.light);
        for i in 0..64 {
            let (c, k) = (i % 8, i / 8);
            if (c + k) % 2 == 1 { p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(c as f32, k as f32) * cell, Vec2::splat(cell)), square_corner(rect, c, k), b.dark); }
        }
    }

    /// A 2 x 2 sample of a board, for the pickers.
    pub(crate) fn draw_swatch(&mut self, p: &egui::Painter, rect: Rect, k: usize, radius: u8) {
        let b = &BOARDS[k];
        match b.tex {
            Some((key, bytes)) => {
                let t = self.looks.swatch[k].get_or_insert_with(|| {
                    let im = webp(bytes);
                    let s = im.width() / 4;
                    upload(&self.ctx, &format!("{key}_swatch"), &image::imageops::resize(&image::imageops::crop_imm(&im, 0, 0, s, s).to_image(), 160, 160, image::imageops::FilterType::Triangle))
                });
                p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), UV));
            }
            None => {
                p.rect_filled(rect, radius, b.light);
                let h = rect.width() / 2.0;
                p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(h, 0.0), Vec2::splat(h)), CornerRadius { ne: radius, ..CornerRadius::ZERO }, b.dark);
                p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, h), Vec2::splat(h)), CornerRadius { sw: radius, ..CornerRadius::ZERO }, b.dark);
            }
        }
    }

    /// A piece of any set, for the pickers.
    pub(crate) fn draw_sample(&mut self, p: &egui::Painter, rect: Rect, set: usize, pc: Piece) {
        let t = self.looks.sample.entry((set, pc.color, pc.role)).or_insert_with(|| piece_tex(&self.ctx, set, pc.color, pc.role, 96));
        p.image(t.id(), rect, UV, Color32::WHITE);
    }

    /// A piece on a small square of the board's own colours, the one it stands out on: for names, lists and buttons.
    pub(crate) fn piece_tile(&self, p: &egui::Painter, r: Rect, pc: Piece) {
        p.rect_filled(r, (r.width() * 0.2) as u8, if pc.color.is_white() { dark() } else { light() });
        p.image(self.piece(pc), r.shrink(r.width() * 0.04), UV, Color32::WHITE);
    }

    pub(crate) fn piece(&self, pc: Piece) -> egui::TextureId { self.tex[&(pc.color, pc.role)].id() }
}

/// The frame of a picker's option: gold when chosen.
pub(crate) fn option_frame(p: &egui::Painter, r: Rect, on: bool, hovered: bool) {
    p.rect_filled(r, 5.0, if on { GOLD_BG } else if hovered { crate::CARD } else { crate::PANEL });
    p.rect_stroke(r, 5.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { GOLD } else { LINE }), egui::StrokeKind::Inside);
}

pub(crate) fn corner(board: Rect) -> u8 { (board.width() / 110.0).clamp(1.0, 8.0) as u8 }
/// The rounding of a square (column and row on screen, from the top left): only the board's corners have it.
pub(crate) fn square_corner(board: Rect, c: u32, k: u32) -> CornerRadius {
    let r = corner(board);
    let at = |cc, kk| if (c, k) == (cc, kk) { r } else { 0 };
    CornerRadius { nw: at(0, 0), ne: at(7, 0), sw: at(0, 7), se: at(7, 7) }
}

/// A piece, snapped to whole pixels when it is at rest (a fractional position blurs it).
pub(crate) fn draw_piece(p: &egui::Painter, tex: egui::TextureId, r: Rect, tint: Color32) {
    let s = p.ctx().pixels_per_point();
    let min = Pos2::new((r.min.x * s).round() / s, (r.min.y * s).round() / s);
    p.image(tex, Rect::from_min_size(min, r.size()), UV, tint);
}

/// A piece in the hand: bigger, above its own soft shadow (`k` 0..1, how far it has been lifted).
pub(crate) fn draw_lifted(p: &egui::Painter, tex: egui::TextureId, r: Rect, k: f32) {
    if k > 0.0 {
        let c = r.width();
        for (dx, dy) in [(0.0, 0.045), (-0.018, 0.065), (0.018, 0.065), (0.0, 0.085)] {
            p.image(tex, r.translate(Vec2::new(dx, dy) * c * k), UV, Color32::from_black_alpha((30.0 * k) as u8));
        }
    }
    p.image(tex, r, UV, Color32::WHITE);
}

/// The beaten king going down: `a` is how far it has turned (radians), and it stays inside its own square.
pub(crate) fn draw_fallen(p: &egui::Painter, tex: egui::TextureId, r: Rect, a: f32) {
    let k = a / 1.4;
    let r = r.translate(Vec2::new(-0.27, -0.22) * r.width() * k);
    let mut m = Mesh::with_texture(tex);
    m.add_rect_with_uv(r, UV, Color32::WHITE);
    m.rotate(egui::emath::Rot2::from_angle(a), r.min + Vec2::new(0.5, 0.82) * r.width());
    p.add(Shape::mesh(m));
}

/// The glow under a king in check: red in the middle, gone at the edge of the square.
pub(crate) fn draw_check(p: &egui::Painter, c: Pos2, cell: f32, alpha: f32) {
    let mut m = Mesh::default();
    let col = |r, g, b, a: f32| Color32::from_rgba_unmultiplied(r, g, b, (a * alpha) as u8);
    m.colored_vertex(c, col(255, 42, 31, 255.0));
    const N: u32 = 32;
    for i in 0..N {
        let d = Vec2::angled(i as f32 * std::f32::consts::TAU / N as f32);
        m.colored_vertex(c + d * cell * 0.27, col(232, 16, 16, 225.0));
        m.colored_vertex(c + d * cell * 0.56, Color32::TRANSPARENT);
    }
    for i in 0..N {
        let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % N));
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b + 1);
        m.add_triangle(a, b + 1, b);
    }
    p.add(Shape::mesh(m));
}

/// An arrow from square to square, straight or L-shaped (a knight's jump, long side first). It starts at the edge of the
/// piece, so the piece stays clear, and is a single shape, so a see-through colour is even all over.
pub(crate) fn draw_arrow(p: &egui::Painter, a: Pos2, b: Pos2, cell: f32, col: Color32, knight: bool) {
    let (start, w, head_w, head_l) = (cell * 0.36, cell * 0.11, cell * 0.26, cell * 0.36);
    let corner = knight.then(|| if (b.x - a.x).abs() > (b.y - a.y).abs() { Pos2::new(b.x, a.y) } else { Pos2::new(a.x, b.y) });
    let left = |d: Vec2| Vec2::new(d.y, -d.x);
    let d1 = (corner.unwrap_or(b) - a).normalized();
    let d2 = (b - corner.unwrap_or(a)).normalized();
    let (s, base) = (a + d1 * start, b - d2 * head_l);
    // the outline, clockwise on screen: up the left side, round the head, down the right side
    let mut pts = vec![s + left(d1) * w];
    if let Some(c) = corner { pts.push(c + (left(d1) + left(d2)) * w); }
    pts.extend([base + left(d2) * w, base + left(d2) * head_w, b, base - left(d2) * head_w, base - left(d2) * w]);
    if let Some(c) = corner { pts.push(c - (left(d1) + left(d2)) * w); }
    pts.push(s - left(d1) * w);
    let tris: &[[u32; 3]] = if corner.is_some() { &[[0, 1, 7], [0, 7, 8], [1, 2, 6], [1, 6, 7], [2, 3, 4], [2, 4, 6], [6, 4, 5]] }
        else { &[[0, 1, 5], [0, 5, 6], [1, 2, 3], [1, 3, 5], [5, 3, 4]] };
    // the inside, half a pixel in, and a one-pixel edge that fades out (egui only smooths convex shapes)
    let n = pts.len();
    let half = 0.5 / p.ctx().pixels_per_point();
    let mut m = Mesh::default();
    for i in 0..n {
        let (e, f) = ((pts[i] - pts[(i + n - 1) % n]).normalized(), (pts[(i + 1) % n] - pts[i]).normalized());
        let (ne, nf) = (left(e), left(f)); // outward normals of the two edges
        let out = (ne + nf) / (1.0 + ne.dot(nf)).max(0.25) * half;
        m.colored_vertex(pts[i] - out, col);
        m.colored_vertex(pts[i] + out, Color32::TRANSPARENT);
    }
    for t in tris { m.add_triangle(t[0] * 2, t[1] * 2, t[2] * 2); }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        m.add_triangle(i * 2, i * 2 + 1, j * 2 + 1);
        m.add_triangle(i * 2, j * 2 + 1, j * 2);
    }
    p.add(Shape::mesh(m));
}

/// Whether two squares are a knight's jump apart.
pub(crate) fn knight_jump(a: shakmaty::Square, b: shakmaty::Square) -> bool {
    let d = |x: u32, y: u32| x.abs_diff(y);
    d(a.file().into(), b.file().into()) * d(a.rank().into(), b.rank().into()) == 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_set_and_texture_loads() {
        for s in 0..SETS.len() { for c in Color::ALL { for r in Role::ALL {
            let svg = piece_svg(s, c, r);
            assert!(!svg.contains(&b'{'), "a colour is missing in {} {r:?}", SETS[s].0);
            let px = crate::vision::raster(&svg, 64);
            let solid = px.chunks(4).filter(|p| p[3] > 200).count();
            assert!((500..3000).contains(&solid), "{} {c:?} {r:?}: {solid} solid pixels of 4096", SETS[s].0);
        } } }
        for b in &BOARDS { if let Some((_, t)) = b.tex { let im = webp(t); assert_eq!((im.width(), im.height()), (1280, 1280), "{}", b.name); } }
        for (_, b, s, p) in THEMES { assert!(b < BOARDS.len() && s < SETS.len() && p < crate::sound::PACKS.len()); }
    }

    /// A light piece on a light square and a dark one on a dark square still stand out, whatever is combined.
    #[test]
    fn pieces_are_told_apart_by_brightness() {
        let lum = |h: &str| { let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f32; 0.3 * v(1) + 0.59 * v(3) + 0.11 * v(5) };
        for (name, m) in &SETS { if let Some([w, b]) = m { assert!(lum(w.b) - lum(b.a) > 80.0, "{name}"); } }
    }
}
