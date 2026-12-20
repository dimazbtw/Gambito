//! Aberturas: gambits and defences, line by line. The lines, the words and how often people play each reply come from
//! assets/openings.json (made by the generator described in DEVELOPMENT.md: the Human's network plays the opponent,
//! Stockfish plays you). Here: the page with all of them, the page of one, learning a line, training it from memory, and
//! when it comes back (kept in progress.json).
use crate::i18n::tl;
use crate::screens::segmented;
use crate::train::{line, today};
use crate::*;
use std::sync::OnceLock;

pub(crate) struct Line { sans: String, name: String, short: String, p: f32, ess: bool, end: String }
pub(crate) struct Opening {
    pub id: String, name: String, about: String, idea: String,
    me: Color, gambit: bool,
    start: Vec<(Chess, Move, String)>, // the moves that make it
    pos: Chess,                        // ... and where they lead
    lines: Vec<Line>,
    notes: HashMap<String, String>,    // "e4 e5 Nf3" -> why you play that last move
    odds: HashMap<String, f32>,        // ... -> how often people play it, if it is the opponent's
}

#[cfg(test)]
impl Opening {
    /// Everything in it that has to be translated.
    pub(crate) fn texts(&self) -> Vec<String> {
        [&self.name, &self.about, &self.idea].into_iter().chain(self.notes.values()).chain(self.lines.iter().flat_map(|l| [&l.name, &l.end])).cloned().collect()
    }
}

/// Every opening, read once (main.rs asks for it in the background when the app starts).
pub(crate) fn all() -> &'static [Opening] {
    static ALL: OnceLock<Vec<Opening>> = OnceLock::new();
    ALL.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("../assets/openings.json")).unwrap();
        let s = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        v.as_array().unwrap().iter().map(|o| {
            let start = line(o["start"].as_str().unwrap_or_default());
            let pos = start.last().map_or_else(Chess::default, |(b, m, _)| b.clone().play(m.clone()).unwrap());
            Opening {
                id: s(&o["id"]), name: s(&o["name"]), about: s(&o["about"]), idea: s(&o["idea"]), me: if o["side"] == "w" { Color::White } else { Color::Black }, gambit: o["kind"] == "g", start, pos,
                lines: o["lines"].as_array().unwrap().iter().map(|l| Line { sans: s(&l["s"]), name: s(&l["n"]), short: s(&l["k"]), p: l["p"].as_f64().unwrap_or(0.0) as f32, ess: l["ess"] == true, end: s(&l["end"]) }).collect(),
                notes: o["notes"].as_object().unwrap().iter().map(|(k, x)| (k.clone(), s(x))).collect(),
                odds: o["odds"].as_object().unwrap().iter().map(|(k, x)| (k.clone(), x.as_f64().unwrap_or(0.0) as f32)).collect(),
            }
        }).collect()
    })
}

/// How each line is going: opening id -> name of the line -> (clean runs in a row, the day it comes back).
pub(crate) type Records = HashMap<String, HashMap<String, (u32, u64)>>;

/// Days until a line comes back, after 1, 2, 3... clean runs.
const WAIT: [u64; 6] = [1, 3, 7, 14, 30, 60];

/// The record of a line after a run: learned (it can be trained from today on), with a mistake (back to the start), or
/// clean (it comes back later and later; training it before its day doesn't move it).
fn after_run(was: Option<(u32, u64)>, learn: bool, miss: bool, day: u64) -> (u32, u64) {
    match was {
        Some(w) if learn => w,
        _ if learn || miss => (0, day),
        Some(w) if w.1 > day => w,
        _ => { let lv = was.map_or(0, |w| w.0) + 1; (lv, day + WAIT[(lv as usize).min(WAIT.len()) - 1]) }
    }
}

/// The openings that used to be lessons of Aprender: what was learned there goes on here, with its main line known.
pub(crate) fn from_lessons(lessons: &HashMap<String, u32>) -> Records {
    const OLD: [(&str, &str); 26] = [("queensGambit", "queens"), ("kingsGambit", "kings"), ("evansGambit", "evans"), ("scotchGambit", "scotch"), ("danishGambit", "danish"), ("viennaGambit", "vienna"), ("smithMorra", "morra"),
        ("alienGambit", "alien"), ("friedLiver", "friedLiver"), ("budapestGambit", "budapest"), ("englundGambit", "englund"), ("staffordGambit", "stafford"), ("benkoGambit", "benko"), ("albinGambit", "albin"),
        ("sicilian", "najdorf"), ("french", "french"), ("caroKann", "caroKann"), ("scandinavian", "scandinavian"), ("pirc", "pirc"), ("petrov", "petrov"), ("queensDeclined", "qgd"), ("slav", "slav"),
        ("kingsIndian", "kid"), ("nimzoIndian", "nimzo"), ("grunfeld", "grunfeld"), ("dutch", "dutch")];
    OLD.iter().filter(|(old, _)| lessons.get(*old).is_some_and(|&n| n > 0))
        .filter_map(|(_, id)| { let o = all().iter().find(|o| o.id == *id)?; Some((o.id.clone(), HashMap::from([(o.lines[0].name.clone(), (1, today()))]))) }).collect()
}

