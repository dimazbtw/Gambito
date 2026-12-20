//! Definições: the sections on the left, one long page on the right.
use crate::i18n::tl;
use crate::skin::option_frame;
use crate::*;

pub(crate) const SECTIONS: [(&str, &str); 9] = [("s-language", "Geral"), ("s-board", "Tabuleiro e peças"), ("s-sound", "Som e movimento"), ("s-opponent", "Adversário"), ("s-hints", "Sugestões"),
    ("analyse", "Análise das partidas"), ("s-engines", "Engines"), ("mark", "Sobre o Gambito"), ("s-updates", "Atualizações")];

/// What the sample board can show: a name, the position and the move.
pub(crate) const DEMOS: [(&str, &str, &str); 4] = [
    ("Xeque", "rnbqkbnr/ppp2ppp/3p4/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3", "Bb5+"),
    ("Roque", "rnbqk2r/ppp1bppp/3p1n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 5", "O-O"),
    ("Promoção", "8/4P1k1/8/8/8/2K5/8/8 w - - 0 1", "e8=Q"),
    ("Xeque-mate", "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4", "Qxf7#"),
];

/// A setting: its name and what it does on the left, its control on the right.
fn row(ui: &mut egui::Ui, label: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let h = if help.is_empty() { 20.0 } else { 20.0 + ui.painter().layout(help.into(), f_text(13.5), MUTED, w * 0.56).size().y };
    let full = (h + 18.0).max(58.0);
    ui.horizontal(|ui| {
        ui.set_min_height(full);
        ui.vertical(|ui| {
            ui.set_max_width(w * 0.56);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space((full - h) / 2.0);
            ui.label(med(label, 14.5));
            if !help.is_empty() { ui.add(egui::Label::new(text(help, 13.5, MUTED)).wrap()); }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
}

/// Buttons to choose one of a few. Returns the one just clicked. (Laid out from the right, so they come reversed.)
fn choices(ui: &mut egui::Ui, names: &[&str], cur: usize) -> Option<usize> {
    let mut pick = None;
    for (k, name) in names.iter().enumerate().rev() {
        let w = ui.painter().layout_no_wrap(name.to_string(), f_med(14.0), CREAM).size().x + 30.0;
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
        option_frame(ui.painter(), r, k == cur, resp.hovered());
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *name, f_med(14.0), if k == cur { GOLD } else { CREAM });
        if named(resp, name).clicked() { pick = Some(k); }
    }
    pick
}

fn pick_engine(ui: &mut egui::Ui, id: &str, engines: &[EngineEntry], cur: &mut usize) {
    egui::ComboBox::from_id_salt(id).width(220.0).selected_text(engines[*cur].name.as_str()).show_ui(ui, |ui| for (i, e) in engines.iter().enumerate() { ui.selectable_value(cur, i, e.name.as_str()); });
}

impl App {
    pub(crate) fn settings_page(&mut self, ui: &mut egui::Ui, content: Rect) {
        let nav_w = 210.0;
        let w = (content.width() - nav_w - 110.0).min(800.0);
        let x = content.left() + ((content.width() - nav_w - 40.0 - w) / 2.0).max(16.0).floor();
        let nav = Rect::from_min_size(Pos2::new(x, content.top() + 104.0), Vec2::new(nav_w, SECTIONS.len() as f32 * 42.0));
        let count = if update::available() { SECTIONS.len() } else { SECTIONS.len() - 1 };
        let p = ui.painter().clone();
        for (k, (icon, name)) in SECTIONS.iter().take(count).enumerate() {
            let r = Rect::from_min_size(nav.min + Vec2::new(0.0, k as f32 * 42.0), Vec2::new(nav_w, 40.0));
            let resp = named(ui.interact(r, egui::Id::unique(("set_nav", k)), Sense::click()), tl(name));
            let on = self.settings_on == k;
            if on || resp.hovered() { p.rect_filled(r, 5.0, if on { CARD } else { Color32::from_white_alpha(8) }); }
            self.icon(&p, icon, Rect::from_center_size(Pos2::new(r.left() + 23.0, r.center().y), Vec2::splat(25.0)), &resp);
            p.text(Pos2::new(r.left() + 46.0, r.center().y), egui::Align2::LEFT_CENTER, tl(name), f_med(14.5), if on { CREAM } else { TEXT2 });
            if resp.clicked() { self.settings_at = Some(k); }
        }
        let body = Rect::from_min_max(Pos2::new(nav.right() + 40.0, content.top()), content.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(w);
                ui.add_space(30.0);
                ui.label(semi(tl("Definições"), 30.0));
                ui.add_space(8.0);
                let at = self.settings_at.take();
                let mut on = 0;
                for (k, (icon, name)) in SECTIONS.iter().enumerate().take(count) {
                    ui.add_space(26.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::hover());
                    let p = ui.painter().clone();
                    self.pic(&p, icon, Rect::from_min_size(r.min, Vec2::splat(34.0)));
                    p.text(Pos2::new(r.left() + 48.0, r.top() + 17.0), egui::Align2::LEFT_CENTER, tl(name), f_semi(20.0), CREAM);
                    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE2));
                    if at == Some(k) { ui.scroll_to_rect(r.expand2(Vec2::new(0.0, 26.0)), Some(egui::Align::TOP)); }
                    if r.top() < body.top() + 180.0 { on = k; }
                    ui.add_space(4.0);
                    self.settings_section(ui, k);
                }
                // short last sections cannot reach the top: at the very end, the one asked for stays lit
                if at.is_some() { self.settings_on = at.unwrap(); } else if ui.input(|i| i.smooth_scroll_delta.y != 0.0 || i.pointer.primary_down() && i.pointer.delta() != Vec2::ZERO) { self.settings_on = on; }
                ui.add_space(body.height() * 0.4);
            });
        });
    }

    fn settings_section(&mut self, ui: &mut egui::Ui, k: usize) {
        let save = |k: &str, v: serde_json::Value| i18n::save_setting(k, v);
        match k {
            0 => row(ui, tl("Língua"), tl("Na primeira vez, segue a do Windows."), |ui| {
                let names: Vec<&str> = i18n::LANGS.iter().map(|l| l.1).collect();
                if let Some(l) = choices(ui, &names, i18n::lang()) { i18n::set(l); self.msg.clear(); self.request_hints(); }
            }),
            1 => self.look_picker(ui),
            2 => {
                let mut hear = None;
                row(ui, tl("Sons"), tl("Lances, capturas, xeques, fim da partida e respostas certas ou erradas."), |ui| {
                    let mut on = sound::on();
                    if toggle(ui, &mut on) { sound::set_on(on); save("sound", on.into()); if on { hear = Some(sound::Snd::Move); } }
                });
                let names: Vec<&str> = sound::PACKS.iter().map(|p| tl(p.name)).collect();
                ui.add_enabled_ui(sound::on(), |ui| {
                    row(ui, tl("Som das peças"), "", |ui| if let Some(k) = choices(ui, &names, sound::pack()) { sound::set_pack(k); save("sounds", k.into()); hear = Some(sound::Snd::Move); });
                    row(ui, tl("Volume"), "", |ui| {
                        if dark_btn(ui, tl("Ouvir"), None, Vec2::new(70.0, 32.0), false) { hear = Some(sound::Snd::Capture); }
                        let mut vol = sound::volume();
                        ui.add_sized(Vec2::new(30.0, 20.0), egui::Label::new(med(vol.to_string(), 14.0)));
                        let r = gold_slider(ui, &mut vol, 0..=100, 1.0, 200.0);
                        if vol != sound::volume() { sound::set_volume(vol); }
                        if r.drag_stopped() || r.changed() && !r.dragged() { hear = Some(sound::Snd::Move); save("volume", vol.into()); }
                    });
                });
                row(ui, tl("Animações"), tl("Movimento suave nos ecrãs, botões e peças. Desliga para reduzir o movimento."), |ui| {
                    let mut on = motion::on();
                    if toggle(ui, &mut on) { motion::set_on(on); save("motion", on.into()); }
                });
                if let Some(s) = hear { sound::play(s); }
            }
            3 => {
                row(ui, tl("Contra quem"), if self.human { tl("Joga, e também erra, como uma pessoa do Elo que escolheres. Ainda em fase inicial.") } else { tl("Joga o melhor que sabe, dentro do Elo que escolheres.") }, |ui|
                    if let Some(k) = choices(ui, &[tl("Humano"), tl("Engine")], !self.human as usize) && self.human != (k == 0) { self.set_human(k == 0); });
                if !self.human { row(ui, tl("Engine"), "", |ui| {
                    let mut k = self.opp;
                    pick_engine(ui, "opp", &self.engines, &mut k);
                    if k != self.opp {
                        self.opp = k;
                        self.spawn_player();
                        self.msg.clear();
                        if self.thinking { self.after_move(); }
                    }
                }); }
                row(ui, tl("Força (Elo)"), if self.human { tl("De 1000 a 2200, na escala do Lichess.") } else { tl("De 1000 a 2600.") }, |ui| {
                    ui.add_sized(Vec2::new(40.0, 20.0), egui::Label::new(med(self.elo.to_string(), 14.5).color(GOLD)));
                    let max = self.opp_max();
                    if gold_slider(ui, &mut self.elo, 1000..=max, 50.0, 200.0).changed() { save("elo", self.elo.into()); }
                });
                row(ui, tl("Jogar os dois lados"), tl("Sem engine: tu moves as brancas e as pretas."), |ui| if toggle(ui, &mut self.both) { self.thinking = false; self.after_move(); });
            }
            4 => {
                row(ui, tl("Mostrar sugestões"), tl("As três melhores jogadas da engine, ou as três que as pessoas mais jogam."), |ui| if toggle(ui, &mut self.hints_on) { save("hints_on", self.hints_on.into()); self.request_hints(); });
                row(ui, tl("Engine das sugestões"), tl("A força ajusta-se no próprio painel de sugestões."), |ui| {
                    let mut k = self.ana;
                    pick_engine(ui, "ana", &self.engines, &mut k);
                    if k != self.ana { self.ana = k; self.spawn_analyst(); self.msg.clear(); self.request_hints(); }
                });
            }
            5 => {
                let (mut e, mut l) = self.rev;
                row(ui, tl("Engine da análise"), tl("Cada engine tem o seu estilo: a mesma jogada pode ser brilhante para uma e boa para outra."), |ui| pick_engine(ui, "rev", &self.engines, &mut e));
                let names: Vec<&str> = engine::LEVELS.iter().map(|x| tl(x.0)).collect();
                row(ui, tl("Profundidade"), &tr!("Vê até {} lances à frente. Quanto mais fundo, mais certa é a nota de cada lance, e mais tempo demora.", engine::LEVELS[l].1), |ui| if let Some(k) = choices(ui, &names, l) { l = k; });
                if (e, l) != self.rev { self.save_reviewer(e, l); }
                ui.add(egui::Label::new(text(tl("As partidas analisadas ficam guardadas neste computador e abrem logo da próxima vez."), 13.5, MUTED)).wrap());
            }
            6 => {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for e in &self.engines { egui::Frame::new().fill(CARD).corner_radius(5.0).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| ui.label(med(e.name.as_str(), 14.0))); }
                });
                let missing: Vec<&str> = engine::known().iter().filter(|k| !engine::path(k).exists()).map(|k| k.name).collect();
                if !missing.is_empty() { ui.add_space(6.0); ui.add(egui::Label::new(text(tr!("Não instaladas: {}. Volta a correr o instalador para as juntar.", missing.join(", ")), 13.5, MUTED)).wrap()); }
                ui.add_space(12.0);
                if dark_btn(ui, tl("Adicionar engine UCI…"), None, Vec2::new(200.0, 40.0), false) && let Some(p) = rfd::FileDialog::new().add_filter("engine", &["exe"]).pick_file() { self.add_engine(p); }
            }
            7 => row(ui, &tr!("Versão {}", update::VERSION), tl("Gratuito, sem anúncios, sem conta e de código aberto (GPL-3.0)."), |ui| {
                if dark_btn(ui, tl("Copiar versão"), None, Vec2::new(130.0, 38.0), false) { ui.ctx().copy_text(format!("Gambito {}", update::VERSION)); self.notify(0, tl("Versão copiada.")); }
            }),
            _ => {
                row(ui, tl("Procurar atualizações automaticamente"), tl("Uma vez por dia, no GitHub. Só é enviado o pedido da versão mais recente."), |ui| { let mut on = update::auto(); if toggle(ui, &mut on) { update::set_auto(on); } });
                let st = self.upd();
                row(ui, &tr!("Versão {}", update::VERSION), match &st {
                    Upd::Checking => tl("A procurar…"),
                    Upd::Latest => tl("Tens a versão mais recente."),
                    Upd::Found(_) | Upd::Getting(_) | Upd::Restarting => tl("Há uma versão nova: usa o botão Atualizar no menu."),
                    Upd::Failed(_) => tl("Não consegui ver se há versão nova."),
                    Upd::Idle => "",
                }, |ui| if dark_btn(ui, tl("Procurar agora"), None, Vec2::new(130.0, 38.0), false) && !matches!(st, Upd::Checking | Upd::Getting(_) | Upd::Restarting) { self.check_update(true); });
            }
        }
    }

    /// Who reviews the games from now on, kept for the next time.
    pub(crate) fn save_reviewer(&mut self, engine: usize, level: usize) {
        i18n::save_setting("review_engine", serde_json::json!(self.engines[engine].name));
        i18n::save_setting("review_depth", serde_json::json!(level));
        self.set_reviewer(engine, level);
    }

    /// The look: a theme with one click, or board and pieces on their own, with a board that shows it.
    fn look_picker(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let side = if w > 640.0 { 320.0 } else { 0.0 };
        let (mut board, mut set, mut pack) = (skin::board(), skin::set(), sound::pack());
        let knight = shakmaty::Piece { color: Color::White, role: Role::Knight };
        let king = shakmaty::Piece { color: Color::Black, role: Role::King };
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.vertical(|ui| {
                ui.set_width(w - side - 24.0);
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                // two squares of the board with a piece of each colour
                let option = |s: &mut App, ui: &mut egui::Ui, b: usize, set: usize, name: &str, on: bool| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(104.0, 88.0), Sense::click());
                    let p = ui.painter().clone();
                    option_frame(&p, r, on, resp.hovered());
                    let view = Rect::from_min_size(r.min + Vec2::splat(8.0), Vec2::new(88.0, 44.0));
                    s.draw_swatch(&ui.painter_at(view), Rect::from_min_size(view.min, Vec2::splat(88.0)), b, 4);
                    for (i, pc) in [knight, king].into_iter().enumerate() { s.draw_sample(&p, Rect::from_min_size(view.min + Vec2::new(44.0 * i as f32, 0.0), Vec2::splat(44.0)), set, pc); }
                    p.text(Pos2::new(r.center().x, r.bottom() - 18.0), egui::Align2::CENTER_CENTER, name, f_med(13.5), if on { GOLD } else { CREAM });
                    named(resp, name).clicked()
                };
                ui.label(med(tl("Temas"), 14.5));
                ui.horizontal_wrapped(|ui| for (name, b, s, snd) in skin::THEMES {
                    if option(self, ui, b, s, tl(name), (board, set, pack) == (b, s, snd)) { (board, set, pack) = (b, s, snd); }
                });
                ui.add_space(8.0);
                ui.label(med(tl("Tabuleiro"), 14.5));
                ui.horizontal_wrapped(|ui| for k in 0..skin::BOARDS.len() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                    self.draw_swatch(ui.painter(), r, k, 5);
                    if board == k || resp.hovered() { ui.painter().rect_stroke(r, 5.0, Stroke::new(if board == k { 3.0 } else { 1.0 }, if board == k { GOLD } else { CREAM }), egui::StrokeKind::Outside); }
                    if named(resp, tl(skin::BOARDS[k].name)).on_hover_text(tl(skin::BOARDS[k].name)).clicked() { board = k; }
                });
                ui.add_space(8.0);
                ui.label(med(tl("Peças"), 14.5));
                ui.horizontal_wrapped(|ui| for k in 0..skin::SET_COUNT { if option(self, ui, board, k, tl(skin::set_name(k)), set == k) { set = k; } });
            });
            if side == 0.0 { return; }
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(side);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                let (k, t0) = self.demo;
                let start: Chess = DEMOS[k].1.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
                let m = DEMOS[k].2.parse::<SanPlus>().unwrap().san.to_move(&start).unwrap();
                let after = start.clone().play(m.clone()).unwrap();
                let age = self.time - t0;
                let p = ui.painter_at(r);
                self.demo_board(&p, r, &start, &m, &after, age);
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                    for (i, (name, _, _)) in DEMOS.iter().enumerate() {
                        if ui.add(egui::Button::new(text(tl(name), 13.0, TEXT2)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, LINE2)).corner_radius(15.0).min_size(Vec2::new(0.0, 30.0))).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.demo = (i, self.time + 0.25);
                            sound::play(sound::for_move(&start, &m, None));
                        }
                    }
                });
            });
        });
        if pack != sound::pack() { sound::set_pack(pack); i18n::save_setting("sounds", serde_json::json!(pack)); sound::play(sound::Snd::Move); }
        if (board, set) != (skin::board(), skin::set()) {
            skin::set_board(board);
            skin::set_set(set);
            i18n::save_setting("theme", serde_json::json!(board));
            i18n::save_setting("pieces", serde_json::json!(set));
            self.refit_pieces();
        }
    }

    /// One move on the sample board, with what the real one does: the red glow of a check, the king falling at mate.
    fn demo_board(&mut self, p: &egui::Painter, r: Rect, start: &Chess, m: &Move, after: &Chess, age: f64) {
        let line = [(start.clone(), m.clone(), String::new())];
        self.replay(p, r, &line, age, 1.0, false);
        let t = if motion::on() { age - 0.24 } else { 9.0 };
        if t < 0.0 || !after.is_check() { return; }
        let cell = r.width() / 8.0;
        let Some(k) = after.board().king_of(after.turn()) else { return };
        let sq = Rect::from_min_size(r.min + Vec2::new(u32::from(k.file()) as f32, 7.0 - u32::from(k.rank()) as f32) * cell, Vec2::splat(cell));
        let king = self.piece(shakmaty::Piece { color: after.turn(), role: Role::King });
        p.rect_filled(sq, 0.0, if (u32::from(k.file()) + u32::from(k.rank())) % 2 == 1 { light() } else { dark() });
        skin::draw_check(p, sq.center(), cell, 1.0);
        if after.is_checkmate() {
            let f = (t - 0.25) / motion::FALL;
            if f < 1.0 { p.ctx().request_repaint(); }
            skin::draw_fallen(p, king, sq, motion::fall(f as f32));
        } else { p.image(king, sq, UV, Color32::WHITE); }
    }
}
