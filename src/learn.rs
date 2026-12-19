//! Aprender (the path of lessons, a lesson, its practice) and Exercícios (the types of puzzle and the puzzle itself):
//! what is drawn. The rules, the texts and the progress are in train.rs.
use crate::i18n::tl;
use crate::screens::list_row;
use crate::train::{self, daily, goal, today, Goal, Practice, LESSONS};
use crate::*;

/// The types of puzzle, by column: theme, name, one line about it, and the piece that stands for it.
pub(crate) const TYPES: [(&str, [(&str, &str, &str, Role); 4]); 3] = [
    ("Dar mate", [("mateIn1", "Mate em 1", "Um só lance e acabou", Role::Queen), ("mateIn2", "Mate em 2", "Prepara o golpe final", Role::Rook),
        ("mateIn3", "Mate em 3", "Vê três lances à frente", Role::Knight), ("kingsideAttack", "Ataque ao rei", "Abre o roque do adversário", Role::Bishop)]),
    ("Ganhar vantagem", [("crushing", "Ganhar material", "Fica claramente a ganhar", Role::Rook), ("sacrifice", "Sacrifício", "Dá uma peça para ganhar mais", Role::Queen),
        ("long", "Combinação longa", "Três lances certos seguidos", Role::Knight), ("advancedPawn", "Peão avançado", "Leva o peão à promoção", Role::Pawn)]),
    ("Fase da partida", [("opening", "Abertura", "Castiga os erros do início", Role::Pawn), ("middlegame", "Meio-jogo", "Com muitas peças no tabuleiro", Role::Bishop),
        ("endgame", "Final", "Poucas peças, muita precisão", Role::King), ("rookEndgame", "Final de torres", "O final mais frequente", Role::Rook)]),
];

/// The lesson chosen on the path: which, the moves to play on its small board or a position with its drawings, and since when.
pub(crate) type Preview = (usize, Vec<(Chess, Move, String)>, Chess, Vec<Mark>, f64);

/// The chapters of Aprender, in order, with their icon.
pub(crate) const CHAPTERS: [(&str, &str); 6] = [("Táticas", "l-tactics"), ("Mates", "l-mates"), ("Finais", "l-endgames"), ("Aberturas", "l-openings"), ("Gambitos", "g-crash"), ("Defesas", "g-mines")];

/// "1 492"
fn thousands(n: usize) -> String { if n < 1000 { n.to_string() } else { format!("{}\u{a0}{:03}", n / 1000, n % 1000) } }

/// The piece on a lesson's square: the one that does the work (in an opening, the one that moves last).
fn lesson_role(l: usize) -> Role {
    match LESSONS[l].id {
        "fork" | "doubleCheck" | "hangingPiece" | "smotheredMate" => Role::Knight,
        "pin" | "discoveredAttack" | "attraction" => Role::Bishop,
        "skewer" | "deflection" | "backRankMate" | "kr" => Role::Rook,
        "kp" => Role::King,
        "promotion" | "opening" => Role::Pawn,
        _ => match LESSONS[l].practice {
            Practice::Line(moves, _) => match moves.rsplit(' ').next().unwrap().as_bytes()[0] { b'N' => Role::Knight, b'B' => Role::Bishop, b'R' => Role::Rook, b'Q' => Role::Queen, b'K' | b'O' => Role::King, _ => Role::Pawn },
            _ => Role::Queen,
        },
    }
}

impl App {
    pub(crate) fn next_lesson(&self) -> Option<usize> { (0..LESSONS.len()).find(|&l| !self.lesson_done(l)) }

    /// Back to the path, at the lesson just left (or at the next one, if it is done).
    pub(crate) fn leave_lesson(&mut self) {
        self.learn_sel = self.lesson.take().filter(|&l| !self.lesson_done(l));
        self.preview = None;
        self.back_to_game();
        self.tab = 4;
    }

    // ---------- Exercícios ----------