/// A line being learned (the note says why, an arrow shows the move) or trained (nothing is shown).
pub(crate) struct Run {
    o: usize, i: usize, learn: bool,
    queue: Option<Vec<(usize, usize)>>, // reviewing: the lines still to come
    line: Vec<(Chess, Move, String)>,
    skip: usize,                  // the moves before this one play themselves
    seen: usize,                  // moves already judged (after_move can be called again for the same one)
    auto: bool,                   // the move being played is the line's, not the player's
    miss: u32, tries: u32, hint: bool, pub done: bool,
    msg: Option<(String, String)>, // what is wrong with the last move
    asked: String,                // the position the engine is explaining it for
    next_at: Option<f64>,         // when the next move plays itself
    undo_at: Option<f64>,         // when a wrong move is taken back
}
impl Run {
    pub(crate) fn can_move(&self) -> bool { !self.done && self.next_at.is_none() && self.undo_at.is_none() }
}

/// What the pages remember.
#[derive(Default)]
pub(crate) struct Pages { pub open: Option<usize>, kind: usize, side: usize, search: String, hover: Option<(usize, f64)>, show: (usize, f64) } // show: 0 = the start, n = line n-1, and since when

/// Without accents or capitals, to search.
fn flat(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'â' | 'ã' | 'ä' => 'a', 'é' | 'ê' | 'è' | 'ë' => 'e', 'í' | 'ï' => 'i', 'ó' | 'ô' | 'õ' | 'ö' => 'o', 'ú' | 'ü' => 'u', 'ç' => 'c', c => c }).collect()
}

fn pct(p: f32) -> String { if p < 0.01 { "<1%".into() } else { format!("{:.0}%", p * 100.0) } }
fn side_name(o: &Opening) -> &'static str { if o.me == Color::White { tl("Jogas de brancas") } else { tl("Jogas de pretas") } }

impl App {
    fn rec(&self, o: usize, i: usize) -> Option<(u32, u64)> { let o = &all()[o]; self.progress.openings.get(&o.id)?.get(&o.lines[i].name).copied() }
    fn op_known(&self, o: usize, ess: bool) -> usize { (0..all()[o].lines.len()).filter(|&i| all()[o].lines[i].ess == ess && self.rec(o, i).is_some_and(|r| r.0 > 0)).count() }
    fn op_due(&self, o: usize) -> Vec<(usize, usize)> { (0..all()[o].lines.len()).filter(|&i| self.rec(o, i).is_some_and(|r| r.1 <= today())).map(|i| (o, i)).collect() }
    pub(crate) fn op_due_all(&self) -> Vec<(usize, usize)> { if self.progress.openings.is_empty() { vec![] } else { (0..all().len()).flat_map(|o| self.op_due(o)).collect() } }
    fn op_next(&self, o: usize) -> Option<usize> { (0..all()[o].lines.len()).find(|&i| self.rec(o, i).is_none()) }

    /// Back to the page with all of them.
    pub(crate) fn leave_openings(&mut self) { self.back_to_game(); self.ops.open = None; }
    fn open_opening(&mut self, o: usize) { self.back_to_game(); self.ops.open = Some(o); self.ops.show = (0, self.time + 0.16); self.tab = 7; }

    // ---------- learning and training a line ----------

    fn op_start(&mut self, o: usize, i: usize, learn: bool, queue: Option<Vec<(usize, usize)>>) {
        let op = &all()[o];
        let moves = line(&op.lines[i].sans);
        // what you have learned already plays itself: the shared beginning when learning, the opening's own moves when training another line
        let shared = |k: usize| op.lines[k].sans.split(' ').zip(op.lines[i].sans.split(' ')).take_while(|(a, b)| a == b).count();
        let skip = if learn { (0..op.lines.len()).filter(|&k| k != i && self.rec(o, k).is_some()).map(shared).max().unwrap_or(0) } else if i > 0 { op.start.len() } else { 0 };
        let skip = if skip + 1 >= moves.len() { 0 } else { skip };
        self.ops.open = Some(o);
        self.tab = 7;
        self.set_board(Chess::default(), op.me, Mode::Opening(Run { o, i, learn, queue, line: moves, skip, seen: 0, auto: false, miss: 0, tries: 0, hint: false, done: false, msg: None, asked: String::new(), next_at: None, undo_at: None }));
        self.op_step();
    }

    /// The lines due today, of one opening or of all.
    fn op_review(&mut self, mut due: Vec<(usize, usize)>) {
        if due.is_empty() { return; }
        let (o, i) = due.remove(0);
        self.op_start(o, i, false, Some(due));
    }

    /// The next move of the line: the player's, one that plays itself, or the end.
    fn op_step(&mut self) {
        let (at, now, me) = (self.hist.len(), self.time, self.me);
        let Mode::Opening(r) = &mut self.mode else { return };
        (r.seen, r.tries, r.hint) = (at, 0, false);
        if at >= r.line.len() { return self.op_end(); }
        let mine = r.line[at].0.turn() == me && at >= r.skip;
        r.next_at = (!mine).then_some(now + if at < r.skip { 0.24 } else { 0.52 });
        self.thinking = !mine;
        self.op_arrow();
    }

    fn op_arrow(&mut self) {
        let Mode::Opening(r) = &self.mode else { return };
        let m = &r.line[self.hist.len()].1;
        self.marks = if r.next_at.is_none() && (r.learn || r.hint) { m.from().map(|f| Mark::Arrow(f, dest(m), 1)).into_iter().collect() } else { vec![] };
    }

