//! The screens (they follow design-html): a fixed side menu, the board with its panel (Jogar / Análise da partida, and
//! the puzzles and lessons of learn.rs), Início and Analisar. The pictures are decoded the first time they are drawn.
use crate::i18n::tl;
use crate::train::{daily, today, LESSONS};
use crate::*;
use shakmaty::FromSetup;

/// White's winning chances (0..100) back to centipawns, for the number on the evaluation bar.
fn cp_of_win(w: f32) -> f32 {
    let w = w.clamp(0.5, 99.5);
    -(100.0 / w - 1.0).ln() / 0.003_682_08
}

/// A line of a list: the frame, and whether it was clicked.
pub(crate) fn list_row(ui: &mut egui::Ui, h: f32) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    if resp.hovered() { ui.painter().rect_filled(r, 5.0, CARD); }
    (r, resp.on_hover_cursor(egui::CursorIcon::PointingHand))
}

/// The columns of a hub: side by side when there is room, else one under the other.
pub(crate) fn columns(ui: &mut egui::Ui, n: usize, add: impl FnOnce(&mut egui::Ui)) {
    let f = |ui: &mut egui::Ui| { ui.spacing_mut().item_spacing = Vec2::new(28.0, 16.0); add(ui) };
    if n > 1 { ui.horizontal_top(f); } else { ui.vertical(f); }
}

/// V / E / D on its colour (0 won, 1 lost, 2 drawn, 3 = nobody's: you moved both sides).
fn result_badge(p: &egui::Painter, c: Pos2, kind: u8) {
    let (t, bg) = [(tl("V"), Color32::from_rgb(38, 82, 48)), (tl("D"), Color32::from_rgb(92, 36, 29)), (tl("E"), FACE), ("–", FACE)][kind as usize];
    p.rect_filled(Rect::from_center_size(c, Vec2::splat(28.0)), 5.0, bg);
    p.text(c, egui::Align2::CENTER_CENTER, t, f_semi(13.5), CREAM);
}

impl App {
    // ---------- pictures ----------