    /// The type of puzzle on the board, if it was left in the middle.
    fn pz_open(&self) -> Option<Option<&'static str>> {
        match &self.mode { Mode::Puzzle(r) if r.lesson.is_none() && !r.daily && !r.done && r.step > 1 => Some(self.pz_theme), _ => None }
    }

    /// Opens a type of puzzle (None = mixed): the one left in the middle, or a new one.
    fn open_type(&mut self, theme: Option<&'static str>) {
        let open = self.pz_open();
        if open == Some(theme) { self.pz_hub = false; return; }
        if let (Some(t), Mode::Puzzle(r)) = (open, &self.mode) { self.pz_left.insert(t, r.idx); }
        self.pz_theme = theme;
        match self.pz_left.remove(&theme) { Some(i) => self.start_puzzle(i, None, false), None => self.next_puzzle(None) }
    }

    pub(crate) fn puzzles_page(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        ui.label(semi(tl("Exercícios"), 30.0));
        ui.add_space(10.0);
        let half = if w > 900.0 { (w - 20.0) / 2.0 } else { w };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(20.0);
            let left = self.pz_open() == Some(None) || self.pz_left.contains_key(&None);
            let rating = format!("{:.0}", self.progress.rating);
            let day = daily(&self.puzzles, today());
            let done = self.progress.daily.is_some_and(|d| d.0 == today());
            if let Some(i) = day {
                let (pos, last) = train::puzzle_start(&self.puzzles[i]);
                let who = if pos.turn() == Color::White { tl("Jogam as brancas. Encontra o melhor lance.") } else { tl("Jogam as pretas. Encontra o melhor lance.") };
                let text = if done { tl("Já o jogaste hoje. Amanhã há outro.") } else { who };
                if self.stage(ui, half, |s, p, r| s.mini_board(p, r, &pos, pos.turn() == Color::Black, last, &[]), if done { "" } else { tl("Novo hoje") }, tl("Puzzle do dia"), text,
                    if done { tl("Ver outra vez") } else { tl("Resolver") }, None) { self.start_puzzle(i, None, true); }
            }
            if self.stage(ui, half, |_, _, _| {}, "", tl("Aleatório"), tl("Puzzles misturados, ao teu nível e sem saberes o tema."), if left { tl("Continuar") } else { tl("Começar") }, Some((&rating, tl("rating de puzzles"), "puzzles"))) { self.open_type(None); }
        });
        ui.add_space(24.0);
        let counts = *self.pz_counts.get_or_insert_with(|| TYPES.map(|c| c.1.map(|t| self.puzzles.iter().filter(|p| p.themes.iter().any(|x| x == t.0)).count())));
        let open = self.pz_open();
        let mut go = None;
        let cols = if w > 900.0 { 3 } else { 1 };
        let cw = (w - 28.0 * (cols as f32 - 1.0)) / cols as f32;
        crate::screens::columns(ui, cols, |ui| {
            for (c, (name, list)) in TYPES.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(cw);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let (h, _) = ui.allocate_exact_size(Vec2::new(cw, 30.0), Sense::hover());
                    ui.painter().text(Pos2::new(h.left() + 10.0, h.center().y - 3.0), egui::Align2::LEFT_CENTER, tl(name), f_semi(18.0), CREAM);
                    ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0, LINE2));
                    for (k, (theme, title, line, role)) in list.iter().enumerate() {
                        let (r, resp) = list_row(ui, 76.0);
                        let p = ui.painter().clone();
                        let sq = Rect::from_min_size(Pos2::new(r.left() + 9.0, r.center().y - 29.0), Vec2::splat(58.0));
                        p.rect_filled(sq, 5.0, if k % 2 == 0 { light() } else { dark() });
                        p.image(self.piece(shakmaty::Piece { color: Color::White, role: *role }), sq.shrink(7.0), UV, Color32::WHITE);
                        let left = open == Some(Some(theme)) || self.pz_left.contains_key(&Some(*theme));
                        let n = if left { tl("a meio").to_string() } else { tr!("{} puzzles", thousands(counts[c][k])) };
                        let n = p.text(Pos2::new(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, n, f_med(13.0), if left { GOLD } else { MUTED });
                        let g = p.layout(tl(line).to_string(), f_text(13.5), MUTED, n.left() - r.left() - 93.0);
                        let top = r.center().y - (g.size().y + 22.0) / 2.0;
                        p.text(Pos2::new(r.left() + 83.0, top + 10.0), egui::Align2::LEFT_CENTER, tl(title), f_med(15.5), CREAM);
                        p.galley(Pos2::new(r.left() + 83.0, top + 22.0), g, MUTED);
                        if named(resp, tl(title)).clicked() { go = Some(*theme); }
                    }
                });
            }
        });
        if let Some(t) = go { self.open_type(Some(t)); }
    }

    /// A big card: a small board (or nothing) on the left, a label, a name, a line, the button, and on the right a
    /// big icon, with a number beside the button (`extra`). Returns whether the button was pressed.
    fn stage(&mut self, ui: &mut egui::Ui, w: f32, board: impl FnOnce(&mut Self, &egui::Painter, Rect), label: &str, name: &str, line: &str, btn: &str, extra: Option<(&str, &str, &str)>) -> bool {
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 256.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(r, 10.0, CARD);
        let mut x = r.left() + 28.0;
        let mut right = r.right() - 20.0;
        match extra {
            None => { let b = Rect::from_min_size(r.min + Vec2::splat(20.0), Vec2::splat(216.0)); board(self, &ui.painter_at(b), b); x = b.right() + 26.0; }
            Some((_, _, icon)) => if w > 480.0 { let i = Rect::from_center_size(Pos2::new(r.right() - 96.0, r.center().y), Vec2::splat(140.0)); self.pic(&p, icon, i); right = i.left() - 16.0; },
        }
        p.text(Pos2::new(x, r.top() + 40.0), egui::Align2::LEFT_CENTER, label, f_semi(13.5), GOLD);
        p.text(Pos2::new(x, r.top() + 69.0), egui::Align2::LEFT_CENTER, name, f_brand(28.0), CREAM);
        let g = p.layout(line.to_string(), f_text(15.0), TEXT2, right - x);
        p.galley(Pos2::new(x, r.top() + 94.0), g, TEXT2);
        let bw = p.layout_no_wrap(btn.into(), f_semi(17.0), INK).size().x + 44.0;
        let b = Rect::from_min_size(Pos2::new(x, r.bottom() - 78.0), Vec2::new(bw, 48.0));
        if let Some((v, l, _)) = extra {
            p.text(Pos2::new(b.right() + 20.0, b.center().y - 9.0), egui::Align2::LEFT_CENTER, v, f_semi(21.0), GOLD);
            p.text(Pos2::new(b.right() + 20.0, b.center().y + 13.0), egui::Align2::LEFT_CENTER, l, f_text(13.0), MUTED);
        }
        gold_btn(&mut ui.new_child(egui::UiBuilder::new().max_rect(b)), btn, None, b.size()) // a child of its own: the cursor of the row stays after the card
    }

    /// The panel of a puzzle, on its own or as the practice of a lesson.
    pub(crate) fn puzzle_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Mode::Puzzle(r) = &self.mode else { return };
        let (idx, step, failed, done, delta, lesson, rated, hinted) = (r.idx, r.step, r.failed, r.done, r.delta, r.lesson, r.rated, r.hinted);
        let (busy, wrong, showing) = (r.next_at.is_some() || r.showing, r.undo_at.is_some(), r.showing);
        let line = self.puzzles[idx].rating == 0; // an opening, played from memory
        let (icon, title) = match lesson {
            Some(l) => ("learn", if line { tl(LESSONS[l].title).to_string() } else { format!("{}  {}/{}", tl(LESSONS[l].title), self.lesson_count(l).min(goal(l)), goal(l)) }),
            None if r.daily => ("daily", tl("Puzzle do dia").into()),
            None => ("puzzles", self.pz_theme.and_then(|t| TYPES.iter().flat_map(|c| &c.1).find(|x| x.0 == t)).map_or(tl("Aleatório"), |t| tl(t.1)).into()),
        };
        let (back, rest) = self.panel_head(ui, rect, icon, &title, true);
        if back { match lesson { Some(l) => self.open_lesson(l), None => self.pz_hub = true } return; }

        let white = self.me == Color::White;
        let d = delta.map(|d| format!("  {d:+.0}")).unwrap_or_default();
        let (pose, said, text) = if done && !failed {
            (if self.progress.streak >= 5 || line { "festa" } else { "feliz" }, format!("{}{d}", tl("Resolvido!")), if line { tl("Já sabes esta abertura de memória.") } else if rated { tl("Boa. O rating sobe.") } else { tl("Já tinhas feito este puzzle: não conta para o rating.") })
        } else if done && showing { ("pensa", format!("{}{d}", tl("Fica para a próxima")), if line { tl("Revê a linha e tenta outra vez.") } else { tl("Revê a solução em baixo e tenta outro.") }) }
        else if done { ("normal", format!("{}{d}", if hinted > 0 { tl("Resolvido, com ajuda") } else { tl("Resolvido, com erros") }), tl("Chegaste lá, mas não conta como resolvido à primeira.")) }
        else if wrong { ("surpresa", tl("Não é isso.").into(), tl("Tenta outra vez.")) }
        else if busy && step == 0 { ("normal", tl("O adversário joga…").into(), "") }
        else if step > 1 { ("feliz", tl("Certo! Continua.").into(), if white { tl("Encontra o próximo lance das brancas.") } else { tl("Encontra o próximo lance das pretas.") }) }
        else { ("normal", if white { tl("Jogas com as brancas") } else { tl("Jogas com as pretas") }.into(), if line { tl("Joga a abertura toda de memória.") } else { tl("Encontra o melhor lance.") }) };
        let face = match (lesson.is_some(), pose) {
            (true, "festa") => "p-festa", (true, "feliz") => "p-feliz", (true, "pensa") => "p-pensa", (true, "surpresa") => "p-surpresa", (true, _) => "p-normal",
            (_, "festa") => "m-festa", (_, "feliz") => "m-feliz", (_, "pensa") => "m-pensa", (_, "surpresa") => "m-surpresa", _ => "m-normal",
        };
        self.panel_parts(ui, rest, "puzzle", if done { 72.0 } else { 98.0 }, &mut |s, ui| {
            s.coach(ui, face, |ui| { bubble_title(ui, None, &said); if !text.is_empty() { ui.add(egui::Label::new(egui::RichText::new(text).size(14.5)).wrap()); } });
            ui.add_space(14.0);
            if done { s.solution(ui, idx); }
            if !line { s.puzzle_stats(ui); }
        }, &mut |s, ui| {
            let w = ui.available_width();
            if done {
                let again = line || lesson.is_some_and(|l| s.lesson_done(l));
                match lesson {
                    Some(l) if again => { if gold_btn(ui, if failed { tl("Tentar outra vez") } else { tl("Voltar à lição") }, None, Vec2::new(w, 46.0)) { if failed && line { s.start_practice(l); } else if failed { s.next_puzzle(lesson); } else { s.open_lesson(l); } } }
                    None if s.progress.daily.is_some_and(|d| d.0 == today()) && matches!(&s.mode, Mode::Puzzle(r) if r.daily) => { if gold_btn(ui, tl("Mais puzzles"), None, Vec2::new(w, 46.0)) { s.pz_hub = true; } }
                    _ => { if gold_btn(ui, tl("Próximo puzzle"), None, Vec2::new(w, 46.0)) { s.next_puzzle(lesson); } }
                }
                return;
            }
            ui.horizontal(|ui| {
                let size = Vec2::new((w - 8.0) / 2.0, 44.0);
                if dark_btn(ui, if hinted == 0 { tl("Dica") } else { tl("Mais uma dica") }, Some(Ico::Bulb), size, false) { s.puzzle_hint(); }
                if dark_btn(ui, tl("Ver solução"), Some(Ico::Play), size, false) { s.puzzle_solution(); }
            });
            ui.label(text_(if line { tl("Com dica ou solução, a linha não conta.") } else { tl("Com dica ou solução, o puzzle não conta como resolvido.") }));
        });
    }

    /// The moves of the solution, why the first one works, and the themes (a click opens the lesson).
    fn solution(&mut self, ui: &mut egui::Ui, idx: usize) {
        let (rating, id) = (self.puzzles[idx].rating, self.puzzles[idx].id.clone());
        let text_moves = train::solution(&self.puzzles[idx]);
        let mut open = None;
        card(ui, |ui| {
            ui.label(semi(tl("Solução"), 15.0));
            ui.add(egui::Label::new(med(text_moves, 15.0).color(GOLD)).wrap());
            if rating == 0 { return; }
            if self.mvs.len() > 1 {
                let (san, why, _) = explain(self.pos_at(1), &self.mvs[1]);
                ui.add_space(2.0);
                ui.add(egui::Label::new(text(format!("{san}: {why}"), 14.0, TEXT2)).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                for t in train::shown_themes(&self.puzzles[idx].themes) {
                    let lesson = LESSONS.iter().position(|l| matches!(l.practice, Practice::Puzzles(x, _) if x == t));
                    let chip = egui::Button::new(text(train::theme_name(t).unwrap_or(t), 13.0, if lesson.is_some() { GOLD } else { TEXT2 })).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, if lesson.is_some() { GOLD_LINE } else { LINE2 })).corner_radius(14.0).min_size(Vec2::new(0.0, 28.0));
                    let resp = ui.add(chip);
                    if let Some(l) = lesson && resp.on_hover_text(tl("Abrir a lição")).clicked() { open = Some(l); }
                }
            });
            ui.add_space(4.0);
            ui.label(text(tr!("Puzzle {} do Lichess, rating {}", id, rating), 12.5, MUTED));
        });
        if let Some(l) = open { self.open_lesson(l); }
    }

    /// The last ten results, the numbers and the rating.
    fn puzzle_stats(&self, ui: &mut egui::Ui) {
        let pr = &self.progress;
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        let h = &pr.history;
        let n = h.len().saturating_sub(1).min(10);
        for k in 0..10 {
            let q = Rect::from_min_size(Pos2::new(r.left() + k as f32 * 27.0, r.top()), Vec2::splat(22.0));
            if k >= n { ui.painter().rect_filled(q, 4.0, CARD); continue; }
            let i = h.len() - n + k;
            let ok = h[i] > h[i - 1];
            ui.painter().rect_filled(q, 4.0, if ok { Color32::from_rgb(93, 135, 52) } else { Color32::from_rgb(140, 58, 45) });
            if ok { ui.painter().line(vec![q.min + Vec2::new(6.0, 11.5), q.min + Vec2::new(9.5, 15.0), q.min + Vec2::new(16.0, 7.5)], Stroke::new(2.0, CREAM)); } else { ico(ui.painter(), Ico::Cross, q.center(), 11.0, CREAM); }
        }
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::hover());
        for (i, (v, l)) in [(pr.streak, tl("seguidos")), (pr.best_streak, tl("melhor série")), (pr.solved, tl("resolvidos"))].into_iter().enumerate() {
            let x = r.left() + r.width() * i as f32 / 3.0;
            ui.painter().text(Pos2::new(x, r.top() + 12.0), egui::Align2::LEFT_CENTER, v.to_string(), f_semi(20.0), CREAM);
            ui.painter().text(Pos2::new(x, r.top() + 34.0), egui::Align2::LEFT_CENTER, l, f_text(12.5), MUTED);
        }
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::hover());
        ui.painter().rect_filled(r, 5.0, CARD);
        ui.painter().text(r.min + Vec2::new(12.0, 21.0), egui::Align2::LEFT_CENTER, format!("{:.0}", pr.rating), f_semi(22.0), GOLD);
        ui.painter().text(r.min + Vec2::new(12.0, 44.0), egui::Align2::LEFT_CENTER, tl("o teu rating"), f_text(12.5), MUTED);
        spark(ui.painter(), Rect::from_min_max(Pos2::new(r.left() + 112.0, r.top() + 10.0), r.max - Vec2::splat(12.0)), &train::rating_series(h));
    }

    // ---------- Aprender ----------

    /// The path of the lessons and, beside it, the one chosen.
    pub(crate) fn learn_page(&mut self, ui: &mut egui::Ui, content: Rect) {
        let next = self.next_lesson();
        let arrived = self.preview.is_none();
        let sel = *self.learn_sel.get_or_insert(next.unwrap_or(0));
        let side = 352.0;
        let left = content.left() + if content.width() > 1000.0 { 40.0 } else { 24.0 };
        let panel = Rect::from_min_max(Pos2::new(content.right() - side - if content.width() > 1000.0 { 50.0 } else { 24.0 }, content.top() + 30.0), content.max - Vec2::new(30.0, 16.0));
        let p = ui.painter().clone();
        let t = p.text(Pos2::new(left, content.top() + 50.0), egui::Align2::LEFT_CENTER, tl("Aprender"), f_semi(30.0), CREAM);
        p.text(Pos2::new(t.right() + 16.0, content.top() + 54.0), egui::Align2::LEFT_CENTER, tr!("{} de {} lições concluídas", self.lessons_done(), LESSONS.len()), f_text(15.0), TEXT2);

        // where everything is, from the top of the path
        let room = Rect::from_min_max(Pos2::new(content.left(), content.top() + 126.0), Pos2::new(panel.left() - 16.0, content.bottom()));
        let mid = (left - content.left() + room.width()) / 2.0 - 60.0;
        let mut y = 24.0 + 23.0;
        let mut spots: Vec<(Vec2, Option<usize>, usize)> = vec![]; // place, lesson (None = the sign), chapter
        for (c, (group, _)) in CHAPTERS.iter().enumerate() {
            let list: Vec<usize> = (0..LESSONS.len()).filter(|&l| LESSONS[l].group == *group).collect();
            spots.push((Vec2::new(mid, y), None, c));
            let bend = if list.len() > 4 { (list.len() as f32 / 6.0).ceil().max(2.0) } else { 1.0 } * if c % 2 == 0 { 1.0 } else { -1.0 };
            for (i, &l) in list.iter().enumerate() {
                y += if i == 0 { 92.0 } else { 104.0 };
                spots.push((Vec2::new(mid + 150.0 * (std::f32::consts::PI * bend * (i + 1) as f32 / (list.len() + 1) as f32).sin(), y), Some(l), c));
            }
            y += 116.0;
        }
        let height = y - 50.0;

        // shortcuts to the chapters
        let mut jump = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(left, content.top() + 80.0), Vec2::new(room.right() - left, 36.0))), |ui| ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (c, (name, _)) in CHAPTERS.iter().enumerate() {
                let tw = ui.painter().layout_no_wrap(tl(name).into(), f_med(13.5), TEXT2).size().x;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(tw + 22.0, 32.0), Sense::click());
                let on = LESSONS[sel].group == *name;
                if on || resp.hovered() { ui.painter().rect_filled(r, 5.0, if on { FACE } else { CARD }); }
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tl(name), f_med(13.5), if on { CREAM } else { TEXT2 });
                if named(resp, tl(name)).clicked() { jump = Some(c); }
            }
        }));
        let mut pick = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            ui.set_clip_rect(room);
            let mut area = egui::ScrollArea::vertical().id_salt("path").auto_shrink([false, false]);
            let at = |i: usize| (spots[i].0.y - 47.0).max(0.0);
            if arrived { area = area.vertical_scroll_offset((spots.iter().find(|s| s.1 == Some(sel)).map_or(0.0, |s| s.0.y) - room.height() * 0.42).clamp(0.0, (height - room.height()).max(0.0))); }
            if let Some(c) = jump { area = area.vertical_scroll_offset(at(spots.iter().position(|s| s.2 == c).unwrap())); pick = spots.iter().find(|s| s.2 == c && s.1.is_some()).and_then(|s| s.1); }
            area.show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
                let p = ui.painter().clone();
                let pos = |i: usize| all.min + spots[i].0;
                // the road: a wide dark one, and in gold as far as it has been walked
                let here = next.map_or(spots.len() - 1, |l| spots.iter().position(|s| s.1 == Some(l)).unwrap());
                let road = |to: usize| -> Vec<Pos2> { (0..to).flat_map(|i| { let (a, b) = (pos(i), pos(i + 1)); (0..12).map(move |k| {
                    let t = k as f32 / 12.0;
                    let e = t * t * (3.0 - 2.0 * t); // straight down at every stop
                    Pos2::new(a.x + (b.x - a.x) * (0.6 * t + 0.4 * e), a.y + (b.y - a.y) * t)
                }) }).chain([pos(to)]).collect() };
                p.add(egui::Shape::line(road(spots.len() - 1), Stroke::new(22.0, Color32::from_rgb(52, 49, 44))));
                if here > 0 { p.add(egui::Shape::line(road(here), Stroke::new(8.0, GOLD))); }
                for (i, (_, lesson, c)) in spots.iter().enumerate() {
                    let o = pos(i);
                    if !ui.is_rect_visible(Rect::from_center_size(o, Vec2::splat(120.0))) { continue; }
                    let Some(l) = *lesson else {
                        let of: Vec<usize> = (0..LESSONS.len()).filter(|&l| LESSONS[l].group == CHAPTERS[*c].0).collect();
                        let n = format!("{}/{}", of.iter().filter(|&&l| self.lesson_done(l)).count(), of.len());
                        let (a, b) = (p.layout_no_wrap(tl(CHAPTERS[*c].0).into(), f_semi(17.0), CREAM), p.layout_no_wrap(n, f_med(14.0), TEXT2));
                        let r = Rect::from_center_size(o, Vec2::new(a.size().x + b.size().x + 78.0, 46.0));
                        p.rect_filled(r, 5.0, CARD);
                        self.pic(&p, CHAPTERS[*c].1, Rect::from_center_size(Pos2::new(r.left() + 27.0, o.y), Vec2::splat(32.0)));
                        let x = r.left() + 52.0;
                        let aw = a.size().x;
                        p.galley(Pos2::new(x, o.y - a.size().y / 2.0), a, CREAM);
                        p.galley(Pos2::new(x + aw + 9.0, o.y - b.size().y / 2.0), b, TEXT2);
                        continue;
                    };
                    let r = Rect::from_center_size(o, Vec2::splat(82.0));
                    let resp = named(ui.interact(r.union(Rect::from_min_size(r.min, Vec2::new(230.0, 82.0))), egui::Id::unique(("lesson", l)), Sense::click()), tl(LESSONS[l].title));
                    let (done, started) = (self.lesson_done(l), self.lesson_count(l) > 0 || next == Some(l));
                    let pale = l % 2 == 0;
                    p.rect_filled(r, 12.0, if done || started { if pale { light() } else { dark() } } else if pale { Color32::from_rgb(69, 65, 59) } else { Color32::from_rgb(59, 56, 50) });
                    if sel == l { p.rect_stroke(r.expand(4.0), 15.0, Stroke::new(3.0, GOLD), egui::StrokeKind::Middle); }
                    if next == Some(l) { self.mascot(&p, "m-feliz", Rect::from_center_size(o - Vec2::new(0.0, 5.0), Vec2::splat(92.0))); }
                    else { p.image(self.piece(shakmaty::Piece { color: Color::White, role: lesson_role(l) }), Rect::from_center_size(o, Vec2::splat(62.0)), UV, if done || started { Color32::WHITE } else { Color32::from_white_alpha(if resp.hovered() { 170 } else { 105 }) }); }
                    if done {
                        let c = r.right_top() + Vec2::new(-4.0, 4.0);
                        p.circle_filled(c, 10.0, POS);
                        p.line(vec![c + Vec2::new(-4.5, 0.5), c + Vec2::new(-1.0, 4.0), c + Vec2::new(5.0, -3.5)], Stroke::new(2.0, CREAM));
                    }
                    p.text(Pos2::new(r.right() + 18.0, o.y), egui::Align2::LEFT_CENTER, tl(LESSONS[l].title), f_med(16.0), if sel == l { GOLD } else if done || started || resp.hovered() { CREAM } else { TEXT2 });
                    if resp.double_clicked() { self.open_lesson(l); } else if resp.clicked() { pick = Some(l); }
                }
            });
        });
        if let Some(l) = pick { self.learn_sel = Some(l); }
        if self.lesson.is_none() { ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(panel.min + Vec2::new(0.0, 26.0), Vec2::new(side, panel.height() - 26.0))), |ui| self.lesson_card(ui, pick.unwrap_or(sel))); }
    }

    /// What the lesson chosen on the path is about.
    fn lesson_card(&mut self, ui: &mut egui::Ui, l: usize) {
        if self.preview.as_ref().is_none_or(|p| p.0 != l) { let (line, pos, marks) = self.lesson_preview(l); self.preview = Some((l, line, pos, marks, self.time + 0.4)); }
        let n = self.lesson_count(l);
        let (done, practice) = (self.lesson_done(l), matches!(LESSONS[l].practice, Practice::Puzzles(..)));
        self.coach(ui, "p-explica", |ui| {
            bubble_title(ui, None, tl(LESSONS[l].title));
            let first = tl(LESSONS[l].text).split("\n\n").next().unwrap_or("");
            ui.add(egui::Label::new(egui::RichText::new(first).size(14.5)).wrap());
            if done { bubble_tag(ui, tl("Lição concluída")); } else if practice && n > 0 { bubble_tag(ui, &tr!("{} de {} puzzles resolvidos", n, goal(l))); }
        });
        ui.add_space(12.0);
        let s = ui.available_width().min((ui.available_height() - 70.0).max(160.0));
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(s), Sense::click());
        let Some((_, line, pos, marks, t0)) = self.preview.take() else { return };
        if line.is_empty() { self.mini_board(&ui.painter_at(r), r, &pos, pos.turn() == Color::Black, None, &marks); }
        else { let flip = line.len() % 2 == 0; self.replay(&ui.painter_at(r), r, &line, self.time - t0, 1.0, flip); }
        self.preview = Some((l, line, pos, marks, t0));
        ui.add_space(14.0);
        let go = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let go = gold_btn(ui, if done { tl("Rever a lição") } else if n > 0 { tl("Continuar a lição") } else { tl("Começar a lição") }, None, Vec2::new(s - 116.0, 48.0));
            if dark_btn(ui, tl("Praticar"), None, Vec2::new(106.0, 48.0), false) { self.lesson = Some(l); self.start_practice(l); }
            go
        }).inner;
        if go || resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.open_lesson(l); }
    }

    /// Moves shown one after another on a small board (`every` seconds each), once: at the end it stays on the last position.
    pub(crate) fn replay(&mut self, p: &egui::Painter, r: Rect, line: &[(Chess, Move, String)], age: f64, every: f64, flipped: bool) {
        const SLIDE: f64 = 0.24;
        let end = line.len() as f64 * every;
        let age = if motion::on() { age } else { end };
        let i = ((age / every).floor().max(0.0) as usize).min(line.len() - 1);
        let t = age - i as f64 * every;
        let (before, m, _) = &line[i];
        let squares = |m: &Move| m.from().map(|f| (f, dest(m)));
        if age < 0.0 {
            p.ctx().request_repaint_after(std::time::Duration::from_secs_f64(-age));
            return self.mini_board(p, r, before, flipped, None, &[]);
        }
        let after = before.clone().play(m.clone()).unwrap();
        if t >= SLIDE {
            if age < end { p.ctx().request_repaint_after(std::time::Duration::from_secs_f64(every - t)); }
            return self.mini_board(p, r, &after, flipped, squares(m), &[]);
        }
        p.ctx().request_repaint();
        // the board without what moves, then the pieces on their way
        let k = motion::ease_slide((t / SLIDE) as f32);
        let mut trips: Vec<(Square, Square)> = squares(m).into_iter().collect();
        if let Move::Castle { rook, king } = m { trips.push((*rook, Square::from_coords(if rook > king { shakmaty::File::F } else { shakmaty::File::D }, rook.rank()))); }
        let cell = r.width() / 8.0;
        let at = |s: Square| { let (f, k) = (u32::from(s.file()) as f32, u32::from(s.rank()) as f32); r.min + Vec2::new(if flipped { 7.0 - f } else { f }, if flipped { k } else { 7.0 - k }) * cell };
        self.draw_board(p, r);
        if let Some((a, b)) = squares(m) { for q in [a, b] { p.rect_filled(Rect::from_min_size(at(q), Vec2::splat(cell)), 0.0, skin::highlight()); } }
        for (s, pc) in before.board().clone() { if !trips.iter().any(|t| t.0 == s) { p.image(self.piece(pc), Rect::from_min_size(at(s), Vec2::splat(cell)), UV, Color32::WHITE); } }
        for (a, b) in trips { if let Some(pc) = before.board().piece_at(a) { p.image(self.piece(pc), Rect::from_min_size(at(a) + (at(b) - at(a)) * k, Vec2::splat(cell)), UV, Color32::WHITE); } }
    }

    /// The panel of an open lesson: the text, step by step, or its practice.
    pub(crate) fn lesson_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        if matches!(self.mode, Mode::Puzzle(_)) { return self.puzzle_panel(ui, rect); }
        if matches!(self.mode, Mode::Drill(_)) { return self.drill_panel(ui, rect); }
        let Some(l) = self.lesson else { return };
        let lesson = &LESSONS[l];
        let (back, rest) = self.panel_head(ui, rect, "learn", tl(lesson.title), true);
        if back { return self.leave_lesson(); }
        let done = self.lesson_done(l);
        if done { ico(ui.painter(), Ico::CheckCircle, Pos2::new(rect.right() - 24.0, rect.top() + 24.0), 20.0, POS); }
        let parts: Vec<&str> = tl(lesson.text).split("\n\n").collect();
        let step = self.step.min(parts.len() - 1);
        let last = step + 1 == parts.len();
        let group: Vec<usize> = (0..LESSONS.len()).filter(|&k| LESSONS[k].group == lesson.group).collect();
        let what = match lesson.practice {
            Practice::Puzzles(..) => tr!("Resolve {} puzzles deste tema, sem erros nem dicas.", goal(l)),
            Practice::Endgame(_, Goal::Mate) => tl("Joga contra a engine, que defende o melhor que sabe, até dares mate.").into(),
            Practice::Endgame(_, Goal::Promote) => tl("Joga contra a engine até promoveres o peão.").into(),
            Practice::Line(..) => tl("Joga a abertura toda de memória, sem erros nem dicas.").into(),
        };
        let face = if step == self.example_step(l) && step > 0 { "p-truque" } else if last && step > 0 { "p-ideia" } else { "p-explica" };
        let to = std::cell::Cell::new(None); // the part asked for, by the dots or the buttons
        self.panel_parts(ui, rest, ("lesson", l), 72.0, &mut |s, ui| {
            ui.label(text(tr!("{}, lição {} de {}", tl(lesson.group), group.iter().position(|&k| k == l).unwrap_or(0) + 1, group.len()), 13.0, MUTED));
            ui.add_space(8.0);
            s.coach(ui, face, |ui| ui.add(egui::Label::new(egui::RichText::new(parts[step]).size(15.0)).wrap()));
            ui.add_space(12.0);
            if parts.len() > 1 {
                // one dot per part: a click goes there
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
                let x0 = r.center().x - (parts.len() as f32 - 1.0) * 11.0;
                for k in 0..parts.len() {
                    let c = Pos2::new(x0 + k as f32 * 22.0, r.center().y);
                    let resp = ui.interact(Rect::from_center_size(c, Vec2::new(22.0, 18.0)), egui::Id::unique(("dot", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if k == step { ui.painter().rect_filled(Rect::from_center_size(c, Vec2::new(18.0, 7.0)), 3.5, GOLD); } else { ui.painter().circle_filled(c, 3.5, if resp.hovered() { TEXT2 } else { Color32::from_rgb(98, 95, 90) }); }
                    if resp.clicked() { to.set(Some(k)); }
                }
                ui.add_space(10.0);
            }
            if last {
                card(ui, |ui| {
                    ui.label(semi(tl("Prática"), 15.0));
                    ui.add(egui::Label::new(text(&what, 14.0, TEXT2)).wrap());
                });
            }
        }, &mut |s, ui| {
            let w = ui.available_width();
            if !last { if gold_btn(ui, tl("Continuar"), None, Vec2::new(w, 46.0)) { to.set(Some(step + 1)); } return; }
            ui.horizontal(|ui| {
                if parts.len() > 1 && dark_btn(ui, tl("Rever"), None, Vec2::new(110.0, 46.0), false) { to.set(Some(0)); }
                if gold_btn(ui, tl("Praticar"), None, Vec2::new(ui.available_width(), 46.0)) { s.start_practice(l); }
            });
        });
        if let Some(k) = to.get() { self.lesson_step(k); }
    }

    /// An endgame played against the engine.
    fn drill_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Mode::Drill(d) = &self.mode else { return };
        let (l, goal, done, hints) = (d.lesson, d.goal, d.done, d.hints);
        let (back, rest) = self.panel_head(ui, rect, "learn", tl(LESSONS[l].title), true);
        if back { return self.open_lesson(l); }
        let (face, title, line) = match done {
            Some(true) => ("p-festa", tl("Conseguiste!").to_string(), tl("Lição concluída.")),
            Some(false) => ("p-surpresa", tl("Empate.").into(), if self.pos.is_stalemate() { tl("Afogamento: o rei não tinha lances e não estava em xeque. Deixa-lhe sempre uma casa até ao mate.") } else { tl("Já não há material para ganhar.") }),
            None => (if hints { "p-truque" } else if self.thinking { "p-pensa" } else { "p-serio" }, self.status(), tl("A engine defende o melhor que sabe.")),
        };
        let tip = self.hints.first().filter(|_| hints && done.is_none()).map(|h| tr!("Sugestão: {}  ({})", h.san, h.ev));
        self.panel_parts(ui, rest, "drill", 118.0, &mut |s, ui| {
            ui.add(egui::Label::new(med(if goal == Goal::Mate { tl("Objetivo: dar xeque-mate.") } else { tl("Objetivo: levar o peão até à promoção.") }, 14.5).color(GOLD)).wrap());
            ui.add_space(8.0);
            s.coach(ui, face, |ui| {
                bubble_title(ui, None, &title);
                ui.add(egui::Label::new(egui::RichText::new(line).size(14.5)).wrap());
                if let Some(t) = &tip { bubble_tag(ui, t); }
            });
        }, &mut |s, ui| {
            let w = ui.available_width();
            ui.horizontal(|ui| {
                let size = Vec2::new((w - 16.0) / 3.0, 40.0);
                if dark_btn(ui, tl("Desfazer"), None, size, false) { if let Mode::Drill(d) = &mut s.mode { d.done = None; } s.undo(); }
                if dark_btn(ui, tl("Recomeçar"), None, size, false) { s.start_practice(l); }
                if dark_btn(ui, if hints { tl("Sem ajuda") } else { tl("Ajuda") }, None, size, hints) { if let Mode::Drill(d) = &mut s.mode { d.hints = !d.hints; } s.request_hints(); }
            });
            let next = (done == Some(true)).then(|| s.next_lesson()).flatten();
            let pressed = if next.is_some() { gold_btn(ui, tl("Próxima lição"), None, Vec2::new(w, 42.0)) } else { dark_btn(ui, tl("Voltar à lição"), None, Vec2::new(w, 40.0), false) };
            if pressed { s.open_lesson(next.unwrap_or(l)); }
        });
    }
}

/// The small print under the buttons of a panel.
fn text_(t: &str) -> egui::RichText { text(t, 12.5, MUTED) }