    /// After every move: the line's own, or was it the one the player should find?
    pub(crate) fn op_after_move(&mut self) {
        let now = self.time;
        let Mode::Opening(r) = &mut self.mode else { return };
        let Some(k) = self.mvs.len().checked_sub(1).filter(|&k| k >= r.seen) else { return }; // already judged
        r.seen = k + 1;
        if std::mem::take(&mut r.auto) { return self.op_step(); }
        let want = r.line[k].1.clone();
        if self.mvs[k] == want { r.msg = None; self.quality[k] = Some((Class::Best, None)); return self.op_step(); }
        r.tries += 1;
        if !r.learn { r.miss += 1; r.hint = r.tries > 1; }
        r.msg = Some((tr!("{} não é o lance desta linha", self.hist[k].1), if r.learn { tl("A ver porquê…") } else if r.hint { tl("Segue a seta e fixa a ideia.") } else { tl("Tenta lembrar-te da ideia e joga outra vez.") }.into()));
        r.undo_at = Some(now + 0.9);
        r.asked = fen_of(&self.hist[k].0);
        if r.learn { self.player.send(Job::Why { fen: r.asked.clone(), moves: [engine::uci(&self.mvs[k]), engine::uci(&want)] }); }
        self.quality[k] = Some((Class::Mistake, None));
        self.thinking = true;
        sound::play(sound::Snd::Wrong);
    }

    /// The engine looked at the wrong move (the first of the two) and at the line's: as good but another way, or what it gives away.
    pub(crate) fn op_why(&mut self, fen: &str, moves: &[String; 2], judged: &[engine::Scored]) {
        let k = match &self.mode { Mode::Opening(r) if r.msg.is_some() && r.asked == fen => r.seen - r.undo_at.is_some() as usize, _ => return };
        let Mode::Opening(r) = &self.mode else { return };
        let (before, want, san) = &r.line[k];
        let Some(bad) = UciMove::from_ascii(moves[0].as_bytes()).ok().and_then(|u| u.to_move(before).ok()) else { return };
        let find = |u: &String| judged.iter().find(|j| j.1[0] == *u);
        let lost = find(&moves[1]).zip(find(&moves[0])).map_or(0.0, |(a, b)| win_pct(a.0 as f64) - win_pct(b.0 as f64));
        let text = if lost < 3.0 { tr!("Também se pode jogar, mas esta linha segue com {}.", san) } else { costs(before, &bad, want, find(&moves[0]).and_then(|j| j.1.get(1))) };
        if let Mode::Opening(Run { msg: Some(m), .. }) = &mut self.mode { m.1 = text; }
    }

    /// The timed parts: the moves that play themselves, and taking back a wrong one.
    pub(crate) fn tick_opening(&mut self) {
        if let Ok(how) = std::env::var("GAMBITO_SOLVE") { self.op_dev(&how); }
        let Mode::Opening(r) = &mut self.mode else { return };
        let Some(t) = r.undo_at.or(r.next_at) else { return };
        if self.time < t { return self.ctx.request_repaint_after(std::time::Duration::from_secs_f64(t - self.time)); }
        self.view = None;
        if r.undo_at.take().is_some() {
            r.seen -= 1;
            self.truncate_to(self.hist.len() - 1);
            return self.op_arrow();
        }
        r.next_at = None;
        r.auto = true;
        let m = r.line[self.hist.len()].1.clone();
        self.play(m);
    }

    /// Dev only: GAMBITO_SOLVE=right|wrong plays the line like a user would (wrong: with one bad move first).
    fn op_dev(&mut self, how: &str) {
        let Mode::Opening(r) = &self.mode else { return };
        let at = self.hist.len();
        if !r.can_move() || at >= r.line.len() || at < r.skip || (r.msg.is_some() && how == "wrong") { return; } // a bad move stays on screen, to be photographed
        let want = r.line[at].1.clone();
        let m = if how == "wrong" && at >= r.skip.max(6) { self.pos.legal_moves().into_iter().find(|m| *m != want).unwrap() } else { want };
        if let Some(f) = m.from() { self.try_move(f, dest(&m)); }
    }

    fn op_end(&mut self) {
        let Mode::Opening(r) = &mut self.mode else { return };
        r.done = true;
        let (op, i, miss) = (&all()[r.o], r.i, r.miss > 0);
        let rec = self.progress.openings.entry(op.id.clone()).or_default().entry(op.lines[i].name.clone());
        let was = match &rec { std::collections::hash_map::Entry::Occupied(e) => Some(*e.get()), _ => None };
        *rec.or_default() = after_run(was, r.learn, miss && !r.learn, today());
        if let Some(q) = r.queue.as_mut().filter(|_| miss) { q.push((r.o, i)); }
        self.marks.clear();
        self.thinking = false;
        self.progress.save();
        if !miss { sound::play(sound::Snd::Right); }
    }

    fn op_hint(&mut self) {
        let Mode::Opening(r) = &mut self.mode else { return };
        if !r.can_move() { return; }
        r.miss += 1;
        r.hint = true;
        self.op_arrow();
    }

    /// The same line from its start; a mistake already made stays.
    fn op_again(&mut self) {
        let Mode::Opening(r) = &mut self.mode else { return };
        let (o, i, learn, miss, queue) = (r.o, r.i, r.learn, r.miss, r.queue.take());
        self.op_start(o, i, learn, queue);
        if let Mode::Opening(r) = &mut self.mode { r.miss = miss; }
    }

    /// A game against the Human that starts in the opening.
    fn op_play(&mut self, o: usize) {
        self.set_human(true);
        self.both = false;
        self.new_game(all()[o].me);
        for (before, m, san) in &all()[o].start { self.hist.push((before.clone(), san.clone())); self.mvs.push(m.clone()); self.quality.push(Some((Class::Book, None))); }
        self.pos = all()[o].pos.clone();
        self.last = self.last_at(self.hist.len());
        self.panel_tab = 0;
        self.tab = 0;
        self.after_move();
    }

    // ---------- what is drawn ----------