    pub(crate) fn art(&mut self, name: &str) -> (egui::TextureId, Vec2) {
        if let Some(t) = self.art.get(name) { return (t.id(), t.size_vec2()); }
        let img = image::load_from_memory(art::bytes(name)).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let t = self.ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), skin::SMOOTH);
        let out = (t.id(), t.size_vec2());
        self.art.insert(name.to_string(), t);
        out
    }

    /// A picture fitted in `r` (never cropped), turned by `rot` radians and scaled by `k`.
    pub(crate) fn pic_at(&mut self, p: &egui::Painter, name: &str, r: Rect, rot: f32, k: f32) {
        let (id, s) = self.art(name);
        let r = Rect::from_center_size(r.center(), s * (r.width() / s.x).min(r.height() / s.y) * k);
        if rot == 0.0 { p.image(id, r, UV, Color32::WHITE); return; }
        let mut m = egui::Mesh::with_texture(id);
        m.add_rect_with_uv(r, UV, Color32::WHITE);
        m.rotate(egui::emath::Rot2::from_angle(rot), r.center());
        p.add(egui::Shape::mesh(m));
    }
    pub(crate) fn pic(&mut self, p: &egui::Painter, name: &str, r: Rect) { self.pic_at(p, name, r, 0.0, 1.0) }

    /// An icon that hops a little when what it belongs to is under the mouse.
    pub(crate) fn icon(&mut self, p: &egui::Painter, name: &str, r: Rect, resp: &egui::Response) {
        let t = if motion::on() { p.ctx().animate_bool_with_time_and_easing(resp.id.with("hop"), resp.hovered(), 0.2, motion::ease_out_back) } else { 0.0 };
        self.pic_at(p, name, r.translate(Vec2::new(0.0, -2.0 * t)), -0.12 * t, 1.0 + 0.1 * t);
    }

    /// Gambi ("m-…") or the professor ("p-…"). A new pose comes with one gesture, and then it stays still.
    pub(crate) fn mascot(&mut self, p: &egui::Painter, name: &'static str, r: Rect) {
        let face = &mut self.face[name.starts_with('p') as usize]; // each on its own: both can be on the screen
        if face.0 != name { *face = (name, if face.0.is_empty() { -9.0 } else { self.time }); }
        let age = if motion::on() { (self.time - face.1) as f32 } else { 9.0 };
        let (mut dy, mut rot, mut k, mut fx) = (0.0, 0.0, 1.0, 1.0);
        if age < 0.6 {
            p.ctx().request_repaint();
            match &name[2..] {
                "feliz" | "festa" | "ideia" => dy = -0.13 * r.height() * ((age / 0.45).min(1.0) * std::f32::consts::PI).sin(),
                "surpresa" | "tonto" => rot = 0.07 * (age * 34.0).sin() * (1.0 - age / 0.6),
                _ => k = 0.93 + 0.07 * motion::ease_out_back(age / 0.3),
            }
            fx = 0.5 + 0.5 * motion::ease_out_back(age / 0.45);
        }
        let r = r.translate(Vec2::new(0.0, dy));
        self.pic_at(p, name, r, rot, k);
        if !art::bytes(&format!("{name}-fx")).is_empty() { self.pic_at(p, &format!("{name}-fx"), r, rot, fx); }
    }

    /// The mascot on the left, talking in a bubble.
    pub(crate) fn coach<R>(&mut self, ui: &mut egui::Ui, face: &'static str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let (r, _) = ui.allocate_exact_size(Vec2::splat(84.0), Sense::hover());
            self.mascot(&ui.painter().clone(), face, r);
            ui.vertical(|ui| bubble(ui, add)).inner
        }).inner
    }

    /// A position drawn small, only to look at.
    pub(crate) fn mini_board(&mut self, p: &egui::Painter, r: Rect, pos: &Chess, flipped: bool, last: Option<(Square, Square)>, marks: &[Mark]) {
        let cell = r.width() / 8.0;
        let at = |sq: Square| {
            let (f, k) = (u32::from(sq.file()) as f32, u32::from(sq.rank()) as f32);
            let (c, l) = if flipped { (7.0 - f, k) } else { (f, 7.0 - k) };
            Rect::from_min_size(r.min + Vec2::new(c, l) * cell, Vec2::splat(cell))
        };
        self.draw_board(p, r);
        if let Some((a, b)) = last { for q in [a, b] { p.rect_filled(at(q), 0.0, skin::highlight()); } }
        for k in marks { if let Mark::Square(q, c) = *k { p.rect_filled(at(q), 0.0, square_color(c)); } }
        for (sq, pc) in pos.board().clone() { p.image(self.piece(pc), at(sq), UV, Color32::WHITE); }
        for k in marks { if let Mark::Arrow(a, b, c) = *k { skin::draw_arrow(p, at(a).center(), at(b).center(), cell, arrow_color(c), skin::knight_jump(a, b)); } }
    }

    // ---------- the window ----------

    /// The whole window: side menu, then one screen.
    pub(crate) fn screens(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, BG);
        let side = Rect::from_min_size(full.min, Vec2::new(if full.width() < 1180.0 { 68.0 } else { 170.0 }, full.height()));
        let content = Rect::from_min_max(side.right_top(), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| self.side_menu(ui, side));
        let training = matches!(&self.mode, Mode::Puzzle(r) if r.lesson.is_some()) || matches!(self.mode, Mode::Drill(_));
        let page = |ui: &mut egui::Ui, max: f32, f: &mut dyn FnMut(&mut egui::Ui)| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let w = (content.width() - 72.0).min(max);
                    let pad = ((content.width() - w) / 2.0).floor();
                    let at = Rect::from_min_size(ui.max_rect().min + Vec2::new(pad, 30.0), Vec2::new(w, f32::INFINITY));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| { ui.set_width(w); f(ui) });
                    ui.add_space(30.0);
                });
            });
        };
        match self.tab {
            5 => page(ui, 1096.0, &mut |ui| self.home_page(ui)),
            9 => self.settings_page(ui, content),
            1 => self.analyse_screen(ui, content),
            4 if self.lesson.is_none() && !training => self.learn_page(ui, content),
            7 if matches!(self.mode, Mode::Opening(_)) => self.board_screen(ui, content),
            7 if self.ops.open.is_some() => self.opening_page(ui, content),
            7 => page(ui, 1240.0, &mut |ui| self.openings_page(ui)),
            6 if self.game.is_some() => self.game_screen(ui, content),
            6 => page(ui, 1240.0, &mut |ui| self.games_page(ui)),
            3 if !matches!(&self.mode, Mode::Puzzle(r) if r.lesson.is_none()) || self.pz_hub => page(ui, 1240.0, &mut |ui| self.puzzles_page(ui)),
            _ => self.board_screen(ui, content),
        }
        if self.tab_t.0 != self.tab {
            self.tab_t = (self.tab, self.time);
            self.menu = 0;
            self.request_hints();
        }
        self.toast_ui(ui, content);
        if self.time - self.hints_t0 < 0.35 { ui.ctx().request_repaint(); }
    }


    fn side_menu(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let wide = rect.width() > 100.0;
        p.rect_filled(rect, 0.0, RAIL);
        let mark = if wide { Rect::from_min_size(rect.min + Vec2::new(16.0, 15.0), Vec2::new(30.0, 34.0)) } else { Rect::from_min_size(rect.min + Vec2::new(17.0, 14.0), Vec2::new(34.0, 38.0)) };
        self.pic(&p, "mark", mark);
        if wide { p.text(Pos2::new(rect.left() + 54.0, rect.top() + 32.0), egui::Align2::LEFT_CENTER, "Gambito", f_brand(21.0), CREAM); }
        let daily_open = self.progress.daily.is_none_or(|d| d.0 != today()) as usize;
        let due = self.op_due_all().len();
        let mut go = None;
        let mut row = |app: &mut App, ui: &mut egui::Ui, y: f32, icon: &str, label: &str, target: u8, badge: usize| {
            let r = Rect::from_min_size(Pos2::new(rect.left() + 8.0, y), Vec2::new(rect.width() - 16.0, 44.0));
            let resp = named(ui.interact(r, egui::Id::unique(("menu", target)), Sense::click()), label);
            let selected = app.tab == target || target == 1 && app.tab == 2;
            if selected || resp.hovered() { p.rect_filled(r, 5.0, Color32::from_white_alpha(if selected { 23 } else { 13 })); }
            let x = if wide { r.left() + 22.0 } else { r.center().x };
            app.icon(&p, icon, Rect::from_center_size(Pos2::new(x, r.center().y), Vec2::splat(28.0)), &resp);
            if wide { p.text(Pos2::new(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, label, f_med(16.0), if selected || resp.hovered() { CREAM } else { TEXT2 }); }
            if badge > 0 && wide {
                let c = Pos2::new(r.right() - 18.0, r.center().y);
                p.rect_filled(Rect::from_center_size(c, Vec2::new(if badge > 9 { 26.0 } else { 20.0 }, 20.0)), 10.0, GOLD);
                p.text(c, egui::Align2::CENTER_CENTER, badge, f_semi(12.0), INK);
            } else if badge > 0 { p.circle_filled(r.right_top() + Vec2::new(-10.0, 9.0), 4.0, GOLD); }
            if (if wide { resp } else { resp.on_hover_text(label) }).clicked() { go = Some(target); }
        };
        let mut y = rect.top() + 60.0;
        for (icon, label, target, badge) in [("home", tl("Início"), 5, 0), ("play", tl("Jogar"), 0, 0), ("analyse", tl("Analisar"), 1, 0), ("", "", 0, 0),
            ("puzzles", tl("Exercícios"), 3, daily_open), ("l-openings", tl("Aberturas"), 7, due), ("learn", tl("Aprender"), 4, 0), ("games", tl("Jogos"), 6, 0)] {
            if icon.is_empty() {
                p.hline(rect.left() + 16.0..=rect.right() - 16.0, y + 6.0, Stroke::new(1.0, Color32::from_rgb(42, 40, 37)));
                y += 13.0;
                continue;
            }
            row(self, ui, y, icon, label, target, badge);
            y += 44.0;
        }
        row(self, ui, rect.bottom() - 80.0, "settings", tl("Definições"), 9, 0);
        if wide { p.text(Pos2::new(rect.left() + 16.0, rect.bottom() - 18.0), egui::Align2::LEFT_CENTER, format!("Gambito {}", update::VERSION), f_text(12.0), Color32::from_rgb(119, 115, 109)); }
        // a new version: the button that installs it (and its progress)
        let found = match self.upd() {
            Upd::Found(r) => Some((tr!("Atualizar para {}", r.version), None)),
            Upd::Getting(f) => Some((tr!("A descarregar… {}%", (f * 100.0).round()), Some(f))),
            Upd::Restarting => Some((tl("A reiniciar…").to_string(), Some(1.0))),
            _ => None,
        };
        if let Some((label, frac)) = found {
            let r = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.bottom() - 136.0), Vec2::new(rect.width() - 16.0, 44.0));
            let resp = named(ui.interact(r, egui::Id::unique("update_btn"), Sense::click()), &label);
            let q = raised(ui, &resp, r, true, 5.0);
            if let Some(f) = frac { p.rect_filled(Rect::from_min_size(q.min, Vec2::new(q.width() * f, q.height())), 5.0, GOLD_LO); }
            ico(&p, Ico::Download, if wide { Pos2::new(q.left() + 19.0, q.center().y) } else { q.center() }, 18.0, INK);
            if wide {
                let g = p.layout(label, f_semi(13.0), INK, q.width() - 42.0);
                p.galley(Pos2::new(q.left() + 36.0, q.center().y - g.size().y / 2.0), g, INK);
            }
            if resp.on_hover_text(tl("Descarrega a versão nova, fecha o Gambito e volta a abri-lo já atualizado.")).clicked() && frac.is_none() { self.start_update(); }
        }
        match go {
            Some(0) => { self.back_to_game(); self.tab = 0; }
            Some(t) => {
                // pressed again, the item goes back to the start of its section
                if t == 3 { self.pz_hub = true; }
                if t == 4 && self.tab == 4 { self.leave_lesson(); }
                // a lesson left open comes back, if its board was taken by something else meanwhile
                if t == 4 && self.tab != 4 && matches!(&self.mode, Mode::Free | Mode::Opening(_) | Mode::Puzzle(PuzzleRun { lesson: None, .. })) && let Some(l) = self.lesson { self.open_lesson(l); }
                if t == 1 { self.an_view = 0; }
                if t == 6 && self.tab == 6 { self.game = None; }
                if t == 7 && self.tab == 7 { self.leave_openings(); }
                self.tab = t;
            }
            None => {}
        }
    }

    /// The notice of `notify`: a pill at the top of the page for a few seconds (a click closes it).
    fn toast_ui(&mut self, ui: &mut egui::Ui, content: Rect) {
        const LIFE: f64 = 4.5;
        let Some((text, kind, t0)) = self.toast.clone() else { return };
        let age = self.time - t0;
        if age > LIFE { self.toast = None; return; }
        // still while it is only being read: frames for the way in and the way out
        let wait = if age < 0.3 || age > LIFE - 0.2 { 0.0 } else { LIFE - 0.2 - age };
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        let a = (age / 0.12).min(1.0).min((LIFE - age) / 0.18) as f32; // fade in 120 ms, out 180 ms (leaving is faster)
        let back = if motion::on() { motion::ease_out((age / 0.25) as f32) } else { 1.0 };
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast")));
        let g = p.layout(text, f_med(14.5), CREAM.gamma_multiply(a), 520.0);
        let size = g.size() + Vec2::new(62.0, 24.0);
        let cx = if self.board_on_screen() || self.tab == 3 { self.board_rect.center().x } else { content.center().x };
        let r = Rect::from_center_size(Pos2::new(cx, content.top() + 18.0 + size.y / 2.0 - (1.0 - back) * 24.0), size);
        p.rect_filled(r.translate(Vec2::new(0.0, 3.0)), 10.0, Color32::from_black_alpha((90.0 * a) as u8));
        p.rect_filled(r, 10.0, FACE.gamma_multiply(a));
        let (accent, icon) = match kind { 0 => (POS, Ico::CheckCircle), 1 => (NEG, Ico::Cross), 3 => (GOLD, Ico::Trophy), _ => (GOLD, Ico::Bolt) };
        p.rect_stroke(r, 10.0, Stroke::new(1.0, accent.gamma_multiply(0.6 * a)), egui::StrokeKind::Inside);
        ico(&p, icon, Pos2::new(r.left() + 25.0, r.center().y), if kind == 1 { 14.0 } else { 21.0 }, accent.gamma_multiply(a));
        p.galley(Pos2::new(r.left() + 45.0, r.center().y - g.size().y / 2.0), g, CREAM.gamma_multiply(a));
        if ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| r.contains(q))) { self.toast = None; }
    }

    // ---------- the board and its panel ----------

    /// Where the panel goes, and the room left for the board.
    pub(crate) fn split(content: Rect) -> (Rect, Rect) {
        let w = ((content.width() + 170.0) * 0.3).clamp(360.0, 440.0);
        let panel = Rect::from_min_max(Pos2::new(content.right() - 20.0 - w, content.top() + 20.0), content.max - Vec2::splat(20.0));
        (Rect::from_min_max(content.min + Vec2::new(24.0, 16.0), Pos2::new(panel.left() - 20.0, content.bottom() - 16.0)), panel)
    }

    fn board_screen(&mut self, ui: &mut egui::Ui, content: Rect) {
        let (area, panel) = Self::split(content);
        self.board_column(ui, area);
        match self.tab { 3 => self.puzzle_panel(ui, panel), 7 => self.run_panel(ui, panel), 4 => self.lesson_panel(ui, panel), _ => self.side_panel(ui, panel) }
    }

    /// The place of a board with nothing around it.
    pub(crate) fn lone_board(area: Rect) -> Rect {
        let side = ((area.width().min(area.height()) / 8.0).floor() * 8.0).max(240.0);
        let min = area.center() - Vec2::splat(side / 2.0);
        Rect::from_min_size(Pos2::new(min.x.round(), min.y.round()), Vec2::splat(side))
    }

    fn board_column(&mut self, ui: &mut egui::Ui, area: Rect) {
        if !matches!(self.tab, 0 | 2) {
            // puzzles, lessons and openings: only the board
            let board = Self::lone_board(area);
            ui.scope_builder(egui::UiBuilder::new().max_rect(board), |ui| self.board_ui(ui, board.width()));
            if let Mode::Puzzle(r) = &self.mode && r.done {
                ui.painter().rect_stroke(board, 4.0, Stroke::new(3.0, if r.failed { NEG } else { POS }), egui::StrokeKind::Outside);
            }
            return;
        }
        let (board, top_row, bottom_row) = self.board_group(ui, area);
        let (top, bottom) = if self.flipped { (Color::White, Color::Black) } else { (Color::Black, Color::White) };
        let shown = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        for (r, c, up) in [(top_row, top, true), (bottom_row, bottom, false)] {
            let (name, sub) = (self.player_name(c), self.player_sub(c, &shown, up));
            self.strip(ui, r, c, &name, &sub, shown.turn() == c && !shown.is_game_over());
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(board), |ui| self.board_ui(ui, board.width()));
        self.result_card(ui, board);
    }

    /// The evaluation bar and the places of the board and of the two players.
    fn board_group(&mut self, ui: &mut egui::Ui, area: Rect) -> (Rect, Rect, Rect) {
        const ROW: f32 = 48.0; // a player (40) and the gap to the board
        let side = (((area.height() - 2.0 * ROW).min(area.width() - 28.0) / 8.0).floor() * 8.0).max(240.0);
        let x = (area.left() + 28.0 + ((area.width() - 28.0 - side) / 2.0).max(0.0)).round();
        let y = (area.top() + ROW + ((area.height() - 2.0 * ROW - side) / 2.0).max(0.0)).round();
        let board = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(side));
        self.eval_bar(ui, Rect::from_min_size(Pos2::new(x - 28.0, y), Vec2::new(20.0, side)));
        (board, Rect::from_min_size(Pos2::new(x, y - ROW), Vec2::new(side, 40.0)), Rect::from_min_size(Pos2::new(x, board.bottom() + 8.0), Vec2::new(side, 40.0)))
    }

    fn strip(&self, ui: &egui::Ui, r: Rect, c: Color, name: &str, sub: &str, turn: bool) {
        let p = ui.painter();
        let av = Rect::from_min_size(r.min, Vec2::splat(40.0));
        p.rect_filled(av, 3.0, Color32::from_white_alpha(13));
        p.image(self.piece(shakmaty::Piece { color: c, role: Role::King }), av.shrink(3.0), UV, Color32::WHITE);
        // "Name (1500)": the rating in grey
        let (who, elo) = name.rsplit_once(" (").map_or((name, String::new()), |(n, e)| (n, format!("({e}")));
        let g = fit(ui, who.to_string(), f_med(14.5), CREAM, r.width() - 130.0);
        let (x, y) = (av.right() + 10.0, r.center().y - if sub.is_empty() { 0.0 } else { 9.0 });
        let w = g.size().x;
        p.galley(Pos2::new(x, y - g.size().y / 2.0), g, CREAM);
        p.text(Pos2::new(x + w + 6.0, y), egui::Align2::LEFT_CENTER, elo, f_text(14.0), MUTED);
        p.text(Pos2::new(x, r.center().y + 10.0), egui::Align2::LEFT_CENTER, sub, f_text(12.5), MUTED);
        if turn { p.circle_filled(Pos2::new(av.left() - 18.0, av.center().y), 3.5, POS); }
    }

    /// White's share of the bar, animated towards the latest evaluation; the number sits on the side that is better.
    fn eval_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let idx = self.view.unwrap_or(self.hist.len());
        let shown = self.pos_at(idx);
        let mate = shown.is_checkmate().then(|| shown.turn() == Color::Black); // who won
        let target = if self.tab == 1 { 50.0 } else if let Some(w) = mate { if w { 100.0 } else { 0.0 } } else { match self.review.as_ref().and_then(|r| r.series.get(idx)) {
            Some(w) => *w,
            None if self.eval_mate => if self.eval_cp > 0 { 100.0 } else { 0.0 },
            None => win_pct(self.eval_cp as f64) as f32,
        } };
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        self.eval_shown += (target - self.eval_shown) * (dt * 7.0).min(1.0);
        if motion::on() && (target - self.eval_shown).abs() > 0.15 { ui.ctx().request_repaint(); } else { self.eval_shown = target; }
        let p = ui.painter();
        p.rect_filled(rect, 4.0, FACE);
        let wr = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - rect.height() * self.eval_shown / 100.0), rect.max);
        let top = if wr.height() > rect.height() - 4.0 { 4 } else { 0 };
        p.rect_filled(wr, egui::CornerRadius { nw: top, ne: top, sw: 4, se: 4 }, IVORY);
        let txt = if self.tab == 1 { "0.0".into() } else if let Some(w) = mate { if w { "1-0" } else { "0-1" }.to_string() }
            else if self.eval_mate && self.review.is_none() { format!("M{}", self.hints.first().map_or(0, |h| h.ev.trim_start_matches(['+', '-', '#']).parse::<i32>().unwrap_or(0))) }
            else { format!("{:.1}", (cp_of_win(target) / 100.0).abs().min(99.0)) };
        if target >= 50.0 { p.text(rect.center_bottom() - Vec2::new(0.0, 5.0), egui::Align2::CENTER_BOTTOM, txt, f_med(10.0), Color32::from_rgb(40, 37, 32)); }
        else { p.text(rect.center_top() + Vec2::new(0.0, 5.0), egui::Align2::CENTER_TOP, txt, f_med(10.0), CREAM); }
    }

    /// End of the game: a card over the board with the result and what to do next.
    fn result_card(&mut self, ui: &mut egui::Ui, board: Rect) {
        let Some((title, line, kind, t0)) = self.result.clone() else { return };
        if !(self.pos.is_game_over() || self.resigned) || self.view.is_some() { return; }
        // it waits for the mate to be seen: the piece lands, the king falls, and then the card
        let t0 = t0 + if !motion::on() { 0.0 } else if self.pos.is_checkmate() { 1.25 } else { 0.35 };
        if self.time < t0 { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((t0 - self.time).max(0.01))); return; }
        let face = ["m-festa", "m-calmo", "m-normal"][kind as usize];
        let pick = self.over_card(ui, board, t0, face, kind == 0, (&title, &line, ""), (tl("Ver a análise"), tl("Novo jogo")));
        match pick {
            Some(0) => { self.panel_tab = 2; self.result = None; }
            Some(1) => { self.result = None; self.menu = 1; }
            Some(_) => self.result = None,
            None => {}
        }
    }

    /// The card that closes a game: the mascot, what happened (title, line, big score) and two buttons. Returns the
    /// button pressed (2 = closed).
    pub(crate) fn over_card(&mut self, ui: &mut egui::Ui, board: Rect, t0: f64, face: &'static str, party: bool, (title, line, big): (&str, &str, &str), (main, other): (&str, &str)) -> Option<u8> {
        let t = if motion::on() { motion::ease_out(((self.time - t0) / 0.26) as f32) } else { 1.0 };
        if self.time - t0 < 0.3 { ui.ctx().request_repaint(); }
        ui.scope(|ui| {
            ui.set_opacity(t);
            let p = ui.painter().clone();
            p.rect_filled(board, skin::corner(board), Color32::from_black_alpha(140));
            if party && self.time - t0 < 2.5 { motion::confetti(&p, board, (self.time - t0) as f32, &[GOLD, CREAM, POS]); ui.ctx().request_repaint(); }
            let w = (board.width() * 0.7).min(320.0);
            let g = p.layout(line.to_string(), f_text(14.0), TEXT2, w - 44.0);
            let h = 214.0 + g.size().y + if big.is_empty() { 0.0 } else { 46.0 } + if other.is_empty() { 0.0 } else { 48.0 };
            let card = Rect::from_center_size(board.center() + Vec2::new(0.0, (1.0 - t) * 16.0), Vec2::new(w, h));
            p.rect_filled(card.translate(Vec2::new(0.0, 6.0)), 10.0, Color32::from_black_alpha(100));
            p.rect_filled(card, 10.0, PANEL);
            p.rect_stroke(card, 10.0, Stroke::new(1.0, if party { GOLD_LINE } else { LINE2 }), egui::StrokeKind::Inside);
            self.mascot(&p, face, Rect::from_center_size(Pos2::new(card.center().x, card.top() + 62.0), Vec2::splat(96.0)));
            let mut y = card.top() + 128.0;
            p.text(Pos2::new(card.center().x, y), egui::Align2::CENTER_CENTER, title, f_semi(20.0), CREAM);
            y += 18.0;
            if !big.is_empty() { p.text(Pos2::new(card.center().x, y + 20.0), egui::Align2::CENTER_CENTER, big, f_semi(36.0), GOLD); y += 46.0; }
            p.galley(Pos2::new(card.center().x - g.size().x / 2.0, y), g, TEXT2);
            let x = Rect::from_center_size(card.right_top() + Vec2::new(-22.0, 22.0), Vec2::splat(28.0));
            let xr = named(ui.interact(x, egui::Id::unique("over_x"), Sense::click()), tl("Fechar"));
            ico(&p, Ico::Cross, x.center(), 13.0, if xr.hovered() { CREAM } else { MUTED });
            let mut pick = xr.clicked().then_some(2);
            let b = Rect::from_min_max(Pos2::new(card.left() + 20.0, card.bottom() - if other.is_empty() { 60.0 } else { 108.0 }), card.max - Vec2::splat(16.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(b), |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                if gold_btn(ui, main, None, Vec2::new(w - 40.0, 42.0)) { pick = Some(0); }
                if !other.is_empty() && dark_btn(ui, other, None, Vec2::new(w - 40.0, 38.0), false) { pick = Some(1); }
            });
            pick
        }).inner
    }

    /// The frame every panel shares: a dark head with an icon and a title, and the way back. Returns (back, the rest).
    pub(crate) fn panel_head(&mut self, ui: &mut egui::Ui, rect: Rect, icon: &str, title: &str, back: bool) -> (bool, Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 5.0, PANEL);
        let head = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 48.0));
        p.rect_filled(head, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, HEAD);
        let g = fit(ui, title.to_string(), f_semi(17.0), CREAM, head.width() - 140.0);
        let x = head.center().x - (g.size().x + 34.0) / 2.0;
        self.pic(&p, icon, Rect::from_center_size(Pos2::new(x + 13.0, head.center().y), Vec2::splat(26.0)));
        p.galley(Pos2::new(x + 34.0, head.center().y - g.size().y / 2.0), g, CREAM);
        let mut out = false;
        if back {
            let r = Rect::from_min_size(head.min, Vec2::new(44.0, 48.0));
            let resp = named(ui.interact(r, egui::Id::unique("panel_back"), Sense::click()), tl("Voltar"));
            ico(&p, Ico::ChevL, r.center(), 18.0, if resp.hovered() { CREAM } else { MUTED });
            out = resp.clicked();
        }
        (out, Rect::from_min_max(head.left_bottom(), rect.max))
    }

    /// The scrolling part of a panel, and the dark foot below it (`foot_h` 0 = none), where its buttons are.
    pub(crate) fn panel_parts(&mut self, ui: &mut egui::Ui, rest: Rect, salt: impl std::hash::Hash + std::fmt::Debug, foot_h: f32, body: &mut dyn FnMut(&mut Self, &mut egui::Ui), foot: &mut dyn FnMut(&mut Self, &mut egui::Ui)) {
        let cut = rest.bottom() - foot_h;
        if foot_h > 0.0 {
            let f = Rect::from_min_max(Pos2::new(rest.left(), cut), rest.max);
            ui.painter().rect_filled(f, egui::CornerRadius { nw: 0, ne: 0, sw: 5, se: 5 }, HEAD);
            ui.scope_builder(egui::UiBuilder::new().max_rect(f.shrink(12.0)), |ui| { ui.spacing_mut().item_spacing = Vec2::splat(8.0); foot(self, ui) });
        }
        let b = Rect::from_min_max(rest.min, Pos2::new(rest.right(), cut));
        ui.scope_builder(egui::UiBuilder::new().max_rect(b), |ui| {
            ui.set_clip_rect(b);
            egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 14, top: 14, bottom: 16 }).show(ui, |ui| { ui.set_width(ui.available_width()); body(self, ui) });
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let (icon, title) = match &self.loaded {
            _ if self.main.is_some() || self.loaded.is_some() || self.review.is_some() => ("analyse", tl("Análise da partida").to_string()),
            _ if self.both => ("analyse", tl("Análise livre").into()),
            _ => ("play", self.versus()),
        };
        let (_, rest) = self.panel_head(ui, rect, icon, &title, false);
        let p = ui.painter().clone();
        if let Some((kind, i, n)) = self.game_pos() { // one of a list: the one before and the next
            for (k, x, to) in [(Ico::ChevL, rect.left() + 22.0, i.checked_sub(1)), (Ico::ChevR, rect.right() - 22.0, (i + 1 < n).then_some(i + 1))] {
                let Some(to) = to else { continue };
                let r = Rect::from_center_size(Pos2::new(x, rect.top() + 24.0), Vec2::splat(40.0));
                let tip = if to < i { tl("Partida anterior") } else { tl("Partida seguinte") };
                let resp = named(ui.interact(r, egui::Id::unique(("gnav", to < i)), Sense::click()), tip);
                ico(&p, k, r.center(), 16.0, if resp.hovered() { CREAM } else { MUTED });
                if resp.on_hover_text(format!("{tip} ({} / {n})", to + 1)).clicked() { self.open_game(kind, to); }
            }
        }
        // tabs: the open one has the colour of the panel
        let w = rest.width() / 3.0;
        p.rect_filled(Rect::from_min_size(rest.min, Vec2::new(rest.width(), 54.0)), 0.0, HEAD);
        for (k, (icon, name)) in [(Ico::List, tl("Lances")), (Ico::Bulb, tl("Sugestões")), (Ico::Bars, tl("Análise"))].into_iter().enumerate() {
            let r = Rect::from_min_size(rest.min + Vec2::new(k as f32 * w, 0.0), Vec2::new(w, 54.0));
            let resp = named(ui.interact(r, egui::Id::unique(("ptab", k)), Sense::click()), name);
            let on = self.panel_tab == k as u8;
            if on { p.rect_filled(r, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, PANEL); }
            let col = if on || resp.hovered() { CREAM } else { Color32::from_rgb(150, 148, 145) };
            ico(&p, icon, r.center() - Vec2::new(0.0, 9.0), 20.0, if on { GOLD } else { col });
            p.text(r.center() + Vec2::new(0.0, 12.0), egui::Align2::CENTER_CENTER, name, f_med(12.5), col);
            if resp.clicked() { self.panel_tab = k as u8; }
        }
        let rest = Rect::from_min_max(rest.min + Vec2::new(0.0, 54.0), rest.max);
        let tab = self.panel_tab;
        self.panel_parts(ui, rest, ("panel", tab), 118.0, &mut |s, ui| match tab { 0 => s.tab_moves(ui), 1 => s.tab_hints(ui), _ => s.tab_analysis(ui) }, &mut |s, ui| s.panel_foot(ui));
    }

    /// The way through the game, and what can be done with it.
    fn panel_foot(&mut self, ui: &mut egui::Ui) {
        let cur = self.view.unwrap_or(self.hist.len());
        let bw = (ui.available_width() - 32.0) / 5.0;
        ui.horizontal(|ui| {
            for (k, (icon, tip)) in [(Ico::SkipPrev, tl("Início da partida (Home)")), (Ico::ChevL, tl("Lance anterior (←)")), (if self.playing { Ico::Pause } else { Ico::Play }, tl("Reproduzir")),
                (Ico::ChevR, tl("Lance seguinte (→)")), (Ico::SkipNext, tl("Fim da partida (End)"))].into_iter().enumerate() {
                if !icon_btn(ui, icon, Vec2::new(bw, 44.0), false, true, tip) { continue; }
                let play = k == 2 && !self.playing;
                self.playing = false;
                match k {
                    0 => self.goto(0),
                    1 => self.goto(cur.saturating_sub(1)),
                    2 => if play { if cur >= self.hist.len() { self.goto(0) } self.playing = true; self.play_t = self.time; },
                    3 => self.goto(cur + 1),
                    _ => self.goto(usize::MAX),
                }
            }
        });
        let live = matches!(self.mode, Mode::Free) && !self.both && !self.finished();
        let mut anchor = [Pos2::ZERO; 2];
        ui.horizontal(|ui| {
            anchor[0] = ui.cursor().left_top();
            if dark_btn(ui, tl("Novo jogo"), Some(Ico::Restart), Vec2::new(ui.available_width() - 4.0 * 48.0, 40.0), false) { self.menu = if self.menu == 1 { 0 } else { 1 }; self.menu_t = self.time; }
            let b = Vec2::splat(40.0);
            if icon_btn(ui, Ico::Flip, b, false, true, tl("Virar o tabuleiro (F)")) { self.flipped = !self.flipped; }
            if icon_btn(ui, Ico::Undo, b, false, !self.hist.is_empty() && (self.main.is_some() || self.loaded.is_none() && self.review.is_none()), tl("Desfazer")) { self.undo(); }
            if icon_btn(ui, Ico::Flag, b, false, live && self.hist.len() >= 2, tl("Desistir")) { self.resign(); }
            anchor[1] = ui.cursor().left_top() + Vec2::new(40.0, 0.0);
            if icon_btn(ui, Ico::Dots, b, self.menu == 2, true, tl("Mais opções")) { self.menu = if self.menu == 2 { 0 } else { 2 }; self.menu_t = self.time; }
        });
        if self.menu > 0 { self.board_menu(ui, anchor[self.menu as usize - 1] - Vec2::new(0.0, 8.0)); }
    }

    /// The two menus of the panel's foot: 1 a new game, 2 the rest.
    fn board_menu(&mut self, ui: &mut egui::Ui, at: Pos2) {
        let item = |ui: &mut egui::Ui, icon: Ico, label: &str, on: bool| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
            if resp.hovered() { ui.painter().rect_filled(r, 5.0, FACE); }
            ico(ui.painter(), icon, Pos2::new(r.left() + 19.0, r.center().y), 18.0, if on { GOLD } else { TEXT2 });
            ui.painter().text(Pos2::new(r.left() + 38.0, r.center().y), egui::Align2::LEFT_CENTER, label, f_text(14.0), CREAM);
            if on { ico(ui.painter(), Ico::CheckCircle, Pos2::new(r.right() - 16.0, r.center().y), 16.0, GOLD); }
            named(resp, label).clicked()
        };
        let kind = self.menu;
        let editing = self.import.as_ref().is_some_and(|i| i.edit);
        let (mut pick, mut foe) = (None, None);
        let area = egui::Area::new(egui::Id::unique("board_menu")).fixed_pos(at).pivot(if kind == 1 { egui::Align2::LEFT_BOTTOM } else { egui::Align2::RIGHT_BOTTOM }).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE2)).corner_radius(10.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_width(if kind == 1 { 290.0 } else { 250.0 });
                ui.spacing_mut().item_spacing.y = 0.0;
                if kind == 1 {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(med(tl("Contra quem"), 13.0).color(MUTED));
                            if self.human { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text(tl("Humano em fase inicial"), 12.5, GOLD))); }
                        });
                        ui.add_space(6.0);
                        foe = segmented(ui, "foe", ui.available_width(), &[tl("Humano"), &self.engines[self.opp].name], !self.human as usize);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(text("Elo", 13.0, MUTED));
                            let max = self.opp_max();
                            let w = ui.available_width() - 48.0;
                            if gold_slider(ui, &mut self.elo, 1000..=max, 50.0, w).changed() { i18n::save_setting("elo", self.elo.into()); }
                            ui.label(med(self.elo.to_string(), 14.5).color(GOLD));
                        });
                    });
                    ui.separator();
                    ui.add_space(4.0);
                    for (k, (icon, label)) in [(Ico::King, tl("Jogar de brancas")), (Ico::King, tl("Jogar de pretas")), (Ico::Users, tl("Os dois lados"))].into_iter().enumerate() { if item(ui, icon, label, false) { pick = Some(k as u8); } }
                    return;
                }
                if item(ui, Ico::Users, tl("Jogar os dois lados"), self.both) { pick = Some(4); }
                if item(ui, Ico::Turn, tl("Trocar a vez"), false) { pick = Some(5); }
                if item(ui, Ico::Pencil, if editing { tl("Fechar editor") } else { tl("Editar tabuleiro") }, editing) { pick = Some(6); }
                if item(ui, Ico::Image, tl("Importar imagem"), false) { pick = Some(7); }
                if item(ui, Ico::Copy, tl("Copiar PGN"), false) { pick = Some(8); }
                if item(ui, Ico::Copy, tl("Copiar FEN"), false) { pick = Some(9); }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    egui::Frame::new().fill(FACE).corner_radius(5.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| ui.label(text("Ctrl V", 11.5, TEXT2)));
                    ui.label(text(tl("cola um print ou um PGN"), 12.5, MUTED));
                });
                ui.add_space(4.0);
            });
        });
        let outside = self.time > self.menu_t && ui.input(|i| i.pointer.any_click()) && !area.response.contains_pointer();
        if pick.is_some() || outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.menu = 0; }
        if let Some(k) = foe { self.set_human(k == 0); }
        match pick {
            Some(k @ 0..=2) => { self.both = k == 2; self.new_game(if k == 1 { Color::Black } else { Color::White }); self.both = k == 2; self.panel_tab = 0; }
            Some(4) => { self.both = !self.both; self.thinking = false; self.after_move(); }
            Some(5) => self.swap_turn(),
            Some(6) => if editing { self.import = None; self.brush = None; } else { self.start_edit(); self.panel_tab = 0; },
            Some(7) => self.pick_file(),
            Some(8) => if !self.mvs.is_empty() { ui.ctx().copy_text(self.export_pgn()); self.notify(0, tl("PGN copiado para a área de transferência.")); },
            Some(_) => { ui.ctx().copy_text(fen_of(self.pos_at(self.view.unwrap_or(self.hist.len())))); self.notify(0, tl("FEN copiado para a área de transferência.")); }
            None => {}
        }
    }

    fn pick_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter(tl("Imagem ou PGN"), &["png", "jpg", "jpeg", "webp", "pgn", "txt"]).pick_file() { self.open_file(&p); self.panel_tab = 0; }
    }

    /// Whose turn it is, switched on the position on the board (kept if it stays legal).
    fn swap_turn(&mut self) {
        let mut setup = self.pos_at(self.view.unwrap_or(self.hist.len())).to_setup(EnPassantMode::Legal);
        setup.turn = !setup.turn;
        setup.ep_square = None;
        match Chess::from_setup(setup, CastlingMode::Standard) {
            Ok(p) => {
                self.leave_training();
                self.pos = p;
                self.reset_history();
                self.loaded = None;
                self.last = None;
                self.sel = None;
                if !self.both { self.me = self.pos.turn(); }
                self.msg = if self.pos.turn() == Color::White { tl("Agora jogam as brancas.") } else { tl("Agora jogam as pretas.") }.into();
                self.after_move();
            }
            Err(_) => self.msg = tl("Não dá para trocar a vez: o rei de quem acabou de jogar ficaria em xeque.").into(),
        }
    }

    // ---------- Lances ----------

    fn tab_moves(&mut self, ui: &mut egui::Ui) {
        let idx = self.view.unwrap_or(self.hist.len());
        if self.import.is_some() { self.import_card(ui); }
        // what the last move did
        let (class, title, why, best) = if idx > 0 {
            let (san, why, _) = explain(self.pos_at(idx - 1), &self.mvs[idx - 1]);
            let q = self.quality.get(idx - 1).and_then(|x| x.as_ref());
            (q.map(|q| q.0), q.map_or(san.clone(), |q| format!("{san}  {}", q.0.label())), why, q.and_then(|q| q.1.clone()))
        } else if self.loaded.is_some() || self.pos.is_game_over() { (None, tl("Partida pronta.").into(), tl("Usa as setas ← → para percorrer a partida e vê a Análise.").into(), None) }
        else { (None, tl("Joga um lance.").into(), tl("Eu digo o que ele faz e qual era o melhor.").into(), None) };
        let face = class.map_or("m-normal", |c| match c as u8 { 0 | 1 => "m-festa", 2 => "m-feliz", 6 => "m-pensa", 7 => "m-surpresa", 8 => "m-tonto", _ => "m-normal" });
        self.coach(ui, face, |ui| {
            bubble_title(ui, class, &title);
            ui.add(egui::Label::new(egui::RichText::new(why).size(14.5)).wrap());
            if let Some(b) = best { bubble_tag(ui, &tr!("Melhor era {}.", b)); }
        });
        ui.add_space(10.0);
        if self.reviewing { self.review_bar(ui); ui.add_space(8.0); }
        if !self.msg.is_empty() { ui.add(egui::Label::new(text(&self.msg, 13.5, AMBER)).wrap()); ui.add_space(6.0); }
        // a line of one's own in a game under review: how to get back to what was played
        if let Some(at) = self.main.as_ref().map(|m| m.0) {
            egui::Frame::new().fill(CARD).corner_radius(5.0).inner_margin(egui::Margin { left: 12, right: 8, top: 8, bottom: 10 }).show(ui, |ui| ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.label(med(tl("Estás a experimentar outros lances."), 13.5).color(TEXT2));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if dark_btn(ui, tl("Voltar à partida"), None, Vec2::new(124.0, 32.0), false) { self.back_to_main(at); });
            }));
            ui.add_space(8.0);
        }
        if let Some((eco, name)) = self.opening(idx) {
            let t = format!("{name} ({eco})");
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            ico(ui.painter(), Ico::Book, Pos2::new(r.left() + 10.0, r.center().y), 17.0, Color32::from_rgb(195, 154, 107));
            let g = fit(ui, t, f_med(13.0), TEXT2, r.width() - 28.0);
            ui.painter().galley(Pos2::new(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, TEXT2);
        }
        if self.hist.is_empty() { return; }
        ui.add_space(4.0);
        let idx = self.view.unwrap_or(self.hist.len()); // the button above may have changed it
        let mut jump = None;
        let moved = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(egui::Id::unique("moves_at"), usize::MAX), idx)) != idx;
        let first = self.pos_at(0).fullmoves().get() as usize;
        let black = (self.pos_at(0).turn() == Color::Black) as usize; // the game starts with a black move
        for row in 0..(self.hist.len() + black).div_ceil(2) {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0 - ui.spacing().item_spacing.y), Sense::hover());
            let r = r.expand2(Vec2::new(0.0, ui.spacing().item_spacing.y / 2.0));
            let mine = row * 2..row * 2 + 2;
            if moved && idx > 0 && mine.contains(&(idx - 1 + black)) { ui.scroll_to_rect(r, None); }
            if !ui.is_rect_visible(r) { continue; }
            let p = ui.painter().clone();
            if row % 2 == 1 { p.rect_filled(r, 3.0, ROW_ALT); }
            p.text(Pos2::new(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, format!("{}.", first + row), f_med(14.0), MUTED);
            let cw = (r.width() - 42.0) / 2.0;
            for (k, i) in mine.enumerate() {
                let Some(i) = i.checked_sub(black).filter(|i| *i < self.hist.len()) else { continue };
                let c = Rect::from_min_size(Pos2::new(r.left() + 42.0 + k as f32 * cw, r.top()), Vec2::new(cw, r.height()));
                let resp = ui.interact(c, egui::Id::unique(("mv", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                // only what deserves a second look has a colour
                let q = self.quality.get(i).and_then(|x| x.as_ref()).map(|x| x.0).filter(|c| matches!(*c as u8, 0 | 1 | 6..));
                let mut x = c.left() + 8.0;
                let g = p.layout_no_wrap(self.hist[i].1.clone(), f_semi(14.5), q.map_or(CREAM, Class::color));
                let chip = Rect::from_min_size(Pos2::new(c.left() + 2.0, c.center().y - 13.0), Vec2::new(g.size().x + 12.0 + if q.is_some() { 22.0 } else { 0.0 }, 26.0));
                if idx == i + 1 { p.rect_filled(chip, 5.0, LINE2); p.hline(chip.left() + 3.0..=chip.right() - 3.0, chip.bottom() - 1.0, Stroke::new(2.0, GOLD)); } else if resp.hovered() { p.rect_filled(chip, 5.0, FACE); }
                if let Some(q) = q { draw_icon(&p, Pos2::new(x + 8.0, c.center().y), 8.0, q); x += 22.0; }
                p.galley(Pos2::new(x, c.center().y - g.size().y / 2.0), g, CREAM);
                if resp.clicked() { jump = Some(i + 1); }
            }
        }
        if let Some(j) = jump { self.playing = false; self.goto(j); }
    }

    /// Board editor, or the correction of a screenshot just read.
    fn import_card(&mut self, ui: &mut egui::Ui) {
        let (mut changed, mut done) = (false, false);
        let editing = self.import.as_ref().is_some_and(|i| i.edit);
        card(ui, |ui| {
            ui.label(semi(if editing { tl("Editor") } else { tl("Corrigir posição") }, 16.0));
            if let Some(i) = &mut self.import {
                if !i.edit { changed |= ui.checkbox(&mut i.white_top, tl("Brancas estão em cima no print")).changed(); }
                ui.horizontal(|ui| {
                    ui.label(tl("Vez de:"));
                    changed |= ui.radio_value(&mut i.white_to_move, true, tl("Brancas")).changed();
                    changed |= ui.radio_value(&mut i.white_to_move, false, tl("Pretas")).changed();
                });
            }
            ui.add(egui::Label::new(text(tl("Escolhe uma peça (ou a borracha) e clica nas casas do tabuleiro."), 12.5, MUTED)).wrap());
            let mut brush = self.brush;
            let s = ((ui.available_width() - 20.0) / 6.0).min(50.0);
            for color in [Color::White, Color::Black] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for role in [Role::King, Role::Queen, Role::Rook, Role::Bishop, Role::Knight, Role::Pawn] {
                        let pc = shakmaty::Piece { color, role };
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(s), Sense::click());
                        let on = brush == Some(Some(pc));
                        self.piece_tile(ui.painter(), r.shrink(2.0), pc);
                        if on || resp.hovered() { ui.painter().rect_stroke(r.shrink(2.0), 5.0, Stroke::new(if on { 2.5 } else { 1.0 }, if on { GOLD } else { CREAM }), egui::StrokeKind::Outside); }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { brush = if on { None } else { Some(Some(pc)) }; }
                    }
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let on = brush == Some(None);
                if dark_btn(ui, tl("Borracha"), None, Vec2::new(90.0, 34.0), on) { brush = if on { None } else { Some(None) }; }
                if dark_btn(ui, tl("Concluir"), None, Vec2::new(90.0, 34.0), false) { done = true; }
                if !editing && ui.button(tl("Aprender estas peças")).on_hover_text(tl("Guarda o aspeto das peças deste print (já corrigido) para ler melhor os próximos.")).clicked() { self.learn_import(); }
            });
            self.brush = brush;
            if editing {
                // the FEN of the position: copy it, or type another and press Enter
                ui.add_space(8.0);
                let cur = fen_of(self.pos_at(self.view.unwrap_or(self.hist.len())));
                if !self.fen_editing { self.fen_text = cur; }
                let r = ui.add(egui::TextEdit::singleline(&mut self.fen_text).desired_width(f32::INFINITY).font(f_text(13.0)).hint_text("FEN"));
                self.fen_editing = r.has_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { let f = self.fen_text.clone(); self.load_fen(&f); }
            }
        });
        if changed { self.apply_import(tl("Posição atualizada.")); }
        if done { self.import = None; self.brush = None; }
    }

    // ---------- Sugestões ----------

    fn tab_hints(&mut self, ui: &mut egui::Ui) {
        if !self.hints_on {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(med(tl("Mostrar sugestões"), 14.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if toggle(ui, &mut self.hints_on) { i18n::save_setting("hints_on", serde_json::json!(self.hints_on)); self.request_hints(); });
                });
            });
            return;
        }
        if matches!(self.mode, Mode::Free) {
            let w = ui.available_width();
            if let Some(k) = segmented(ui, "hintby", w, &[tl("Engine"), tl("Pessoas")], self.people as usize) { self.set_people(k == 1); }
            ui.add_space(10.0);
        }
        if self.by_people() { return self.tab_people(ui); }
        if let Some(h) = self.hints.first().cloned() {
            egui::Frame::new().fill(HEAD).stroke(Stroke::new(1.0, GOLD_LINE)).corner_radius(10.0).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(text(tl("Melhor jogada"), 13.0, MUTED));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                    self.piece_tile(ui.painter(), r, shakmaty::Piece { color: h.color, role: h.role });
                    ui.label(semi(&h.san, 26.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| eval_pill(ui, &h.ev, h.white_cp >= 0, 18.0));
                });
            });
        } else { card(ui, |ui| { ui.label(text(if self.waiting_hint { tl("A analisar…") } else { tl("Sem sugestões para esta posição.") }, 14.0, MUTED)); }); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(med(tl("Elo das sugestões"), 14.5));
            let depth = match (self.hint_depth(), self.hint_at) { (0, 0) => tl("profundidade máxima").to_string(), (0, at) => tr!("profundidade {}", at), (d, _) => tr!("profundidade {}", d) };
            ui.label(text(depth, 12.5, MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(med(self.hint_elo.to_string(), 14.5).color(GOLD)));
        });
        let w = ui.available_width() - 4.0;
        if gold_slider(ui, &mut self.hint_elo, 1000..=2600, 50.0, w).changed() { i18n::save_setting("hint_elo", serde_json::json!(self.hint_elo)); self.request_hints(); }
        ui.add_space(8.0);
        let mut toggled = None;
        for (i, h) in self.hints.iter().enumerate() {
            egui::Frame::new().fill(CARD).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                let p = ui.painter().clone();
                p.circle_filled(Pos2::new(r.left() + 10.0, r.center().y), 10.0, BLUE);
                p.text(Pos2::new(r.left() + 10.0, r.center().y), egui::Align2::CENTER_CENTER, (i + 1).to_string(), f_semi(11.5), CREAM);
                ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min + Vec2::new(28.0, 1.0), r.max - Vec2::new(26.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    eval_pill(ui, &h.ev, h.white_cp >= 0, 13.0);
                    ui.add(egui::Label::new(text(&h.line, 14.0, TEXT2)).truncate().selectable(false));
                });
                ico(&p, if self.expanded[i] { Ico::ChevD } else { Ico::ChevR }, Pos2::new(r.right() - 8.0, r.center().y), 16.0, if resp.hovered() { CREAM } else { MUTED });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { toggled = Some(i); }
                if self.expanded[i] {
                    ui.add_space(4.0);
                    egui::Frame::new().fill(Color32::from_rgba_unmultiplied(129, 182, 76, 26)).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(text(&h.text, 13.5, Color32::from_rgb(217, 230, 214))).wrap());
                    });
                }
            });
            ui.add_space(6.0);
        }
        if let Some(i) = toggled { self.expanded[i] = !self.expanded[i]; }
    }

    /// What people of a rating play here, how many of them, and what each move is worth.
    fn tab_people(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(med(tl("Pessoas com este Elo"), 14.5));
            ui.label(text(tl("escala do Lichess"), 12.5, MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(med(self.people_elo.to_string(), 14.5).color(GOLD)));
        });
        let w = ui.available_width() - 4.0;
        if gold_slider(ui, &mut self.people_elo, 1000..=human::MAX, 50.0, w).changed() { i18n::save_setting("people_elo", self.people_elo.into()); self.request_hints(); }
        ui.add_space(8.0);
        let Some(crowd) = self.crowd.as_ref().filter(|_| !self.hints.is_empty()) else {
            return card(ui, |ui| { ui.label(text(if self.waiting_hint { tl("A ver o que jogam as pessoas…") } else { tl("Sem sugestões para esta posição.") }, 14.0, MUTED)); });
        };
        let pct = |p: f32| if p < 0.01 { "<1%".to_string() } else { format!("{:.0}%", p * 100.0) };
        let mut toggled = None;
        for (i, h) in self.hints.iter().enumerate() {
            let Some((share, class)) = h.played else { continue };
            egui::Frame::new().fill(CARD).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                let (p, y) = (ui.painter().clone(), r.top() + 14.0);
                p.circle_filled(Pos2::new(r.left() + 10.0, y), 10.0, BLUE);
                p.text(Pos2::new(r.left() + 10.0, y), egui::Align2::CENTER_CENTER, (i + 1).to_string(), f_semi(11.5), CREAM);
                p.image(self.piece(shakmaty::Piece { color: h.color, role: h.role }), Rect::from_center_size(Pos2::new(r.left() + 42.0, y), Vec2::splat(28.0)), UV, Color32::WHITE);
                let san = p.text(Pos2::new(r.left() + 62.0, y), egui::Align2::LEFT_CENTER, &h.san, f_semi(16.0), CREAM);
                draw_icon(&p, Pos2::new(san.right() + 18.0, y), 8.5, class);
                p.text(Pos2::new(san.right() + 32.0, y), egui::Align2::LEFT_CENTER, class.label(), f_med(13.0), class.color());
                p.text(Pos2::new(r.right() - 22.0, y), egui::Align2::RIGHT_CENTER, pct(share), f_semi(17.0), CREAM);
                ico(&p, if self.expanded[i] { Ico::ChevD } else { Ico::ChevR }, Pos2::new(r.right() - 8.0, y), 16.0, if resp.hovered() { CREAM } else { MUTED });
                let bar = Rect::from_min_size(Pos2::new(r.left(), r.bottom() - 5.0), Vec2::new(r.width(), 5.0));
                p.rect_filled(bar, 2.5, LINE2);
                p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * share, 5.0)), 2.5, BLUE);
                if named(resp, &format!("{}, {}, {}", h.san, class.label(), pct(share))).clicked() { toggled = Some(i); }
                if self.expanded[i] {
                    ui.add_space(4.0);
                    let (bg, fg) = if class >= Class::Inaccuracy { (Color32::from_rgba_unmultiplied(230, 143, 42, 31), Color32::from_rgb(240, 220, 196)) } else { (Color32::from_rgba_unmultiplied(129, 182, 76, 26), Color32::from_rgb(217, 230, 214)) };
                    egui::Frame::new().fill(bg).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(text(&h.text, 13.5, fg)).wrap());
                    });
                }
            });
            ui.add_space(6.0);
        }
        if crowd.rest > 0 { ui.label(text(tr!("Outras {} jogadas: {}", crowd.rest, pct(crowd.rest_p)), 12.5, MUTED)); ui.add_space(6.0); }
        let theory = self.hints[0].played.is_some_and(|h| h.1 == Class::Book); // in the opening the best move is a matter of taste
        if !theory { egui::Frame::new().fill(HEAD).stroke(Stroke::new(1.0, GOLD_LINE)).corner_radius(10.0).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let t = if crowd.top_is_best { tl("A mais jogada é também a melhor.").to_string() } else { tr!("A melhor é {}: {} das pessoas encontram-na.", crowd.best, pct(crowd.best_p)) };
            ui.add(egui::Label::new(text(t, 14.0, TEXT2)).wrap());
        }); }
        if let Some(i) = toggled { self.expanded[i] = !self.expanded[i]; }
    }

    // ---------- Análise ----------

    /// How far the review is.
    fn review_bar(&self, ui: &mut egui::Ui) {
        let (done, total) = self.review_prog;
        let f = if total == 0 { 0.0 } else { done as f32 / total as f32 };
        ui.horizontal(|ui| {
            let t = if self.review.is_some() { tr!("A afinar: posição {} de {}", done, total) } else { tr!("Posição {} de {}", done.min(total), total) };
            ui.label(text(t, 13.0, MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(med(format!("{:.0}%", f * 100.0), 13.5).color(GOLD)));
        });
        bar(ui, f);
    }

    /// Who reviews the games, and how deep: each click is kept for the next games.
    pub(crate) fn review_options(&mut self, ui: &mut egui::Ui) {
        let (mut e, mut l) = self.rev;
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 8.0) / 2.0;
            egui::ComboBox::from_id_salt("rev_engine").width(w - 8.0).selected_text(self.engines[e].name.as_str()).show_ui(ui, |ui| for (i, n) in self.engines.iter().enumerate() { ui.selectable_value(&mut e, i, n.name.as_str()); });
            let name = |k: usize| tr!("{} ({})", tl(engine::LEVELS[k].0), engine::LEVELS[k].1);
            egui::ComboBox::from_id_salt("rev_level").width(w - 8.0).selected_text(name(l)).show_ui(ui, |ui| for k in 0..engine::LEVELS.len() { ui.selectable_value(&mut l, k, name(k)); });
        });
        if (e, l) != self.rev { self.save_reviewer(e, l); }
    }

    fn tab_analysis(&mut self, ui: &mut egui::Ui) {
        let idx = self.view.unwrap_or(self.hist.len());
        let Some(r) = self.review.as_ref() else {
            let (face, title, line) = if self.reviewing { ("m-computador", tl("A avaliar a partida…"), tl("Vejo cada lance com a engine que escolheste.")) }
                else if self.main.is_some() { ("m-pensa", tl("Estás a experimentar outros lances."), tl("Volta à partida para veres a análise dela.")) }
                else if self.mvs.is_empty() { ("m-normal", tl("Ainda não há partida."), tl("A análise aparece aqui no fim, com a precisão e os lances a rever.")) }
                else { ("m-normal", tl("Queres ver a análise?"), tl("Ela aparece no fim da partida, mas também a podes pedir já.")) };
            self.coach(ui, face, |ui| { bubble_title(ui, None, title); ui.add(egui::Label::new(egui::RichText::new(line).size(14.5)).wrap()); });
            ui.add_space(14.0);
            if self.reviewing { self.review_bar(ui); ui.add_space(12.0); }
            else if let Some(at) = self.main.as_ref().map(|m| m.0) { if gold_btn(ui, tl("Voltar à partida"), None, Vec2::new(ui.available_width(), 46.0)) { self.back_to_main(at); } return; }
            else if !self.mvs.is_empty() { if gold_btn(ui, tl("Avaliar partida"), None, Vec2::new(ui.available_width(), 46.0)) { self.start_review(); } ui.add_space(12.0); }
            ui.label(med(tl("Engine e profundidade"), 13.5).color(TEXT2));
            self.review_options(ui);
            return;
        };
        let (acc, series, counts, phase) = (r.acc, r.series.clone(), r.counts, r.phase);
        let marks: Vec<(usize, Class)> = r.rows.iter().enumerate().filter(|(_, w)| matches!(w.class, Class::Brilliant | Class::Great | Class::Mistake | Class::Blunder)).map(|(i, w)| (i + 1, w.class)).collect();
        // where the game turned: the biggest drop of the mover's winning chances
        let turn = (0..r.rows.len()).filter_map(|i| {
            let (a, b) = (*series.get(i)?, *series.get(i + 1)?);
            let lost = if r.rows[i].color == Color::White { a - b } else { b - a };
            (lost > 20.0 && r.rows[i].class >= Class::Mistake).then_some((i, lost))
        }).max_by(|x, y| x.1.total_cmp(&y.1)).map(|(i, _)| (i, r.rows[i].san.clone(), r.rows[i].best_san.clone(), r.rows[i].color));
        let no = |i: usize, c: Color| format!("{}{}", i / 2 + 1, if c == Color::White { "." } else { "..." });
        let shown = idx.checked_sub(1).and_then(|k| r.rows.get(k)).map(|w| (w.class, format!("{} {}", no(idx - 1, w.color), w.san), w.best_san.clone().filter(|_| w.class >= Class::Inaccuracy)));
        let rows: Vec<(usize, String, Option<String>, Class)> = r.rows.iter().enumerate().filter(|(_, w)| w.class >= Class::Inaccuracy).map(|(i, w)| (i, format!("{} {}", no(i, w.color), w.san), w.best_san.clone(), w.class)).collect();
        let kinds: Vec<(Class, Color)> = r.rows.iter().map(|w| (w.class, w.color)).collect();
        // a short word from the coach: who played better and where the game turned
        let mut said = if (acc[0] - acc[1]).abs() < 3.0 { tl("Partida equilibrada: as duas cores jogaram com precisão parecida.").to_string() }
            else { tr!("{} jogaram com mais precisão ({}% contra {}%).", if acc[0] > acc[1] { tl("As brancas") } else { tl("As pretas") }, format!("{:.0}", acc[0].max(acc[1])), format!("{:.0}", acc[0].min(acc[1]))) };
        if let Some((i, san, _, c)) = &turn { said += " "; said += &tr!("A partida virou no lance {}.", format!("{} {san}", no(*i, *c))); }
        let result = self.loaded.as_ref().map(|i| i.result.clone()).unwrap_or_else(|| self.status());
        let best = turn.and_then(|t| t.2);
        self.coach(ui, "m-feliz", |ui| {
            bubble_title(ui, None, &result);
            ui.add(egui::Label::new(egui::RichText::new(said).size(14.5)).wrap());
            if let Some(b) = best { bubble_tag(ui, &tr!("Melhor era {}.", b)); }
        });
        ui.add_space(12.0);
        let chart_jump = win_chart(ui, &series, 84.0, Some(idx), &marks);
        // while the numbers get more exact: a thin bar in the gap under the chart, so nothing moves when it goes
        let (gap, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
        if self.reviewing {
            let (done, total) = self.review_prog;
            let t = Rect::from_min_size(gap.min + Vec2::new(0.0, 4.0), Vec2::new(gap.width(), 3.0));
            ui.painter().rect_filled(t, 1.5, FACE);
            ui.painter().rect_filled(Rect::from_min_size(t.min, Vec2::new(t.width() * done as f32 / total.max(1) as f32, 3.0)), 1.5, GOLD);
            resp.on_hover_text(tr!("A afinar: posição {} de {}", done, total));
        }

        // the report: white on the left, black on the right
        let w = ui.available_width();
        let (lx, rx) = (w * 0.155, w * 0.845);
        let line = |ui: &mut egui::Ui, h: f32| { let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover()); (r, ui.painter().clone()) };
        let (r, p) = line(ui, 70.0);
        for (c, x) in [(Color::White, lx), (Color::Black, rx)] {
            let t = Rect::from_center_size(Pos2::new(r.left() + x, r.top() + 23.0), Vec2::splat(46.0));
            p.rect_filled(t, 5.0, FACE);
            p.image(self.piece(shakmaty::Piece { color: c, role: Role::King }), t.shrink(3.0), UV, CREAM);
            let name = self.player_name(c);
            let g = fit(ui, name.rsplit_once(" (").map_or(name.clone(), |n| n.0.into()), f_semi(13.5), CREAM, w * 0.31);
            p.galley(Pos2::new((r.left() + x - g.size().x / 2.0).clamp(r.left(), r.right() - g.size().x), r.top() + 51.0), g, CREAM);
        }
        let pill = |p: &egui::Painter, c: Pos2, white: bool, t: String, big: bool| {
            let q = Rect::from_center_size(c, if big { Vec2::new(76.0, 38.0) } else { Vec2::new(58.0, 26.0) });
            p.rect_filled(q, 5.0, if white { CREAM } else { FACE });
            p.text(q.center(), egui::Align2::CENTER_CENTER, t, f_semi(if big { 18.0 } else { 14.0 }), if white { Color32::from_rgb(38, 36, 33) } else { CREAM });
        };
        let (r, p) = line(ui, 46.0);
        pill(&p, Pos2::new(r.left() + lx, r.center().y), true, format!("{:.1}", acc[0]), true);
        pill(&p, Pos2::new(r.left() + rx, r.center().y), false, format!("{:.1}", acc[1]), true);
        p.text(r.center(), egui::Align2::CENTER_CENTER, tl("Precisão"), f_med(13.5), MUTED);
        if let Some((a, b)) = self.loaded.as_ref().and_then(|i| i.cc_acc) {
            let (r, p) = line(ui, 22.0);
            p.text(Pos2::new(r.left() + lx, r.center().y), egui::Align2::CENTER_CENTER, format!("{a:.1}"), f_med(13.5), MUTED);
            p.text(Pos2::new(r.left() + rx, r.center().y), egui::Align2::CENTER_CENTER, format!("{b:.1}"), f_med(13.5), MUTED);
            p.text(r.center(), egui::Align2::CENTER_CENTER, tl("Precisão no site"), f_text(13.0), MUTED);
        }
        ui.separator();
        // a click on a number shows that side's next move of the kind, on the name the next one of either side; after the last, the first
        let mut jump = None;
        for c in CLASSES {
            let (r, p) = line(ui, 22.0);
            let n = [counts[0][c as usize], counts[1][c as usize]];
            for (k, side, from, to) in [(0, Some(Color::White), 0.0, 0.31), (1, None, 0.31, 0.69), (2, Some(Color::Black), 0.69, 1.0)] {
                let list = || kinds.iter().enumerate().filter(move |(_, x)| x.0 == c && side.is_none_or(|s| s == x.1));
                if list().next().is_none() { continue; }
                let q = Rect::from_min_max(Pos2::new(r.left() + w * from, r.top()), Pos2::new(r.left() + w * to, r.bottom()));
                let resp = named(ui.interact(q, egui::Id::unique(("kind", c as usize, k)), Sense::click()), c.label());
                let here = side.is_some() && list().any(|(i, _)| i + 1 == idx);
                if here || resp.hovered() || resp.has_focus() { p.rect_filled(q, 5.0, if here { FACE } else { CARD }); }
                if resp.clicked() { jump = list().find(|(i, _)| i + 1 > idx).or(list().next()).map(|(i, _)| i + 1); }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            for (n, x) in n.into_iter().zip([lx, rx]) { p.text(Pos2::new(r.left() + x, r.center().y), egui::Align2::CENTER_CENTER, n.to_string(), f_semi(15.0), if n == 0 { Color32::from_rgb(98, 95, 90) } else { c.color() }); }
            draw_icon(&p, Pos2::new(r.left() + w * 0.355, r.center().y), 9.5, c);
            p.text(Pos2::new(r.left() + w * 0.355 + 19.0, r.center().y), egui::Align2::LEFT_CENTER, c.label(), f_med(14.0), CREAM);
        }
        ui.separator();
        let mut pair = |name: &str, a: String, b: String| {
            let (r, p) = line(ui, 30.0);
            if a != "-" { pill(&p, Pos2::new(r.left() + lx, r.center().y), true, a, false); }
            if b != "-" { pill(&p, Pos2::new(r.left() + rx, r.center().y), false, b, false); }
            p.text(r.center(), egui::Align2::CENTER_CENTER, name, f_med(13.5), MUTED);
        };
        pair(tl("Elo estimado"), est_elo(acc[0]).to_string(), est_elo(acc[1]).to_string());
        for (k, name) in [tl("Abertura"), tl("Meio-jogo"), tl("Final")].into_iter().enumerate() {
            let f = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.0}%"));
            if phase[0][k].is_some() || phase[1][k].is_some() { pair(name, f(phase[0][k]), f(phase[1][k])); }
        }
        ui.add_space(12.0);

        if let Some((class, san, best)) = shown {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rc, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                    draw_icon(ui.painter(), rc.center(), 11.0, class);
                    ui.label(semi(format!("{san}  {}", class.label()), 15.5));
                });
                let (_, why, _) = explain(self.pos_at(idx - 1), &self.mvs[idx - 1]);
                ui.add(egui::Label::new(text(match best { Some(b) => format!("{why} {}", tr!("Melhor era {}.", b)), _ => why }, 14.0, TEXT2)).wrap());
            });
        }
        ui.label(semi(tl("Lances a rever"), 16.0));
        ui.add_space(2.0);
        for (i, san, best, class) in &rows {
            let (r, resp) = list_row(ui, 36.0);
            let p = ui.painter();
            if idx == i + 1 { p.rect_filled(r, 5.0, FACE); }
            draw_icon(p, Pos2::new(r.left() + 16.0, r.center().y), 9.5, *class);
            p.text(Pos2::new(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, san, f_semi(14.5), class.color());
            if let Some(b) = best { p.text(Pos2::new(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, tr!("melhor: {}", b), f_text(13.5), MUTED); }
            if resp.clicked() { jump = Some(i + 1); }
        }
        if rows.is_empty() { ui.label(text(tl("Sem imprecisões nem erros. Boa partida!"), 14.0, MUTED)); }
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(text(if self.reviewing { tr!("A afinar: posição {} de {}", self.review_prog.0, self.review_prog.1) } else { tr!("Analisada com {}.", self.review_by) }, 13.0, MUTED));
        self.review_options(ui);
        ui.add_space(6.0);
        if self.review_by != self.reviewer_name() && dark_btn(ui, tl("Analisar outra vez"), Some(Ico::Restart), Vec2::new(ui.available_width(), 40.0), false) { self.review_again(); }
        if let Some(j) = jump.or(chart_jump) { self.goto(j); }
    }

    // ---------- Início ----------

    /// A big row with an icon, a title and a line of text. `tag` is a gold note on the right.
    fn entry(&mut self, ui: &mut egui::Ui, h: f32, icon: &str, title: &str, sub: &str, tag: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
        let big = h > 62.0;
        let p = ui.painter().clone();
        let r = if big {
            p.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), 5.0, Color32::from_black_alpha(70));
            p.rect_filled(rect, 5.0, if resp.hovered() { CARD } else { PANEL });
            rect
        } else { raised(ui, &resp, rect, false, 5.0) };
        let s = if big { 52.0 } else { 34.0 };
        self.icon(&p, icon, Rect::from_center_size(Pos2::new(r.left() + 10.0 + s / 2.0, r.center().y), Vec2::splat(s)), &resp);
        let x = r.left() + s + 24.0;
        ico(&p, Ico::ChevR, Pos2::new(r.right() - 22.0, r.center().y), 16.0, MUTED);
        let tw = if tag.is_empty() { 0.0 } else { p.text(Pos2::new(r.right() - 52.0, r.center().y), egui::Align2::RIGHT_CENTER, tag, f_semi(13.0), GOLD).width() + 20.0 };
        let dy = if big { 11.0 } else { 10.0 };
        p.text(Pos2::new(x, r.center().y - dy), egui::Align2::LEFT_CENTER, title, f_semi(if big { 17.0 } else { 15.0 }), CREAM);
        let g = fit(ui, sub.to_string(), f_text(13.5), MUTED, r.right() - 40.0 - tw - x);
        p.galley(Pos2::new(x, r.center().y + dy - g.size().y / 2.0), g, MUTED);
        named(resp, title).clicked()
    }

    fn home_page(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let two = w > 860.0;
        let rw = (w * 0.35).clamp(320.0, 380.0);
        let lw = if two { w - rw - 24.0 } else { w };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.vertical(|ui| { ui.set_width(lw); self.home_left(ui); if !two { ui.add_space(12.0); self.home_right(ui); } });
            if two { ui.vertical(|ui| { ui.set_width(rw); self.home_right(ui) }); }
        });
    }

    fn home_left(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 10.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
        let p = ui.painter().clone();
        self.pic(&p, "mark", Rect::from_min_size(r.min, Vec2::new(46.0, 52.0)));
        p.text(r.min + Vec2::new(60.0, 15.0), egui::Align2::LEFT_CENTER, "Gambito", f_brand(26.0), CREAM);
        p.text(r.min + Vec2::new(60.0, 40.0), egui::Align2::LEFT_CENTER, tl("Gratuito, sem anúncios, sem conta e de código aberto (GPL-3.0)."), f_text(14.0), MUTED);

        let (title, sub) = match self.kept_game() { Some((_, _, _, t, s)) => (tl("Continuar a partida"), format!("{t} · {s}")), None => (tl("Jogar"), tr!("Contra o {} · Elo {}", self.opp_name(), self.elo)) };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 66.0), Sense::click());
        let r = raised(ui, &resp, rect, true, 10.0);
        self.icon(&p, "play", Rect::from_center_size(Pos2::new(r.left() + 46.0, r.center().y), Vec2::splat(48.0)), &resp);
        p.text(Pos2::new(r.left() + 86.0, r.center().y - 11.0), egui::Align2::LEFT_CENTER, title, f_semi(22.0), INK);
        let g = fit(ui, sub, f_med(14.0), Color32::from_rgb(92, 68, 20), r.width() - 110.0);
        p.galley(Pos2::new(r.left() + 86.0, r.center().y + 13.0 - g.size().y / 2.0), g, INK);
        if named(resp, title).clicked() { self.back_to_game(); self.tab = 0; }
        ui.add_space(2.0);

        let daily_open = self.progress.daily.is_none_or(|d| d.0 != today());
        if self.entry(ui, 68.0, "puzzles", tl("Exercícios"), tl("Puzzles do Lichess por tema, com dicas e a solução explicada."), if daily_open { tl("1 novo") } else { "" }) { self.pz_hub = true; self.tab = 3; }
        let due = self.op_due_all().len();
        if self.entry(ui, 68.0, "l-openings", tl("Aberturas"), tl("Gambitos e defesas, linha a linha, contra o que as pessoas jogam."), &if due > 0 { tr!("{} para rever", due) } else { String::new() }) { self.ops = Default::default(); self.back_to_game(); self.tab = 7; }
        let next = self.next_lesson().map_or(tl("Todas as lições concluídas").into(), |l| tr!("Próxima lição: {}", tl(LESSONS[l].title)));
        if self.entry(ui, 68.0, "learn", tl("Aprender"), &next, &format!("{}/{}", self.lessons_done(), LESSONS.len())) { self.lesson = None; self.tab = 4; }
        if self.entry(ui, 68.0, "games", tl("Jogos"), &tr!("{} jogos curtos de visão, memória e cálculo.", games::GAMES.len()), "") { self.tab = 6; }
        if self.entry(ui, 68.0, "analyse", tl("Analisar"), tl("Revê as tuas partidas do chess.com, do Lichess ou de um PGN, lance a lance."), "") { self.an_view = 0; self.tab = 1; }

        if self.my_games.is_empty() { return; }
        ui.add_space(4.0);
        egui::Frame::new().fill(PANEL).corner_radius(5.0).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(semi(tl("Partidas jogadas no Gambito"), 16.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if ui.add(egui::Button::new(med(tl("Ver todas"), 13.5).color(GOLD)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.an_view = 2; self.tab = 1; });
            });
            self.my_games_list(ui, 3);
        });
    }

    fn home_right(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 10.0;
        if let Some(i) = daily(&self.puzzles, today()) {
            egui::Frame::new().fill(PANEL).corner_radius(5.0).inner_margin(16.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.card_title(ui, "daily", tl("Puzzle do dia"), &tr!("Rating {}", self.puzzles[i].rating));
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(ui.available_width().min(380.0)), Sense::click());
                let (pos, last) = train::puzzle_start(&self.puzzles[i]);
                self.mini_board(&ui.painter_at(r), r, &pos, pos.turn() == Color::Black, last, &[]);
                let done = self.progress.daily.is_some_and(|d| d.0 == today());
                if gold_btn(ui, if done { tl("Ver outra vez") } else { tl("Resolver agora") }, None, Vec2::new(ui.available_width(), 46.0)) || resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.start_puzzle(i, None, true); self.tab = 3; }
                ui.add_space(2.0);
            });
        }
        egui::Frame::new().fill(PANEL).corner_radius(5.0).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            ui.label(semi(tl("O teu progresso"), 16.0));
            let pr = &self.progress;
            let tile = |ui: &mut egui::Ui, w: f32, v: String, l: &str, col: Color32| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 62.0), Sense::hover());
                ui.painter().rect_filled(r, 5.0, CARD);
                ui.painter().text(r.min + Vec2::new(12.0, 21.0), egui::Align2::LEFT_CENTER, v, f_semi(22.0), col);
                ui.painter().text(r.min + Vec2::new(12.0, 45.0), egui::Align2::LEFT_CENTER, l, f_med(12.5), MUTED);
                r
            };
            let w = ui.available_width();
            let r = tile(ui, w, format!("{:.0}", pr.rating), tl("rating de puzzles"), GOLD);
            spark(ui.painter(), Rect::from_min_max(Pos2::new(r.left() + 126.0, r.top() + 12.0), r.max - Vec2::splat(12.0)), &train::rating_series(&pr.history));
            ui.horizontal(|ui| {
                tile(ui, (w - 8.0) / 2.0, pr.solved.to_string(), tl("puzzles resolvidos"), CREAM);
                tile(ui, (w - 8.0) / 2.0, pr.best_streak.to_string(), tl("melhor série"), CREAM);
            });
            card(ui, |ui| {
                ui.label(semi(format!("{}/{}", self.lessons_done(), LESSONS.len()), 22.0));
                ui.label(med(tl("lições concluídas"), 12.5).color(MUTED));
                bar(ui, self.lessons_done() as f32 / LESSONS.len() as f32);
            });
        });
    }

    /// The first line of a card: icon, title, and a grey note on the right.
    pub(crate) fn card_title(&mut self, ui: &mut egui::Ui, icon: &str, title: &str, note: &str) {
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
        let p = ui.painter().clone();
        self.pic(&p, icon, Rect::from_min_size(r.min, Vec2::splat(26.0)));
        p.text(Pos2::new(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, title, f_semi(16.0), CREAM);
        p.text(Pos2::new(r.right(), r.center().y), egui::Align2::RIGHT_CENTER, note, f_med(13.0), MUTED);
    }

    /// The games played in Gambito against the engine, newest first.
    fn my_games_list(&mut self, ui: &mut egui::Ui, max: usize) {
        let mut pick = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, g) in self.my_games.iter().enumerate().rev().take(max) {
            let (r, resp) = list_row(ui, 56.0);
            let p = ui.painter().clone();
            p.hline(r.x_range(), r.top(), Stroke::new(1.0, Color32::from_rgb(42, 40, 37)));
            let h = |k: &str| g.header(k).unwrap_or("?");
            let (white, black, res) = (h("White"), h("Black"), h("Result"));
            let me_white = ["Tu", "You"].contains(&white); // the name is written in the language of the day it was played
            let won = match res { "1-0" => Some(true), "0-1" => Some(false), _ => None };
            let both = !me_white && !["Tu", "You"].contains(&black);
            result_badge(&p, Pos2::new(r.left() + 22.0, r.center().y), match won { Some(_) if both => 3, Some(w) => (w != me_white) as u8, None => 2 });
            let g1 = fit(ui, format!("{white} – {black}"), f_med(14.0), CREAM, r.width() - 80.0);
            p.galley(Pos2::new(r.left() + 48.0, r.center().y - 10.0 - g1.size().y / 2.0), g1, CREAM);
            p.text(Pos2::new(r.left() + 48.0, r.center().y + 10.0), egui::Align2::LEFT_CENTER, format!("{} · {} · {}", res.replace("1/2", "½"), tr!("{} lances", g.moves.len().div_ceil(2)), h("Date")), f_text(12.5), MUTED);
            ico(&p, Ico::ChevR, Pos2::new(r.right() - 16.0, r.center().y), 14.0, MUTED);
            if resp.clicked() { pick = Some(i); }
        }
        if let Some(i) = pick { let g = self.my_games[i].clone(); self.load_pgn_game(&g); }
    }

    // ---------- Analisar ----------

    /// The way into a review: a board at its start and, beside it, where the game comes from.
    fn analyse_screen(&mut self, ui: &mut egui::Ui, content: Rect) {
        let (area, panel) = Self::split(content);
        let (board, top, bottom) = self.board_group(ui, area);
        self.fit_pieces((board.width() / 8.0 * ui.ctx().pixels_per_point()).round() as u32);
        self.mini_board(&ui.painter().clone(), board, &Chess::default(), false, None, &[]);
        self.strip(ui, top, Color::Black, tl("Pretas"), "", false);
        self.strip(ui, bottom, Color::White, tl("Brancas"), "", false);
        let view = self.an_view;
        let (icon, title) = [("analyse", tl("Analisar")), ("online", tl("As tuas partidas online")), ("play", tl("Partidas jogadas no Gambito"))][view as usize];
        let (back, rest) = self.panel_head(ui, panel, icon, title, view > 0);
        if back { self.an_view = 0; }
        self.panel_parts(ui, rest, ("analyse", view), 0.0, &mut |s, ui| match view {
            1 => s.online_games(ui),
            2 => if s.my_games.is_empty() { ui.add(egui::Label::new(text(tl("As partidas que acabares contra a engine ficam aqui, para as reveres."), 14.0, MUTED)).wrap()); } else { s.my_games_list(ui, 200) },
            _ => s.analyse_start(ui),
        }, &mut |_, _| {});
    }

    fn analyse_start(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::TextEdit::multiline(&mut self.pgn_text).hint_text(tl("Cola aqui o PGN (de qualquer site)…")).desired_rows(4).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 10)));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(!self.pgn_text.trim().is_empty(), |ui| gold_btn(ui, tl("Abrir partida"), None, Vec2::new(ui.available_width() - 48.0, 40.0))).inner {
                let t = self.pgn_text.clone();
                if !self.try_pgn(&t) { self.notify(1, tl("Não encontrei nenhuma partida neste texto.")); }
            }
            if icon_btn(ui, Ico::Folder, Vec2::splat(40.0), false, true, tl("Abrir ficheiro…")) { self.pick_file(); }
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(text(tl("Cola o texto, arrasta um ficheiro .pgn para a janela, ou abre-o."), 13.0, MUTED)).wrap());
        if !self.msg.is_empty() { ui.add(egui::Label::new(text(&self.msg, 13.5, AMBER)).wrap()); }
        if self.pgn_games.len() > 1 {
            ui.add_space(8.0);
            ui.label(semi(tr!("{} partidas neste ficheiro", self.pgn_games.len()), 15.0));
            let mut pick = None;
            for (i, g) in self.pgn_games.iter().enumerate().take(100) {
                let (r, resp) = list_row(ui, 34.0);
                let h = |k: &str| g.header(k).unwrap_or("?").to_string();
                let t = fit(ui, format!("{} – {}", h("White"), h("Black")), f_med(14.0), CREAM, r.width() - 80.0);
                ui.painter().galley(Pos2::new(r.left() + 10.0, r.center().y - t.size().y / 2.0), t, CREAM);
                ui.painter().text(Pos2::new(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, h("Result"), f_text(13.0), MUTED);
                if resp.clicked() { pick = Some(i); }
            }
            if let Some(i) = pick { self.open_game(1, i); }
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        if self.entry(ui, 56.0, "online", tl("As tuas partidas online"), tl("chess.com e Lichess, pelo nome de utilizador"), "") { self.an_view = 1; }
        let n = tr!("{} partidas", self.my_games.len());
        if self.entry(ui, 56.0, "play", tl("Partidas jogadas no Gambito"), &n, "") { self.an_view = 2; }
        if self.entry(ui, 56.0, "analyse", tl("Análise livre"), tl("Sem engine: tu moves as brancas e as pretas."), "") { self.new_game(Color::White); self.both = true; self.after_move(); self.tab = 0; self.panel_tab = 1; }
        if self.entry(ui, 56.0, "editor", tl("Editar tabuleiro"), tl("Põe as peças onde quiseres e analisa daí."), "") { self.back_to_game(); self.tab = 0; self.panel_tab = 0; self.start_edit(); }
        if self.entry(ui, 56.0, "image", tl("Importar imagem"), tl("Lê um print do tabuleiro ou da lista de jogadas."), "") { self.pick_file(); }
        ui.add(egui::Label::new(text(tl("Também aceita vários jogos por ficheiro, comentários, variantes e posições iniciais (FEN)."), 13.0, MUTED)).wrap());
    }

    fn online_games(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        if let Some(k) = segmented(ui, "cc_site", w, &["chess.com", "Lichess"], self.cc_site as usize).filter(|_| !self.cc_busy) {
            self.cc_site = k as u8;
            self.cc_games.clear();
            self.cc_archives.clear();
            self.cc_loaded = 0;
            self.cc_query.clear();
            self.cc_err.clear();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let te = ui.add_sized(Vec2::new(w - 108.0, 40.0), egui::TextEdit::singleline(&mut self.cc_user).hint_text(tl("utilizador")).margin(egui::Margin::symmetric(12, 10)).font(f_text(15.0)));
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (gold_btn(ui, tl("Procurar"), None, Vec2::new(100.0, 40.0)) || enter) && !self.cc_busy { self.cc_search(false); }
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(text(tl("Só o nome de utilizador sai do teu computador, e só quando carregas em Procurar."), 12.5, MUTED)).wrap());
        if !self.cc_err.is_empty() { ui.add(egui::Label::new(text(&self.cc_err, 13.5, AMBER)).wrap()); }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.cc_busy && self.cc_games.is_empty() {
            for _ in 0..6 {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 56.0), Sense::hover());
                motion::skeleton_row(ui.painter(), r, self.time);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
        }
        let mut pick = None;
        for (i, g) in self.cc_games.iter().enumerate().take(300) {
            let (r, resp) = list_row(ui, 56.0);
            if !ui.is_rect_visible(r) { continue; }
            let white = g.white.eq_ignore_ascii_case(&self.cc_query);
            let (mine, opp, elo, acc) = if white { (&g.white_result, &g.black, g.black_elo, g.acc.map(|a| a.0)) } else { (&g.black_result, &g.white, g.white_elo, g.acc.map(|a| a.1)) };
            let kind = if mine == "win" { 0 } else if g.white_result != "win" && g.black_result != "win" { 2 } else { 1 };
            let p = ui.painter().clone();
            p.hline(r.x_range(), r.top(), Stroke::new(1.0, Color32::from_rgb(42, 40, 37)));
            result_badge(&p, Pos2::new(r.left() + 20.0, r.center().y), kind);
            // my accuracy, when the site has it
            let mut right = r.right() - 30.0;
            if let Some(a) = acc { right = p.text(Pos2::new(right, r.center().y), egui::Align2::RIGHT_CENTER, format!("{a:.1}"), f_semi(13.5), if a >= 85.0 { POS } else if a >= 70.0 { TEXT2 } else { AMBER }).left() - 10.0; }
            ico(&p, Ico::ChevR, Pos2::new(r.right() - 14.0, r.center().y), 14.0, MUTED);
            let x = r.left() + 44.0;
            let t = fit(ui, format!("{opp} ({})", elo.map_or("?".to_string(), |e| e.to_string())), f_med(14.5), CREAM, right - x);
            p.galley(Pos2::new(x, r.center().y - 10.0 - t.size().y / 2.0), t, CREAM);
            let mut sub = format!("{} · {} · {}", if white { tl("com as brancas") } else { tl("com as pretas") }, g.time_class, chesscom::date(g.end_time));
            if !g.opening.is_empty() { sub += &format!(" · {}", g.opening); }
            let t = fit(ui, sub, f_text(12.5), MUTED, right - x);
            p.galley(Pos2::new(x, r.center().y + 10.0 - t.size().y / 2.0), t, MUTED);
            if resp.clicked() { pick = Some(i); }
        }
        if self.cc_games.is_empty() && !self.cc_busy {
            ui.add(egui::Label::new(text(if self.cc_site == 1 { tl("Escreve o teu nome de utilizador do Lichess para veres as tuas partidas.") } else { tl("Escreve o teu nome de utilizador do chess.com para veres as tuas partidas.") }, 14.0, TEXT2)).wrap());
        }
        if let Some(i) = pick { self.load_cc_game(i); }
        if !self.cc_games.is_empty() && self.cc_loaded < self.cc_archives.len() {
            ui.add_space(10.0);
            if dark_btn(ui, if self.cc_busy { tl("A buscar partidas…") } else { tl("Carregar mais antigas") }, None, Vec2::new(w, 40.0), false) && !self.cc_busy { self.cc_search(true); }
        }
    }
}

/// A few choices side by side in one box; the knob slides to the chosen one. Returns the one just clicked.
pub(crate) fn segmented(ui: &mut egui::Ui, id: &str, w: f32, names: &[&str], cur: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::hover());
    let cell = (w - 6.0) / names.len() as f32;
    let at = |k: f32| Rect::from_min_size(r.min + Vec2::new(3.0 + k * cell, 3.0), Vec2::new(cell, 32.0));
    ui.painter().rect_filled(r, 5.0, BG);
    ui.painter().rect_stroke(r, 5.0, Stroke::new(1.0, LINE2), egui::StrokeKind::Inside);
    ui.painter().rect_filled(at(motion::glide(ui.ctx(), egui::Id::unique(id), cur as f32, 0.18)), 5.0, FACE);
    let mut pick = None;
    for (k, name) in names.iter().enumerate() {
        let resp = named(ui.interact(at(k as f32), egui::Id::unique((id, k)), Sense::click()), name);
        ui.painter().text(at(k as f32).center(), egui::Align2::CENTER_CENTER, *name, f_med(14.0), if k == cur || resp.hovered() { CREAM } else { MUTED });
        if resp.clicked() && k != cur { pick = Some(k); }
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_number_round_trips() {
        assert!((cp_of_win(win_pct(150.0) as f32) - 150.0).abs() < 1.0);
    }
}