    /// Two parts: the essential lines and the others, each with how much of it is known.
    fn op_bar(&self, p: &egui::Painter, r: Rect, o: usize) {
        let (n, e) = (all()[o].lines.len() as f32, all()[o].lines.iter().filter(|l| l.ess).count() as f32);
        let cut = r.left() + (r.width() - 3.0) * e / n;
        for (a, b, f) in [(r.left(), cut, self.op_known(o, true) as f32 / e), (cut + 3.0, r.right(), self.op_known(o, false) as f32 / (n - e).max(1.0))] {
            let q = Rect::from_min_max(Pos2::new(a, r.top()), Pos2::new(b, r.bottom()));
            p.rect_filled(q, 3.0, FACE);
            if f > 0.0 { p.rect_filled(Rect::from_min_size(q.min, Vec2::new((q.width() * f).max(5.0), q.height())), 3.0, GOLD); }
        }
    }

    pub(crate) fn openings_page(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let known: usize = (0..all().len()).map(|o| self.op_known(o, true) + self.op_known(o, false)).sum();
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::hover());
        let t = ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, tl("Aberturas"), f_semi(30.0), CREAM);
        ui.painter().text(Pos2::new(t.right() + 16.0, r.center().y + 4.0), egui::Align2::LEFT_CENTER, tr!("{} linhas sabidas", known), f_text(15.0), TEXT2);
        ui.add_space(8.0);
        let due = self.op_due_all();
        if !due.is_empty() {
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 76.0), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(r, 10.0, CARD);
            self.pic(&p, "daily", Rect::from_center_size(Pos2::new(r.left() + 40.0, r.center().y), Vec2::splat(48.0)));
            let b = Rect::from_center_size(Pos2::new(r.right() - 81.0, r.center().y), Vec2::new(130.0, 46.0));
            p.text(Pos2::new(r.left() + 80.0, r.center().y - 12.0), egui::Align2::LEFT_CENTER, if due.len() == 1 { tl("1 linha para rever hoje").to_string() } else { tr!("{} linhas para rever hoje", due.len()) }, f_semi(18.0), CREAM);
            let names: Vec<String> = (0..all().len()).map(|o| (o, due.iter().filter(|d| d.0 == o).count())).filter(|x| x.1 > 0).map(|(o, n)| format!("{} ({n})", tl(&all()[o].name))).collect();
            let g = fit(ui, names.join(", "), f_text(14.5), TEXT2, b.left() - r.left() - 100.0);
            p.galley(Pos2::new(r.left() + 80.0, r.center().y + 12.0 - g.size().y / 2.0), g, TEXT2);
            if gold_btn(&mut ui.new_child(egui::UiBuilder::new().max_rect(b)), tl("Rever"), None, b.size()) { self.op_review(due); return; }
            ui.add_space(12.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(12.0);
            if let Some(k) = segmented(ui, "opkind", 280.0, &[tl("Todas"), tl("Gambitos"), tl("Defesas")], self.ops.kind) { self.ops.kind = k; }
            if let Some(k) = segmented(ui, "opside", 372.0, &[tl("Brancas e pretas"), tl("Brancas"), tl("Pretas")], self.ops.side) { self.ops.side = k; }
            ui.add_sized(Vec2::new((w - 676.0).clamp(220.0, 340.0), 38.0), egui::TextEdit::singleline(&mut self.ops.search).hint_text(tl("Procurar abertura")).margin(egui::Margin::symmetric(12, 9)).font(f_text(15.0)));
        });
        let q = flat(self.ops.search.trim());
        let fits: Vec<usize> = (0..all().len()).filter(|&i| { let o = &all()[i];
            self.ops.kind != if o.gambit { 2 } else { 1 } && self.ops.side != if o.me == Color::White { 2 } else { 1 } && (flat(&o.name).contains(&q) || flat(tl(&o.name)).contains(&q)) }).collect();
        if fits.is_empty() { ui.add_space(40.0); ui.vertical_centered(|ui| ui.label(text(tl("Não há aberturas com esse nome."), 15.0, MUTED))); }
        let cols = (((w + 14.0) / 386.0) as usize).max(1);
        let cw = (w - 14.0 * (cols - 1) as f32) / cols as f32;
        let (mut go, mut hover) = (None, None);
        for (gambit, title) in [(true, tl("Gambitos")), (false, tl("Defesas"))] {
            let list: Vec<usize> = fits.iter().copied().filter(|&o| all()[o].gambit == gambit).collect();
            if list.is_empty() { continue; }
            ui.add_space(22.0);
            ui.label(semi(title, 20.0));
            ui.add_space(6.0);
            for row in list.chunks(cols) {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 172.0), Sense::hover());
                ui.add_space(14.0 - ui.spacing().item_spacing.y);
                if !ui.is_rect_visible(r) { continue; }
                for (k, &o) in row.iter().enumerate() {
                    let r = Rect::from_min_size(r.min + Vec2::new(k as f32 * (cw + 14.0), 0.0), Vec2::new(cw, 172.0));
                    let resp = ui.interact(r, egui::Id::unique(("op", o)), Sense::click());
                    if resp.hovered() { hover = Some(o); }
                    self.op_card(ui, r, o, resp.hovered());
                    if named(resp, tl(&all()[o].name)).clicked() { go = Some(o); }
                }
            }
        }
        if hover != self.ops.hover.map(|h| h.0) { self.ops.hover = hover.map(|o| (o, self.time + 0.12)); }
        if let Some(o) = go { self.open_opening(o); }
    }

    /// One opening in the list. Under the mouse, its moves are played.
    fn op_card(&mut self, ui: &egui::Ui, r: Rect, o: usize, hot: bool) {
        let op = &all()[o];
        let p = ui.painter().clone();
        p.rect_filled(r, 10.0, if hot { CARD } else { PANEL });
        let b = Rect::from_min_size(r.min + Vec2::splat(12.0), Vec2::splat(148.0));
        let black = op.me == Color::Black;
        match self.ops.hover { Some((h, t0)) if h == o => self.replay(&ui.painter_at(b), b, &op.start, self.time - t0, 0.33, black), _ => self.mini_board(&ui.painter_at(b), b, &op.pos, black, None, &[]) }
        let (x, w) = (b.right() + 16.0, r.right() - b.right() - 28.0);
        let g = fit(ui, tl(&op.name).into(), f_semi(17.0), CREAM, w);
        p.galley(Pos2::new(x, r.top() + 13.0), g, CREAM);
        let c = Rect::from_min_size(Pos2::new(x, r.top() + 41.0), Vec2::splat(12.0));
        p.rect_filled(c, 3.0, if black { Color32::from_rgb(15, 14, 13) } else { CREAM });
        if black { p.rect_stroke(c, 3.0, Stroke::new(1.5, Color32::from_rgb(139, 134, 128)), egui::StrokeKind::Inside); }
        p.text(Pos2::new(x + 19.0, c.center().y), egui::Align2::LEFT_CENTER, side_name(op), f_text(13.0), TEXT2);
        p.galley(Pos2::new(x, r.top() + 61.0), p.layout(tl(&op.about).into(), f_text(13.5), TEXT2, w), TEXT2);
        let (n, y) = (op.lines.len(), r.bottom() - 30.0);
        if self.progress.openings.contains_key(&op.id) {
            p.text(Pos2::new(x, y), egui::Align2::LEFT_CENTER, tr!("{} de {} linhas", self.op_known(o, true) + self.op_known(o, false), n), f_semi(13.0), CREAM);
            let due = self.op_due(o).len();
            if due > 0 { p.text(Pos2::new(x + w, y), egui::Align2::RIGHT_CENTER, tr!("{} para rever", due), f_semi(13.0), GOLD); }
        } else { p.text(Pos2::new(x, y), egui::Align2::LEFT_CENTER, tr!("{} linhas", n), f_text(13.0), MUTED); }
        self.op_bar(&p, Rect::from_min_size(Pos2::new(x, r.bottom() - 18.0), Vec2::new(w, 6.0)), o);
    }

    /// One opening: its idea, its lines and what to do next. The board plays the line under the mouse.
    pub(crate) fn opening_page(&mut self, ui: &mut egui::Ui, content: Rect) {
        let Some(o) = self.ops.open else { return };
        let op = &all()[o];
        let (area, panel) = Self::split(content);
        let b = Self::lone_board(area);
        self.fit_pieces((b.width() / 8.0 * ui.ctx().pixels_per_point()).round() as u32);
        let (show, t0) = self.ops.show;
        let moves = if show == 0 { op.start.clone() } else { line(&op.lines[show - 1].sans).split_off(op.start.len()) };
        self.replay(&ui.painter_at(b), b, &moves, self.time - t0, if show == 0 { 0.38 } else { 0.52 }, op.me == Color::Black);

        let (back, rest) = self.panel_head(ui, panel, "l-openings", tl(&op.name), true);
        if back { return self.leave_openings(); }
        let (due, next) = (self.op_due(o), self.op_next(o));
        let (pick, over) = (std::cell::Cell::new(None), std::cell::Cell::new(None));
        self.panel_parts(ui, rest, ("opening", o), 124.0, &mut |s, ui| {
            s.coach(ui, "p-explica", |ui| { bubble_title(ui, None, side_name(op)); ui.add(egui::Label::new(egui::RichText::new(tl(&op.idea)).size(14.5)).wrap()); });
            ui.add_space(14.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
            s.op_bar(ui.painter(), r, o);
            ui.label(text(tr!("{} de {} linhas sabidas", s.op_known(o, true) + s.op_known(o, false), op.lines.len()), 13.5, TEXT2));
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, l) in op.lines.iter().enumerate() {
                if i == 0 || l.ess != op.lines[i - 1].ess { ui.add_space(16.0); ui.label(semi(if l.ess { tl("Linhas essenciais") } else { tl("Mais linhas e armadilhas") }, 15.0)); ui.add_space(6.0); }
                let (r, resp) = crate::screens::list_row(ui, 52.0);
                if resp.hovered() { over.set(Some(i + 1)); }
                s.op_row(ui, r, o, i);
                if named(resp, tl(&l.name)).clicked() { pick.set(Some(i)); }
            }
            ui.add_space(12.0);
            ui.label(text(tl("Percentagens estimadas para jogadores de 1200 a 1800."), 12.5, MUTED));
        }, &mut |s, ui| {
            let w = ui.available_width();
            let label = match (due.len(), next) { (1, _) => tl("Rever 1 linha").to_string(), (n @ 2.., _) => tr!("Rever {} linhas", n), (_, Some(_)) if s.progress.openings.contains_key(&op.id) => tl("Aprender a próxima linha").into(), (_, Some(_)) => tl("Começar a aprender").into(), _ => tl("Treinar uma linha à sorte").into() };
            if gold_btn(ui, &label, None, Vec2::new(w, 48.0)) {
                match next { _ if !due.is_empty() => s.op_review(due.clone()), Some(i) => s.op_start(o, i, true, None), None => { let i = s.rng.next() as usize % op.lines.len(); s.op_start(o, i, false, None); } }
                return;
            }
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                let both = !due.is_empty() && next.is_some();
                let size = Vec2::new(if both { (w - 8.0) / 2.0 } else { w }, 40.0);
                if both && dark_btn(ui, tl("Linha nova"), Some(Ico::Book), size, false) { s.op_start(o, next.unwrap(), true, None); }
                if dark_btn(ui, if both { tl("Jogar") } else { tl("Jogar contra o Humano") }, Some(Ico::Play), size, false) { s.op_play(o); }
            });
        });
        if let Some(k) = over.get().filter(|&k| k != self.ops.show.0) { self.ops.show = (k, self.time + 0.16); }
        if let Some(i) = pick.get() { self.op_start(o, i, self.rec(o, i).is_none(), None); }
    }

    /// A line of the list: how it is going, its name, the reply that makes it, and how often it comes up.
    fn op_row(&self, ui: &egui::Ui, r: Rect, o: usize, i: usize) {
        let (l, p, day) = (&all()[o].lines[i], ui.painter(), today());
        let q = Rect::from_center_size(Pos2::new(r.left() + 23.0, r.center().y), Vec2::splat(30.0));
        let num = |col| p.text(q.center(), egui::Align2::CENTER_CENTER, i + 1, f_semi(13.5), col);
        let when = match self.rec(o, i) {
            None => { p.rect_filled(q, 5.0, FACE); num(TEXT2); None }
            Some((0, _)) => { p.rect_filled(q, 5.0, FACE); p.rect_stroke(q, 5.0, Stroke::new(2.0, GOLD), egui::StrokeKind::Inside); num(GOLD); Some((tl("Por treinar").to_string(), GOLD)) }
            Some((_, d)) if d <= day => { p.rect_filled(q, 5.0, GOLD); ico(p, Ico::Restart, q.center(), 18.0, INK); Some((tl("Para rever").into(), GOLD)) }
            Some((_, d)) => {
                p.rect_filled(q, 5.0, POS);
                p.line(vec![q.center() + Vec2::new(-6.5, 0.5), q.center() + Vec2::new(-2.0, 5.0), q.center() + Vec2::new(7.0, -5.0)], Stroke::new(2.6, CREAM));
                Some((if d == day + 1 { tl("Volta amanhã").into() } else { tr!("Volta daqui a {} dias", d - day) }, TEXT2))
            }
        };
        let odds = if i == 0 { tl("A mais jogada").to_string() } else { tr!("{} das partidas", pct(l.p)) };
        let mut right = r.right() - 8.0;
        let dy = if when.is_some() { 9.0 } else { 0.0 };
        let mut edge = p.text(Pos2::new(right, r.center().y + dy), egui::Align2::RIGHT_CENTER, odds, f_text(12.5), MUTED).left();
        if let Some((t, col)) = when { edge = edge.min(p.text(Pos2::new(right, r.center().y - dy), egui::Align2::RIGHT_CENTER, t, f_med(12.5), col).left()); }
        right = edge - 10.0;
        let x = q.right() + 12.0;
        let g = fit(ui, tl(&l.name).into(), f_med(14.5), CREAM, right - x);
        p.galley(Pos2::new(x, r.center().y - 10.0 - g.size().y / 2.0), g, CREAM);
        p.text(Pos2::new(x, r.center().y + 10.0), egui::Align2::LEFT_CENTER, &l.short, f_text(13.0), MUTED);
    }

    /// The last reply of the opponent among those people play there (the ones that have a line): (move, odds, is it this one).
    fn op_replies(&self) -> Vec<(String, f32, bool)> {
        let Mode::Opening(r) = &self.mode else { return vec![] };
        let op = &all()[r.o];
        let at = self.hist.len().min(r.line.len());
        let at = if at > 0 && r.line[at - 1].0.turn() == op.me { at - 1 } else { at };
        if at == 0 { return vec![]; }
        let sans: Vec<&str> = op.lines[r.i].sans.split(' ').collect();
        let pre = sans[..at - 1].join(" ");
        let mut out: Vec<(String, f32, bool)> = vec![];
        for l in &op.lines {
            let Some(m) = l.sans.strip_prefix(&pre).and_then(|x| x.split_whitespace().next()) else { continue };
            let Some(&q) = op.odds.get(format!("{pre} {m}").trim_start()) else { continue };
            if !out.iter().any(|x| x.0 == m) { out.push((m.into(), q, m == sans[at - 1])); }
        }
        if !out.iter().any(|x| x.2) { return vec![]; }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    /// The panel of a line being learned or trained.
    pub(crate) fn run_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Mode::Opening(r) = &self.mode else { return };
        let (o, i, learn, done, skip, miss) = (r.o, r.i, r.learn, r.done, r.skip, r.miss);
        let (op, at, free) = (&all()[o], self.hist.len() - r.undo_at.is_some() as usize, r.can_move());
        let (l, white, left) = (&op.lines[i], op.me == Color::White, r.queue.as_ref().map(|q| q.len()));
        let (face, head, words, bad) = if done {
            if learn { ("p-feliz", tl("Linha aprendida").to_string(), tl(&l.end).to_string(), false) }
            else if miss > 0 { ("p-pensa", if miss == 1 { tl("Quase: 1 erro").into() } else { tr!("Com {} erros", miss) }, tl("Esta linha fica para rever outra vez.").into(), false) }
            else { let d = self.rec(o, i).map_or(1, |x| x.1.saturating_sub(today())); ("p-festa", tl("Sem erros").into(), if d == 1 { tl("Esta linha volta amanhã.").into() } else { tr!("Esta linha volta daqui a {} dias.", d) }, false) }
        } else if let Some((head, words)) = &r.msg { ("p-surpresa", head.clone(), words.clone(), true) }
        else if at < skip { ("p-normal", tl("Até aqui já sabes").into(), tl("Estes lances jogam-se sozinhos.").into(), false) }
        else if !free { ("p-normal", if white { tl("As pretas respondem…") } else if at > 0 { tl("As brancas respondem…") } else { tl("As brancas começam…") }.into(), String::new(), false) }
        else {
            let (before, m, san) = &r.line[at];
            let words = if learn || r.hint { let k = l.sans.split(' ').take(at + 1).collect::<Vec<_>>().join(" "); op.notes.get(&k).map_or_else(|| explain(before, m).1, |t| tl(t).to_string()) } else { tl("Qual é o lance desta linha?").into() };
            if learn { ("p-explica", tr!("Joga {}", san), words, false) } else { ("p-serio", tl("A tua vez").into(), words, false) }
        };
        let mine: Vec<usize> = (skip..r.line.len()).filter(|&k| (k % 2 == 0) == white).collect();
        let hist = numbered(&Chess::default(), &self.hist[..at].iter().map(|h| h.1.clone()).collect::<Vec<_>>());
        let replies = if at + 1 > skip { self.op_replies() } else { vec![] };
        let (back, rest) = self.panel_head(ui, rect, "l-openings", tl(&op.name), true);
        if back { return self.open_opening(o); }
        if let Some(n) = left { ui.painter().text(Pos2::new(rect.right() - 14.0, rect.top() + 24.0), egui::Align2::RIGHT_CENTER, tr!("faltam {}", n + !done as usize), f_med(13.0), MUTED); }

        // the moves so far, over the buttons; the end of them if they don't fit
        let foot = if done { 118.0 } else if learn { 68.0 } else { 92.0 };
        let strip = Rect::from_min_max(Pos2::new(rest.left(), rest.bottom() - foot - 40.0), Pos2::new(rest.right(), rest.bottom() - foot));
        ui.painter().hline(strip.x_range(), strip.top(), Stroke::new(1.0, LINE));
        let (mut hist, room) = (hist, strip.width() - 28.0);
        let mut g = ui.painter().layout_no_wrap(hist.clone(), f_text(13.5), TEXT2);
        while g.size().x > room { // drop whole moves from the front, never half a letter
            let Some((_, tail)) = hist.trim_start_matches('…').split_once(' ') else { break };
            hist = format!("…{tail}"); g = ui.painter().layout_no_wrap(hist.clone(), f_text(13.5), TEXT2);
        }
        ui.painter().galley(Pos2::new(strip.left() + 14.0, strip.center().y - g.size().y / 2.0), g, TEXT2);
        let f = Rect::from_min_max(strip.left_bottom(), rest.max);
        self.panel_parts(ui, Rect::from_min_max(rest.min, Pos2::new(rest.right(), strip.top())), ("run", o, i), 0.0, &mut |s, ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
            let w = ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, if learn { tl("Aprender") } else { tl("Treinar") }, f_text(13.5), MUTED).width();
            let g = fit(ui, tl(&l.name).into(), f_semi(15.0), CREAM, r.width() - w - 12.0);
            ui.painter().galley(Pos2::new(r.left(), r.center().y - g.size().y / 2.0), g, CREAM);
            ui.add_space(2.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
            let cw = (r.width() + 4.0) / mine.len() as f32;
            for (n, &k) in mine.iter().enumerate() {
                let q = Rect::from_min_size(r.min + Vec2::new(n as f32 * cw, 0.0), Vec2::new(cw - 4.0, 6.0));
                ui.painter().rect_filled(q, 3.0, if k < at { GOLD } else { FACE });
                if k >= at && (n == 0 || mine[n - 1] < at) && !done { ui.painter().rect_stroke(q, 3.0, Stroke::new(1.5, GOLD), egui::StrokeKind::Inside); }
            }
            ui.add_space(16.0);
            s.coach(ui, face, |ui| {
                if bad { ui.add(egui::Label::new(egui::RichText::new(&head).font(f_semi(16.0)).color(Color32::from_rgb(165, 55, 31))).wrap()); } else { bubble_title(ui, None, &head); }
                if !words.is_empty() { ui.add(egui::Label::new(egui::RichText::new(&words).size(14.5)).wrap()); }
            });
            if replies.is_empty() { return; }
            ui.add_space(20.0);
            ui.label(semi(if white { tl("O que as pretas jogam aqui") } else { tl("O que as brancas jogam aqui") }, 14.5));
            ui.add_space(4.0);
            let others = 100.0 - replies.iter().map(|x| (x.1 * 100.0).round()).sum::<f32>(); // from what is written, so that it adds up to 100
            let rows = replies.iter().map(|(m, q, on)| (m.as_str(), *q, pct(*q), if *on { 2 } else { 1 })).chain((others > 2.0).then(|| (tl("Outros"), others / 100.0, format!("{others:.0}%"), 0)));
            for (m, q, t, kind) in rows {
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
                let (p, y) = (ui.painter(), r.center().y);
                let col = [MUTED, TEXT2, CREAM][kind];
                p.text(Pos2::new(r.left(), y), egui::Align2::LEFT_CENTER, m, if kind == 0 { f_text(14.0) } else { f_med(14.0) }, col);
                p.text(Pos2::new(r.right(), y), egui::Align2::RIGHT_CENTER, t, f_med(13.5), col);
                let b = Rect::from_min_max(Pos2::new(r.left() + 70.0, y - 4.0), Pos2::new(r.right() - 48.0, y + 4.0));
                p.rect_filled(b, 4.0, FACE);
                p.rect_filled(Rect::from_min_size(b.min, Vec2::new((b.width() * q.min(1.0)).max(4.0), 8.0)), 4.0, [LINE2, Color32::from_rgb(119, 114, 107), GOLD][kind]);
            }
        }, &mut |_, _| {});

        ui.painter().rect_filled(f, egui::CornerRadius { nw: 0, ne: 0, sw: 5, se: 5 }, HEAD);
        ui.scope_builder(egui::UiBuilder::new().max_rect(f.shrink(12.0)), |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            let w = ui.available_width();
            let half = Vec2::new((w - 8.0) / 2.0, 42.0);
            if !done {
                ui.horizontal(|ui| {
                    if learn { if dark_btn(ui, tl("Treinar já"), Some(Ico::Target), half, false) { return self.op_start(o, i, false, None); } }
                    else if dark_btn(ui, tl("Dica"), Some(Ico::Bulb), half, false) { self.op_hint(); }
                    if dark_btn(ui, tl("Recomeçar"), Some(Ico::Restart), half, false) { self.op_again(); }
                });
                if !learn { ui.label(text(tl("Com dica, a linha conta como errada."), 12.5, MUTED)); }
                return;
            }
            let next = self.op_next(o);
            let (what, label) = match left {
                _ if learn => (1, tl("Treinar sem ajuda").to_string()),
                Some(0) => (0, tl("Acabar").into()),
                Some(n) => (2, tr!("Próxima linha ({})", n)),
                None if miss > 0 => (1, tl("Treinar outra vez").into()),
                None if next.is_some() => (3, tl("Aprender a próxima linha").into()),
                None => (0, tl("Acabar").into()),
            };
            if gold_btn(ui, &label, None, Vec2::new(w, 46.0)) {
                match what {
                    1 => self.op_start(o, i, false, None),
                    2 => { let q = if let Mode::Opening(r) = &mut self.mode { r.queue.take() } else { None }; self.op_review(q.unwrap_or_default()); }
                    3 => self.op_start(o, next.unwrap(), true, None),
                    _ => self.open_opening(o),
                }
                return;
            }
            ui.add_space(1.0);
            ui.horizontal(|ui| {
                let half = Vec2::new(half.x, 38.0);
                if dark_btn(ui, tl("Todas as linhas"), Some(Ico::List), half, false) { self.open_opening(o); }
                if dark_btn(ui, tl("Jogar"), Some(Ico::Play), half, false) { self.op_play(o); }
            });
        });
    }

    /// Dev only: GAMBITO_OPENING=evans opens it; evans.a3 learns its line 3 (from 0), evans.t3 trains it, evans.j plays it.
    pub(crate) fn dev_opening(&mut self, v: &str) {
        let (id, what) = v.split_once('.').unwrap_or((v, ""));
        let Some(o) = all().iter().position(|o| o.id == id) else { return };
        match (what.get(..1), what.get(1..).and_then(|n| n.parse::<usize>().ok()).filter(|&i| i < all()[o].lines.len())) {
            (Some("j"), _) => self.op_play(o),
            (Some(k), Some(i)) => self.op_start(o, i, k == "a", None),
            _ => self.open_opening(o),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line can be played, belongs to its opening, ends with your move, and has words on every move you are asked for.
    #[test]
    fn lines_are_complete() {
        assert!(all().len() >= 40, "{}", all().len());
        for o in all() {
            let (start, mut names) = (o.start.iter().map(|m| m.2.as_str()).collect::<Vec<_>>().join(" "), std::collections::HashSet::new());
            assert!(o.lines.iter().any(|l| l.ess) && o.lines[0].ess && o.lines.is_sorted_by_key(|l| !l.ess), "{}", o.id);
            for l in &o.lines {
                let moves = line(&l.sans);
                assert_eq!(moves.len(), l.sans.split(' ').count(), "{}: {}", o.id, l.name);
                assert!(l.sans.starts_with(&start) && moves.last().unwrap().0.turn() == o.me, "{}: {}", o.id, l.name);
                assert!(names.insert(&l.name), "{}: two lines called {}", o.id, l.name); // the records go by name
                for (k, (before, m, san)) in moves.iter().enumerate() {
                    assert_eq!(&SanPlus::from_move(before.clone(), m.clone()).to_string(), san, "{}: {}", o.id, l.name);
                    let key = l.sans.split(' ').take(k + 1).collect::<Vec<_>>().join(" ");
                    if before.turn() == o.me { assert!(o.notes.contains_key(&key), "{}: no words for {key}", o.id); }
                }
            }
        }
    }

    #[test]
    fn lines_come_back_later_and_later() {
        assert_eq!(after_run(None, true, false, 100), (0, 100)); // learned: to train today
        assert_eq!(after_run(Some((2, 105)), true, false, 100), (2, 105)); // learned again: nothing changes
        assert_eq!(after_run(Some((0, 100)), false, false, 100), (1, 101));
        assert_eq!(after_run(Some((1, 101)), false, false, 101), (2, 104));
        assert_eq!(after_run(Some((2, 104)), false, false, 102), (2, 104)); // before its day
        assert_eq!(after_run(Some((5, 90)), false, true, 100), (0, 100)); // a mistake: back to the start
        assert_eq!(after_run(Some((9, 100)), false, false, 100), (10, 160));
    }

    #[test]
    fn finished_lessons_become_lines() {
        let r = from_lessons(&HashMap::from([("queensGambit".to_string(), 1), ("fork".to_string(), 5), ("sicilian".to_string(), 1)]));
        assert_eq!(r.len(), 2);
        assert!(r["queens"].contains_key(&all().iter().find(|o| o.id == "queens").unwrap().lines[0].name) && r.contains_key("najdorf"));
    }

    #[test]
    fn search_ignores_accents() { assert_eq!(flat("Gambito Göring, Índia"), "gambito goring, india"); }
}
