#![windows_subsystem = "windows"]
#[macro_use]
mod i18n;
mod art;
mod book;
mod chesscom;
mod engine;
mod explain;
mod games;
mod human;
mod learn;
mod motion;
mod moves;
mod pgn;
mod screens;
mod settings;
mod setup;
mod skin;
mod sound;
mod openings;
mod train;
mod update;
mod vision;

/// Where an app update stands (src/update.rs); shared with the threads that check and download.
#[derive(Clone, Default)]
enum Upd { #[default] Idle, Checking, Latest, Found(update::Release), Getting(f32), Restarting, Failed(String) }

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use engine::{Engine, Ev, Job, Reply};
use explain::{explain, val};
use i18n::tl;
pub(crate) use skin::{dark, light};
use shakmaty::{fen::Fen, san::SanPlus, uci::UciMove, CastlingMode, Chess, Color, EnPassantMode, Move, Position, Role, Square};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Drawn by the user with the right mouse button, like chess.com. The u8 is the colour (0 default, 1 Shift, 2 Ctrl, 3 Alt).
#[derive(Clone, Copy, PartialEq)]
enum Mark { Square(Square, u8), Arrow(Square, Square, u8) }

fn arrow_color(i: u8) -> Color32 {
    [Color32::from_rgba_unmultiplied(255, 170, 0, 170), Color32::from_rgba_unmultiplied(140, 200, 50, 180),
     Color32::from_rgba_unmultiplied(240, 70, 55, 170), Color32::from_rgba_unmultiplied(60, 180, 240, 175)][i as usize]
}
fn square_color(i: u8) -> Color32 {
    [Color32::from_rgba_unmultiplied(235, 97, 80, 205), Color32::from_rgba_unmultiplied(172, 206, 89, 205),
     Color32::from_rgba_unmultiplied(255, 170, 0, 205), Color32::from_rgba_unmultiplied(82, 176, 220, 205)][i as usize]
}

/// A move being shown. The piece slides from its square, or settles from where the hand let go of it (`start`, in
/// squares from the board's top left, `lift` times its size). With it go the piece it takes, which fades out, the rook
/// of a castling, and the pawn that becomes something else when it lands.
#[derive(Clone, Copy)]
struct Anim { idx: usize, from: Square, to: Square, t0: f64, dur: f64, start: Option<Vec2>, lift: f32, capture: Option<(Square, shakmaty::Piece)>, rook: Option<(Square, Square)>, pawn: Option<shakmaty::Piece> }
impl Anim {
    fn of(before: &Chess, m: &Move, idx: usize, t0: f64) -> Option<Anim> {
        let (from, to) = (m.from()?, dest(m));
        let rook = m.is_castle().then(|| (m.to(), Square::from_coords(if to.file() == shakmaty::File::G { shakmaty::File::F } else { shakmaty::File::D }, to.rank())));
        let pawn = m.promotion().and(before.board().piece_at(from));
        Some(Anim { idx, from, to, t0, dur: motion::slide(from, to), start: None, lift: 1.0, capture: taken(before, m), rook, pawn })
    }
    /// Seconds until everything has settled.
    fn len(&self) -> f64 { (self.dur + if self.pawn.is_some() { PROMO_SECS } else { 0.0 }).max(if self.rook.is_some() { motion::ROOK * motion::slow() } else { 0.0 }) }
}
const PROMO_SECS: f64 = 0.16;

/// The piece a move takes, and where it stood (not the move's square when taking en passant).
fn taken(before: &Chess, m: &Move) -> Option<(Square, shakmaty::Piece)> {
    let sq = if m.is_en_passant() { Square::from_coords(m.to().file(), m.from()?.rank()) } else { m.to() };
    m.capture().and_then(|_| before.board().piece_at(sq)).map(|p| (sq, p))
}

struct EngineEntry { name: String, known: Option<usize>, path: Option<PathBuf> }

fn my_games_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Gambito").join("games.pgn"))
}

fn load_my_games() -> Vec<pgn::Game> {
    my_games_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| pgn::parse_games(&t).into_iter().filter(|g| !g.moves.is_empty()).collect()).unwrap_or_default()
}

fn cfg_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Gambito").join("engines.txt"))
}

/// Engines the user added (name<TAB>path per line); entries whose file vanished are skipped.
fn load_engines() -> Vec<EngineEntry> {
    let Some(text) = cfg_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return vec![] };
    text.lines().filter_map(|l| {
        let (name, path) = l.split_once('\t')?;
        let path = PathBuf::from(path);
        path.exists().then(|| EngineEntry { name: name.to_string(), known: None, path: Some(path) })
    }).collect()
}

fn save_engines(list: &[EngineEntry]) {
    let Some(p) = cfg_path() else { return };
    let text: String = list.iter().filter_map(|e| Some(format!("{}\t{}\n", e.name, e.path.as_ref()?.display()))).collect();
    if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = std::fs::write(p, text);
}

#[derive(Clone)]
struct Hint { san: String, text: String, line: String, ev: String, white_cp: i32, role: Role, color: Color, from: Square, to: Square,
    played: Option<(f32, Class)> } // when they are people's moves: how many play it (0..1), and what it is worth

/// What goes with the moves people play: the best one, with how many find it, and the moves not shown, with how many play them.
struct Crowd { best: String, best_p: f32, top_is_best: bool, rest: usize, rest_p: f32 }

/// Who played a loaded game (from PGN headers or chess.com).
#[derive(Clone)]
struct GameInfo { white: String, black: String, white_elo: Option<u32>, black_elo: Option<u32>, result: String, cc_acc: Option<(f64, f64)> }

struct Import { grid: vision::Grid, sils: vision::Sils, white_top: bool, white_to_move: bool, edit: bool } // edit: opened by the board editor, not from a screenshot

/// What the board is being used for. Everything but Free is training (Exercícios / Aprender).
enum Mode { Free, Puzzle(PuzzleRun), Drill(Drill), Example, Opening(openings::Run) }
struct PuzzleRun {
    idx: usize,              // into App::puzzles
    step: usize,             // next move of the solution to be played
    checked: usize,          // moves already judged (after_move can be called again for the same move)
    failed: bool,            // a wrong move, a hint or the solution was used
    hinted: u8,
    done: bool,
    delta: Option<f64>,      // rating change, once known
    lesson: Option<usize>,   // practising a lesson
    daily: bool,
    rated: bool,             // first time this puzzle is played: it counts for the rating
    showing: bool,           // playing the solution by itself
    next_at: Option<f64>,    // when the next scripted move is played
    undo_at: Option<f64>,    // when a wrong move is taken back
}
struct Drill { lesson: usize, goal: train::Goal, done: Option<bool>, hints: bool }
/// A game kept aside: while a puzzle or lesson has the board, or while other moves are tried in a game under review.
struct Snapshot { pos: Chess, hist: Vec<(Chess, String)>, mvs: Vec<Move>, quality: Vec<Option<(Class, Option<String>)>>, view: Option<usize>, review: Option<Review>, me: Color, flipped: bool, last: Option<(Square, Square)>, loaded: Option<GameInfo>, both: bool, resigned: bool, reviewing: bool, game_idx: Option<(u8, usize)> }

/// Turns shakmaty's English position error into something readable.
fn pos_error(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("king") { tl("tem de haver exatamente um rei de cada cor").into() }
    else if l.contains("pawn") { tl("há peões na primeira ou na última fila").into() }
    else if l.contains("check") { tl("um dos reis está em xeque de forma impossível").into() }
    else { e.to_string() }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Class { Brilliant, Great, Best, Excellent, Good, Book, Inaccuracy, Mistake, Blunder }
const CLASSES: [Class; 9] = [Class::Brilliant, Class::Great, Class::Best, Class::Excellent, Class::Good, Class::Book, Class::Inaccuracy, Class::Mistake, Class::Blunder];
impl Class {
    fn label(self) -> &'static str {
        tl(["Brilhante", "Ótima", "Melhor jogada", "Excelente", "Boa", "Teoria", "Imprecisão", "Erro", "Gafe"][self as usize])
    }
    /// text drawn inside the board badge (empty = vector icon, see `draw_icon`)
    fn glyph(self) -> &'static str { ["!!", "!", "", "", "", "", "?!", "?", "??"][self as usize] }
    fn color(self) -> Color32 {
        [Color32::from_rgb(28, 173, 164), Color32::from_rgb(92, 139, 214), Color32::from_rgb(129, 182, 76),
         Color32::from_rgb(150, 188, 75), Color32::from_rgb(166, 175, 139), Color32::from_rgb(168, 126, 86),
         Color32::from_rgb(240, 200, 60), Color32::from_rgb(230, 143, 42), Color32::from_rgb(202, 52, 49)][self as usize]
    }
}

/// What the side to move wins by capturing on `to`, when both sides take back with their cheapest piece.
fn exchange(pos: &Chess, to: Square) -> i32 {
    let Some(victim) = pos.board().role_at(to).filter(|r| *r != Role::King) else { return 0 };
    let Some(m) = pos.legal_moves().into_iter().filter(|m| m.to() == to && m.capture().is_some()).min_by_key(|m| if m.role() == Role::King { 99 } else { val(m.role()) }) else { return 0 };
    let next = pos.clone().play(m).unwrap();
    (val(victim) as i32 - exchange(&next, to)).max(0)
}

/// Did the mover leave a piece (not a pawn) that the opponent can take and come out ahead?
fn is_sacrifice(prev: &Chess, mv: &Move) -> bool {
    let after = prev.clone().play(mv.clone()).unwrap();
    let gained = mv.capture().map_or(0, val) as i32;
    (after.board().by_color(prev.turn()) & !after.board().pawns()).into_iter().any(|sq| exchange(&after, sq) - gained >= 2)
}

/// The evaluations of a game as text: who made them, then a line per position ("cp move second", "-" = no moves).
fn evals_text(by: &str, evals: &[Option<Ev>]) -> String {
    evals.iter().fold(format!("{by}\n"), |s, e| s + &match e {
        Some((cp, m, second)) => format!("{cp} {m} {}\n", second.map_or("-".into(), |v| v.to_string())),
        None => "-\n".into(),
    })
}
fn parse_evals(text: &str) -> Option<(String, Vec<Option<Ev>>)> {
    let (by, rest) = text.split_once('\n')?;
    let evals = rest.lines().map(|l| {
        if l == "-" { return Some(None); }
        let mut it = l.split(' ');
        Some(Some((it.next()?.parse().ok()?, it.next()?.to_string(), it.next()?.parse().ok())))
    }).collect::<Option<Vec<_>>>()?;
    Some((by.to_string(), evals))
}

struct Row { class: Class, san: String, best_san: Option<String>, color: Color }
struct Review { rows: Vec<Row>, acc: [f64; 2], counts: [[u32; 9]; 2], series: Vec<f32>, phase: [[Option<f64>; 3]; 2] } // index 0 = white, 1 = black; phases: opening, middlegame, endgame

/// Which part of the game a position is in: 0 opening (the first 10 moves), 2 endgame (little material left), else 1.
fn phase_of(pos: &Chess, ply: usize) -> usize {
    let b = pos.board();
    let mat: u32 = b.occupied().into_iter().filter_map(|s| b.role_at(s)).filter(|r| !matches!(r, Role::Pawn | Role::King)).map(val).sum();
    if mat <= 26 || (b.queens().is_empty() && mat <= 32) { 2 } else if ply < 20 { 0 } else { 1 }
}

/// A rough playing strength for an accuracy in one game (like the "game rating" of review sites).
/// ponytail: a fixed curve; a single game says little, so it is only shown as an estimate.
fn est_elo(acc: f64) -> u32 {
    const PTS: [(f64, f64); 9] = [(0.0, 300.0), (50.0, 700.0), (60.0, 1000.0), (70.0, 1350.0), (78.0, 1650.0), (85.0, 1950.0), (90.0, 2250.0), (95.0, 2600.0), (100.0, 3000.0)];
    let a = acc.clamp(0.0, 100.0);
    let k = PTS.windows(2).find(|w| a <= w[1].0).unwrap_or(&PTS[7..9]);
    (k[0].1 + (k[1].1 - k[0].1) * (a - k[0].0) / (k[1].0 - k[0].0)).round() as u32 / 50 * 50
}

fn win_pct(cp: f64) -> f64 { 50.0 + 50.0 * (2.0 / (1.0 + (-0.00368208 * cp).exp()) - 1.0) }

struct App {
    pos: Chess,
    hist: Vec<(Chess, String)>, // position before the move + its SAN
    mvs: Vec<Move>,             // the moves themselves (parallel to hist)
    quality: Vec<Option<(Class, Option<String>)>>, // rating of each move + engine's better move (parallel to hist)
    view: Option<usize>,        // None = live position; Some(i) = browsing the position after i moves
    review: Option<Review>,
    reviewing: bool,
    review_prog: (usize, usize), // positions reviewed so far, of how many
    reviewer: engine::Reviewer,
    rev: (usize, usize),        // who reviews the games: index into engines, depth (engine::LEVELS)
    evals: HashMap<String, (Option<Ev>, bool)>, // positions evaluated by that engine (FEN -> evaluation, and if it is the deep one)
    review_by: String,          // which engine and depth made the review on screen
    main: Option<(usize, Snapshot)>, // the game under review, kept while other moves are tried from its position n
    book: book::Book,
    me: Color,
    flipped: bool,
    sel: Option<Square>,
    drag: Option<Square>,
    last: Option<(Square, Square)>,
    elo: u32,
    hints_on: bool,
    tab: u8,                   // 0 Principal, 1 Importar, 2 Análise (opened from Principal)
    expanded: [bool; 3],       // which suggestion lines show their explanation
    menu: u8,                  // open menu of the panel's foot: 0 none, 1 Novo jogo, 2 Mais
    menu_t: f64,               // when it opened (the click that opened it must not close it)
    panel_tab: u8,             // board screen panel: 0 Lances, 1 Sugestões, 2 Análise
    eval_shown: f32,           // evaluation bar, animated towards the latest evaluation (white %)
    art: HashMap<String, egui::TextureHandle>, // pictures (art.rs), decoded on first use
    face: [(&'static str, f64); 2], // the pose of the horse and of the wizard, and since when
    an_view: u8,               // Analisar: 0 the ways in, 1 online games, 2 games played here
    settings_on: usize,        // Definições: the section being read
    settings_at: Option<usize>, // ... and the one to scroll to
    demo: (usize, f64),        // the sample board in Definições: which move, and when it starts
    stage: (usize, f64, usize, f64), // Jogos: the game on the stage and since when; the one wanted, and since when
    show_picture: bool,
    fen_text: String,
    fen_editing: bool,
    playing: bool,             // autoplay through the game
    play_t: f64,
    game_idx: Option<(u8, usize)>, // which list the open game came from: (0 chess.com / 1 PGN, index)
    shot_requested: bool,      // dev only: GAMBITO_SHOT
    eval_cp: i32,              // last known evaluation, centipawns from white's side (eval bar)
    eval_mate: bool,
    hint_elo: u32,             // strength of the suggestions (drives analysis depth)
    human: bool,               // the opponent plays like a person (human.rs), not like the engine `opp`
    people: bool,              // the suggestions are what people play, not the engine's best moves
    people_elo: u32,           // ... people with this rating
    crowd: Option<Crowd>,      // ... and what goes with them
    both: bool,
    hints: Vec<Hint>,
    waiting_hint: bool,
    hint_at: u32,              // depth the shown hints come from
    game: Option<games::Run>,  // the mini-game being played (tab 6)
    hint_deep: bool,           // an uncapped hint search is running
    hint_paused: bool,         // ... and was stopped because no board is on screen
    thinking: bool,
    msg: String,
    toast: Option<(String, u8, f64)>,            // short notice over any screen: text, kind (0 good, 1 bad, 2 info), when
    result: Option<(String, String, u8, f64)>,   // end-of-game card on the board: title, line, kind (0 won, 1 lost, 2 draw), when
    last_paste: f64,                             // when Ctrl+V was last handled (egui sends it more than one way)
    upd: std::sync::Arc<std::sync::Mutex<Upd>>,
    upd_told: bool,                              // the "new version" notice was shown
    upd_asked: bool,                             // the user asked (Procurar agora / Atualizar): say how it went
    player: Engine,
    analyst: Engine,
    tx: Sender<Reply>,
    ctx: egui::Context,
    engines: Vec<EngineEntry>, // built-in ones first, then the ones the user added
    opp: usize,                // opponent engine (index into engines)
    ana: usize,                // engine for the top-3 hints and the game review
    time: f64,                 // seconds, refreshed every frame (drives the animations)
    anim: Option<Anim>,
    badge_t: (usize, f64),     // when the rating icon of position idx first appeared
    hints_t0: f64,             // when the current hints arrived (arrow fade-in)
    enter: Option<(Vec2, f32)>, // the next move's piece is already on the board at this place and size (dropped, or picked in the promotion column)
    lift: (bool, f64),         // the piece in the hand: it was already selected; when it was picked up
    back: Option<(Square, Vec2, f64, f64)>, // a piece dropped where it can't go returns: its square, from where, since when, how long
    mate_t: (usize, f64, bool), // the position whose king falls, since when, and whether it has hit the board
    board_rect: Rect,          // where the board was last drawn (for GAMBITO_MOUSE)
    dev_mouse: usize,          // the next step of GAMBITO_MOUSE
    looks: skin::Looks,
    rx: Receiver<Reply>,
    tex: HashMap<(Color, Role), egui::TextureHandle>,
    tpl: Option<std::sync::Arc<vision::Templates>>, // piece shapes for reading screenshots, made on first use
    picture: Option<Receiver<moves::Picture>>, // a screenshot being read
    import: Option<Import>,
    loaded: Option<GameInfo>,  // set while a PGN / chess.com game is open
    pgn_text: String,
    pgn_games: Vec<pgn::Game>, // games of a multi-game PGN waiting to be picked
    cc_user: String,           // what the user typed
    cc_query: String,          // the user name of the list below
    cc_games: Vec<chesscom::CcGame>,
    cc_archives: Vec<String>,
    cc_loaded: usize,          // months fetched so far
    cc_busy: bool,
    cc_err: String,
    cc_site: u8,               // where the user's games come from: 0 chess.com, 1 Lichess
    tab_t: (u8, f64),          // the screen last drawn and when it appeared (fade-in)
    net_tx: Sender<chesscom::Msg>,
    net_rx: Receiver<chesscom::Msg>,
    marks: Vec<Mark>,          // arrows / squares drawn with the right mouse button
    mark_from: Option<Square>, // where the current right-button drag started
    promo: Option<(Square, Square)>, // a promotion waiting for the piece to be picked
    resigned: bool,            // I gave up the game against the engine
    check_t: (usize, f64),     // the position whose check was last pulsed, and when
    my_games: Vec<pgn::Game>,  // games played here against the engine (games.pgn), oldest first
    brush: Option<Option<shakmaty::Piece>>, // board editor: None = off, Some(None) = eraser, Some(Some(p)) = place p
    mode: Mode,
    snapshot: Option<Snapshot>,
    puzzles: Vec<train::Puzzle>,
    progress: train::Progress,
    rng: train::Rng,
    pz_theme: Option<&'static str>, // the type of puzzle chosen in Exercícios (None = mixed)
    pz_hub: bool,                   // Exercícios shows its types, not the puzzle on the board
    pz_left: HashMap<Option<&'static str>, usize>, // puzzles left in the middle, by type
    pz_counts: Option<[[usize; 4]; 3]>, // how many puzzles each type has
    learn_sel: Option<usize>,       // Aprender: the lesson chosen on the path
    preview: Option<learn::Preview>, // ... and its small board
    lesson: Option<usize>,          // lesson open in Aprender
    step: usize,                    // which part of its text is being read
    ops: openings::Pages,           // Aberturas: the opening open, the filters
}

/// What a worse move costs: the reply that punishes it, or the better move it misses.
fn costs(pos: &Chess, m: &Move, best: &Move, reply: Option<&String>) -> String {
    let (_, text, after) = explain(pos, m);
    if after.is_game_over() { return text; }
    match reply.and_then(|u| UciMove::from_ascii(u.as_bytes()).ok()?.to_move(&after).ok()).filter(|r| explain::bites(&after, r)) {
        Some(r) => { let (san, why, _) = explain(&after, &r); format!("{} {why}", if pos.turn().is_white() { tr!("As pretas respondem com {}.", san) } else { tr!("As brancas respondem com {}.", san) }) }
        None => { let (san, why, _) = explain(pos, best); format!("{} {why}", tr!("Deixa passar {}.", san)) }
    }
}

fn fen_of(p: &Chess) -> String {
    Fen::from_position(p, EnPassantMode::Legal).to_string()
}

impl App {
    fn new(cc: &eframe::CreationContext, book: std::thread::JoinHandle<book::Book>, puzzles: std::thread::JoinHandle<Vec<train::Puzzle>>) -> Self {
        let ctx = cc.egui_ctx.clone();
        setup_style(&ctx);
        let (tx, rx) = channel();
        let (net_tx, net_rx) = channel();
        // only the engines the installer put on this computer (the user may have left some out)
        let mut engines: Vec<EngineEntry> = engine::known().iter().enumerate().filter(|(_, k)| engine::path(k).exists())
            .map(|(i, k)| EngineEntry { name: k.name.to_string(), known: Some(i), path: None }).collect();
        engines.extend(load_engines());
        if engines.is_empty() { engines.push(EngineEntry { name: "Stockfish 19".into(), known: Some(0), path: None }); } // reports "won't start"
        let exe = match (&engines[0].known, &engines[0].path) { (Some(k), _) => engine::path(&engine::known()[*k]), (_, Some(p)) => p.clone(), _ => PathBuf::new() };
        let mut app = App {
            pos: Chess::default(), hist: vec![], mvs: vec![], quality: vec![], view: None, review: None, reviewing: false, review_prog: (0, 0),
            reviewer: engine::Reviewer::new(&exe, 1, tx.clone(), ctx.clone()), rev: (0, 1), evals: HashMap::new(), review_by: String::new(), main: None, book: book.join().unwrap(), me: Color::White, flipped: false, sel: None, drag: None, last: None,
            elo: 1500, hints_on: true, hint_elo: 2200, human: true, people: false, people_elo: 1500, crowd: None, tab: 0, expanded: [true, false, false], menu: 0, menu_t: 0.0, face: [("", 0.0); 2], an_view: 0, settings_on: 0, settings_at: None, demo: (3, -100.0), stage: (usize::MAX, 0.0, usize::MAX, 0.0), panel_tab: 0, eval_shown: 50.0, art: HashMap::new(), show_picture: false, fen_text: String::new(), fen_editing: false, playing: false, play_t: 0.0, game_idx: None, shot_requested: false, eval_cp: 0, eval_mate: false, both: false, hints: vec![], waiting_hint: false, hint_at: 0, game: None, hint_deep: false, hint_paused: false, thinking: false, msg: String::new(), toast: None, result: None, last_paste: -10.0, upd: Default::default(), upd_told: false, upd_asked: false,
            player: Engine::new(&exe, tx.clone(), ctx.clone()),
            analyst: Engine::heavy(&exe, tx.clone(), ctx.clone()),
            tx, ctx, engines, opp: 0, ana: 0, time: 0.0, anim: None, badge_t: (usize::MAX, 0.0), hints_t0: 0.0, enter: None, lift: (false, 0.0), back: None, mate_t: (usize::MAX, 0.0, false), board_rect: Rect::NOTHING, dev_mouse: 0,
            rx, tex: HashMap::new(), looks: skin::Looks::new(), tpl: None, picture: None, import: None, brush: None, loaded: None, pgn_text: String::new(), pgn_games: vec![], cc_user: String::new(), cc_query: String::new(),
            cc_games: vec![], cc_archives: vec![], cc_loaded: 0, cc_busy: false, cc_err: String::new(), cc_site: 0, tab_t: (u8::MAX, 0.0), net_tx, net_rx, marks: vec![], mark_from: None, promo: None, resigned: false, check_t: (usize::MAX, 0.0), my_games: load_my_games(),
            mode: Mode::Free, snapshot: None, puzzles: puzzles.join().unwrap(), progress: train::Progress::load(), rng: train::Rng::new(), pz_theme: None, pz_hub: true, pz_left: HashMap::new(), pz_counts: None, learn_sel: None, preview: None, lesson: None, step: 0, ops: Default::default(),
        };
        app.tab = 5; // opens on Início
        // choices kept in settings.json
        let num = |k: &str| i18n::setting(k).and_then(|v| v.as_u64());
        if let Some(e) = num("elo") { app.elo = (e as u32).clamp(1000, 2600); }
        if let Some(b) = i18n::setting("human").and_then(|v| v.as_bool()) { app.human = b; }
        if let Some(b) = i18n::setting("people").and_then(|v| v.as_bool()) { app.people = b; }
        if let Some(e) = num("people_elo") { app.people_elo = (e as u32).clamp(1000, human::MAX); }
        app.elo = app.elo.min(app.opp_max());
        if let Some(e) = num("hint_elo") { app.hint_elo = (e as u32).clamp(1000, 2600); }
        let rev = i18n::setting("review_engine").and_then(|v| app.engines.iter().position(|e| Some(e.name.as_str()) == v.as_str())).unwrap_or(0);
        app.set_reviewer(rev, num("review_depth").map_or(1, |v| (v as usize).min(engine::LEVELS.len() - 1)));
        if let Some(b) = i18n::setting("hints_on").and_then(|v| v.as_bool()) { app.hints_on = b; }
        if let Some(b) = i18n::setting("sound").and_then(|v| v.as_bool()) { sound::set_on(b); }
        // animations follow "Show animations in Windows" unless the user chose in Settings
        motion::set_on(i18n::setting("motion").and_then(|v| v.as_bool()).unwrap_or_else(motion::system_allows));
        if let Some(t) = num("theme") { skin::set_board(t as usize); }
        if let Some(t) = num("pieces") { skin::set_set(t as usize); }
        if let Some(t) = num("sounds") { sound::set_pack(t as usize); }
        if let Some(v) = num("volume") { sound::set_volume(v as u32); }
        // dev: GAMBITO_LOOK="5 1 1" = board, pieces, sounds, without touching settings.json
        if let Ok(v) = std::env::var("GAMBITO_LOOK") { let n: Vec<usize> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect(); if let [b, s, p] = n[..] { skin::set_board(b); skin::set_set(s); sound::set_pack(p); } }
        timed("pieces", || app.fit_pieces(96));
        app.after_move();
        // dev hooks for checking the look without touching the screen:
        // GAMBITO_PGN=<file> GAMBITO_TAB=<0..5> GAMBITO_LESSON=<n> GAMBITO_SHOT=<png>
        if let Some(t) = std::env::var_os("GAMBITO_PGN").and_then(|p| std::fs::read_to_string(p).ok()) { app.try_pgn(&t); }
        if let Some(p) = std::env::var_os("GAMBITO_IMAGE") { app.open_file(p.as_ref()); }
        if let Ok(t) = std::env::var("GAMBITO_TAB") { app.tab = t.parse().unwrap_or(0); }
        // GAMBITO_PANEL=<0..2> GAMBITO_HINT_ELO=<1000..2600>: the board panel tab and the suggestions' strength
        // GAMBITO_MARKS="e2e4:0 g1f3:1 d5:2": right-button drawings (arrow or square, then the colour)
        if let Ok(m) = std::env::var("GAMBITO_MARKS") {
            for tok in m.split_whitespace() {
                let (sqs, col) = tok.split_once(':').unwrap_or((tok, "0"));
                let col = col.parse::<u8>().unwrap_or(0).min(3);
                let sq = |s: &str| s.parse::<Square>().ok();
                match (sqs.get(..2).and_then(sq), sqs.get(2..4).and_then(sq)) {
                    (Some(a), Some(b)) => app.marks.push(Mark::Arrow(a, b, col)),
                    (Some(a), None) => app.marks.push(Mark::Square(a, col)),
                    _ => {}
                }
            }
        }
        // GAMBITO_CC="lichess:name" or "chesscom:name": searches that user's games on start
        if let Some((site, user)) = std::env::var("GAMBITO_CC").ok().as_deref().and_then(|v| v.split_once(':')) {
            app.cc_site = (site == "lichess") as u8;
            app.cc_user = user.to_string();
            app.cc_search(false);
        }
        // GAMBITO_GAME=<0..10>: opens that mini-game
        if let Some(g) = std::env::var("GAMBITO_GAME").ok().and_then(|g| g.parse::<usize>().ok()).filter(|&g| g < games::GAMES.len()) { app.tab = 6; app.start_game(g); }
        if let Ok(t) = std::env::var("GAMBITO_PANEL") { app.panel_tab = t.parse().unwrap_or(0); }
        if let Some(e) = std::env::var("GAMBITO_HINT_ELO").ok().and_then(|e| e.parse::<u32>().ok()) { app.hint_elo = e.clamp(1000, 2600); app.request_hints(); }
        // GAMBITO_VIEW=<n>: the puzzle itself in Exercícios (1), a way in of Analisar (1, 2), a section of Definições, a menu of the board (1, 2)
        if let Some(v) = std::env::var("GAMBITO_VIEW").ok().and_then(|v| v.parse::<usize>().ok()) {
            match app.tab { 1 => app.an_view = v as u8, 3 => app.next_puzzle(None), 4 => app.learn_sel = Some(v), 9 => app.settings_at = Some(v), _ => { app.menu = v as u8; app.tab_t.0 = app.tab; } }
        }
        if update::due() { app.check_update(false); } // in the background, at most once a day
        if let Ok(v) = std::env::var("GAMBITO_OPENING") { app.dev_opening(&v); }
        if let Some(l) = std::env::var("GAMBITO_LESSON").ok().and_then(|l| l.parse().ok()) { app.open_lesson(l); if std::env::var_os("GAMBITO_PRACTICE").is_some() { app.start_practice(l); } }
        // GAMBITO_MOVES="f3 e5 g4 Qh4": plays these moves (both sides) on the board
        if let Ok(moves) = std::env::var("GAMBITO_MOVES") {
            app.both = true;
            let marks = std::mem::take(&mut app.marks); // a move wipes the drawings
            for san in moves.split_whitespace() {
                let Some(m) = san.parse::<shakmaty::san::San>().ok().and_then(|s| s.to_move(&app.pos).ok()) else { break };
                if let Some(from) = m.from() { app.try_move(from, dest(&m)); }
            }
            app.marks = marks;
        }
        app
    }

    fn new_game(&mut self, me: Color) {
        self.leave_training();
        self.pos = Chess::default();
        if self.loaded.take().is_some() { self.both = false; } // back to playing the engine
        self.pgn_games.clear();
        self.reset_history();
        sound::play(sound::Snd::Start);
        self.me = me;
        self.flipped = me == Color::Black;
        self.sel = None;
        self.last = None;
        self.import = None;
        self.msg.clear();
        self.after_move();
    }

    fn after_move(&mut self) {
        if self.both { self.me = self.pos.turn(); } // playing both sides: whoever is to move is "me"
        self.hints.clear();
        self.waiting_hint = false;
        self.thinking = false;
        match self.mode {
            Mode::Puzzle(_) => return self.puzzle_after_move(),
            Mode::Example => return,
            Mode::Opening(_) => return self.op_after_move(),
            Mode::Drill(_) => if self.drill_after_move() { return },
            Mode::Free => {}
        }
        if self.pos.is_game_over() && self.main.is_some() { return; } // the end of a line being tried
        if self.pos.is_game_over() {
            self.announce_end();
            self.start_review(); // evaluate the finished game automatically
            return;
        }
        if self.pos.turn() != self.me {
            self.thinking = true;
            let drill = matches!(self.mode, Mode::Drill(_)); // endgame lessons: the best defence
            self.player.send(if self.human && !drill { Job::Human { pos: self.pos.clone(), last: self.last_at(self.hist.len()), elo: self.elo, seed: self.rng.next() } }
                else { Job::Play { fen: fen_of(&self.pos), elo: if drill { 2600 } else { self.elo } } });
        } else {
            self.request_hints();
        }
    }

    // ---------- the opponent and the suggestions: an engine or people ----------

    fn opp_name(&self) -> String { if self.human { tl("Humano").into() } else { self.engines[self.opp].name.clone() } }
    fn opp_max(&self) -> u32 { if self.human { human::MAX } else { 2600 } }
    fn versus(&self) -> String { if self.human { tl("Partida contra o Humano").into() } else { tr!("Partida contra {}", self.engines[self.opp].name) } }

    /// The engine that plays: the one chosen, or the first (Stockfish) to look at what the Human is about to play.
    fn spawn_player(&mut self) { self.player = self.spawn(if self.human { 0 } else { self.opp }); }
    fn spawn_analyst(&mut self) { self.stop_deep_hint(); self.analyst = self.spawn_heavy(if self.people { 0 } else { self.ana }); }

    fn set_human(&mut self, on: bool) {
        self.human = on;
        self.elo = self.elo.min(self.opp_max());
        i18n::save_setting("human", on.into());
        i18n::save_setting("elo", self.elo.into());
        self.spawn_player();
        self.msg.clear();
        if self.thinking { self.after_move(); }
    }

    fn set_people(&mut self, on: bool) {
        self.people = on;
        i18n::save_setting("people", on.into());
        self.spawn_analyst();
        self.request_hints();
    }

    /// Do the suggestions come from people now? (Never in the endgame lessons: there they help to win.)
    fn by_people(&self) -> bool { self.people && matches!(self.mode, Mode::Free) }

    /// The move that led to position `i`.
    fn last_at(&self, i: usize) -> engine::Last { self.mvs.get(i.checked_sub(1)?).and_then(|m| Some((m.from()?, dest(m)))) }

    /// The moves people play, as suggestions.
    fn show_people(&mut self, shown: &Chess, odds: &[(Move, f32)], judged: &[engine::Scored], second: Option<i32>) {
        let find = |u: &str| odds.iter().find(|m| engine::uci(&m.0) == u);
        let Some((top, best)) = judged.first().and_then(|j| Some((j, find(&j.1[0])?))) else { return }; // ponytail: a best move that is an underpromotion shows nothing
        let (stm, before) = (shown.turn(), (top.0, top.1[0].clone(), second));
        let best_san = SanPlus::from_move(shown.clone(), best.0.clone()).to_string();
        self.hints = odds.iter().take(3).filter_map(|(m, p)| {
            let j = judged.iter().find(|j| j.1[0] == engine::uci(m))?;
            let class = self.classify(shown, m, Some(&before), Some(&(-j.0, String::new(), None))).0;
            let (san, mut text, after) = explain(shown, m);
            if class >= Class::Inaccuracy && !after.is_game_over() { // what punishes it, or the better move it misses
                text = costs(shown, m, &best.0, j.1.get(1));
            }
            Some(Hint { san, text, line: String::new(), ev: String::new(), white_cp: if stm.is_white() { j.0 } else { -j.0 }, role: m.role(), color: stm, from: m.from()?, to: dest(m), played: Some((*p, class)) })
        }).collect();
        self.eval_cp = if stm.is_white() { top.0 } else { -top.0 };
        self.eval_mate = false;
        self.hints_t0 = self.time;
        self.crowd = Some(Crowd { top_is_best: odds[0].0 == best.0, best: best_san, best_p: best.1, rest: odds.len().saturating_sub(3), rest_p: odds.iter().skip(3).map(|m| m.1).sum() });
    }

    /// Search depth for the suggestions: the "hint Elo" slider trades depth for how obvious the moves are.
    /// ponytail: depth is only a rough stand-in for Elo (1000 -> 2, 2200 -> 10, 2550 -> 12).
    /// The top of the slider (2600) is 0: no cap, the engine keeps deepening (engine::DEEP_MS).
    fn hint_depth(&self) -> u32 {
        if self.hint_elo >= 2600 { 0 } else { (2 + (self.hint_elo - 1000) / 150).clamp(2, 14) }
    }

    /// Suggestions for the position being shown (also when browsing earlier moves).
    fn request_hints(&mut self) {
        self.hints.clear();
        self.waiting_hint = false;
        self.hint_at = 0;
        let allowed = match &self.mode { Mode::Free => true, Mode::Drill(d) => d.hints, _ => false };
        // the suggestions' engine starts only when a board is on screen (a tab change asks again, see screens())
        if !allowed || !self.board_on_screen() { self.stop_deep_hint(); return; }
        let shown = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        if self.hints_on && !shown.is_game_over() && (self.view.is_some() || shown.turn() == self.me) {
            self.waiting_hint = true;
            if self.by_people() {
                self.hint_deep = false;
                let last = self.last_at(self.view.unwrap_or(self.hist.len()));
                return self.analyst.send(Job::People { pos: shown, last, elo: self.people_elo });
            }
            let children = children(&shown);
            self.hint_deep = self.hint_depth() == 0;
            self.analyst.send(Job::Hint { fen: fen_of(&shown), depth: self.hint_depth(), children });
        } else {
            self.stop_deep_hint();
        }
    }

    /// Is a chessboard being shown? (Not on the home page, the lists, puzzles or settings.)
    pub(crate) fn board_on_screen(&self) -> bool {
        match self.tab {
            0 | 2 => true,
            4 => self.lesson.is_some() || matches!(self.mode, Mode::Drill(_)) || matches!(&self.mode, Mode::Puzzle(r) if r.lesson.is_some()),
            _ => false,
        }
    }

    /// An uncapped hint search runs until told otherwise: end it.
    fn stop_deep_hint(&mut self) {
        if std::mem::take(&mut self.hint_deep) { self.analyst.send(Job::Stop); }
    }

    fn play(&mut self, mv: Move) {
        sound::play(sound::for_move(&self.pos, &mv, (!self.both).then_some(self.me)));
        self.marks.clear();
        let san = SanPlus::from_move(self.pos.clone(), mv.clone()).to_string();
        self.last = mv.from().map(|f| (f, dest(&mv)));
        let enter = self.enter.take();
        self.anim = Anim::of(&self.pos, &mv, self.hist.len() + 1, self.time).filter(|_| motion::on()).map(|a| match enter {
            Some((start, lift)) => Anim { start: Some(start), lift, dur: motion::DROP * motion::slow(), pawn: None, ..a },
            None => a,
        });
        self.back = None;
        self.badge_t.0 = usize::MAX;
        self.check_t.0 = usize::MAX;
        self.mate_t.0 = usize::MAX;
        let next = self.pos.clone().play(mv.clone()).unwrap();
        self.hist.push((std::mem::replace(&mut self.pos, next), san));
        self.mvs.push(mv);
        self.quality.push(None);
        self.view = None;
        self.review = None;
        self.reviewing = false;
        self.sel = None;
        self.rate_last_move();
        self.after_move();
    }

    /// Nothing in the hand, on its way back, or waiting to be promoted: the position is about to be another one.
    pub(crate) fn empty_hand(&mut self) {
        self.drag = None;
        self.back = None;
        self.enter = None;
        self.promo = None;
    }

    fn reset_history(&mut self) {
        self.empty_hand();
        self.marks.clear();
        self.hist.clear();
        self.mvs.clear();
        self.quality.clear();
        self.view = None;
        self.review = None;
        self.reviewing = false;
        self.result = None;
        self.resigned = false;
        self.main = None;
        self.reviewer.clear();
    }

    /// I give up the game against the engine.
    fn resign(&mut self) {
        self.resigned = true;
        self.thinking = false;
        self.hints.clear();
        self.stop_deep_hint();
        self.save_my_game();
        self.result = Some((tl("Desististe").to_string(), tl("Vê na análise onde a partida mudou.").to_string(), 1, self.time));
        sound::play(sound::Snd::Lose);
        self.start_review();
    }

    fn upd(&self) -> Upd { self.upd.lock().unwrap().clone() }

    /// Asks GitHub for a newer release, in the background.
    fn check_update(&mut self, asked: bool) {
        self.upd_asked = asked;
        let (st, ctx) = (self.upd.clone(), self.ctx.clone());
        *st.lock().unwrap() = Upd::Checking;
        std::thread::spawn(move || {
            let r = match update::check() { Ok(Some(r)) => Upd::Found(r), Ok(None) => Upd::Latest, Err(e) => Upd::Failed(e) };
            *st.lock().unwrap() = r;
            ctx.request_repaint();
        });
    }

    /// Downloads the new installer, checks it and hands over to it; the app then closes (see poll_update).
    fn start_update(&mut self) {
        let Upd::Found(r) = self.upd() else { return };
        self.upd_asked = true;
        let (st, ctx) = (self.upd.clone(), self.ctx.clone());
        *st.lock().unwrap() = Upd::Getting(0.0);
        std::thread::spawn(move || {
            let res = update::download(&r, &|d, t| { if t > 0 { *st.lock().unwrap() = Upd::Getting(d as f32 / t as f32); ctx.request_repaint(); } })
                .and_then(|p| update::launch(&p));
            *st.lock().unwrap() = match res { Ok(()) => Upd::Restarting, Err(e) => Upd::Failed(e) };
            ctx.request_repaint();
        });
    }

    fn poll_update(&mut self) {
        match self.upd() {
            Upd::Found(r) if !self.upd_told => { self.upd_told = true; self.notify(2, tr!("Há uma versão nova do Gambito: {}. Carrega em \"Atualizar\" no menu.", r.version)); }
            Upd::Restarting => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close), // the installer puts the new version in and opens it
            Upd::Failed(e) if self.upd_asked => { self.upd_asked = false; self.notify(1, tr!("A atualização falhou: {}", e)); }
            Upd::Latest if self.upd_asked => { self.upd_asked = false; self.notify(0, tl("Tens a versão mais recente.")); }
            Upd::Getting(_) => self.ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            _ => {}
        }
    }

    /// A short notice at the top of the window, seen on any screen.
    fn notify(&mut self, kind: u8, text: impl Into<String>) {
        if kind == 3 { sound::play(sound::Snd::Notify); }
        self.toast = Some((text.into(), kind, self.time));
        self.ctx.request_repaint();
    }

    /// The game just ended on the board: the card over the board, a notice, and the taskbar button
    /// flashes if Gambito is in the background.
    fn announce_end(&mut self) {
        self.save_my_game();
        let title = self.status();
        let (line, kind) = if self.pos.is_checkmate() {
            let winner = !self.pos.turn();
            if self.both { (tr!("Partida de {} lances.", self.hist.len().div_ceil(2)), 0) }
            else if winner == self.me { (tr!("Venceste o {} com Elo {}.", self.opp_name(), self.elo), 0) }
            else { (tl("Vê na análise onde a partida mudou.").to_string(), 1) }
        } else if self.pos.is_stalemate() {
            (tl("Rei afogado: quem joga não tem lances e não está em xeque.").to_string(), 2)
        } else if self.pos.is_insufficient_material() {
            (tl("Já não há peças para dar xeque-mate.").to_string(), 2)
        } else {
            (tl("A partida terminou.").to_string(), 2)
        };
        self.result = Some((title.clone(), line, kind, self.time));
        if !self.board_on_screen() { self.notify(if kind == 1 { 1 } else { 0 }, title); } // else the card over the board says it
        self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
    }

    /// A game played here (not an imported one) is kept in games.pgn when it ends, to review it later.
    fn save_my_game(&mut self) {
        if self.loaded.is_some() || self.hist.len() < 2 || !matches!(self.mode, Mode::Free) { return; }
        let name = |c: Color| if self.both { if c == Color::White { tl("Brancas").to_string() } else { tl("Pretas").to_string() } }
            else if c == self.me { tl("Tu").to_string() } else { self.opp_name() };
        let pgn = self.export_pgn();
        let date = chesscom::date(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())).replace('-', ".");
        let mut head = format!("[Event \"Gambito\"]
[Site \"Gambito\"]
[Date \"{date}\"]
[White \"{}\"]
[Black \"{}\"]
", name(Color::White), name(Color::Black));
        if !self.both { head += &format!("[{}Elo \"{}\"]
", if self.me == Color::White { "Black" } else { "White" }, self.elo); }
        // keep the Result / SetUp / FEN lines and the moves of export_pgn, with the new head
        let body: String = pgn.lines().filter(|l| !["[Event ", "[Site ", "[Date ", "[White ", "[Black "].iter().any(|k| l.starts_with(k))).map(|l| format!("{l}
")).collect();
        let text = format!("{head}{body}
");
        if let Some(p) = my_games_path() {
            if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) { let _ = f.write_all(text.as_bytes()); }
        }
        self.my_games.extend(pgn::parse_games(&text));
    }

    /// Position after `i` moves (i == hist.len() is the live position).
    fn pos_at(&self, i: usize) -> &Chess {
        self.hist.get(i).map_or(&self.pos, |h| &h.0)
    }

    /// Arrow keys: move through the game. `to` is an absolute index; None/len = live.
    fn goto(&mut self, to: usize) {
        self.marks.clear();
        let n = self.hist.len();
        let old = self.view.unwrap_or(n);
        let to = to.min(n);
        if old == to { return; }
        // one step forward/backward: slide the piece (backwards = reversed)
        self.anim = if to == old + 1 {
            let m = &self.mvs[old];
            sound::play(sound::for_move(self.pos_at(old), m, (!self.both && self.loaded.is_none()).then_some(self.me)));
            Anim::of(self.pos_at(old), m, to, self.time)
        } else if old > 0 && to == old - 1 {
            Anim::of(self.pos_at(to), &self.mvs[to], to, self.time).map(|a| Anim { from: a.to, to: a.from, capture: None, rook: a.rook.map(|(f, t)| (t, f)), pawn: None, ..a })
        } else { None }.filter(|_| motion::on());
        self.empty_hand();
        self.view = if to >= n { None } else { Some(to) };
        self.sel = None;
        if self.main.as_ref().is_some_and(|m| to <= m.0) { self.back_to_main(to); }
        self.request_hints(); // suggestions follow the position being shown
    }

    /// In a game under review, a move that isn't the one played opens a line of its own: the game is kept aside, and
    /// comes back as soon as you step back to where the line began (as on chess.com).
    fn under_review(&self) -> bool { self.main.is_none() && matches!(self.mode, Mode::Free) && (self.review.is_some() || self.reviewing || self.loaded.is_some()) }

    fn branch(&mut self) {
        let at = self.view.unwrap_or(self.hist.len());
        if self.under_review() {
            let kept = Snapshot { pos: self.pos.clone(), hist: self.hist.clone(), mvs: self.mvs.clone(), quality: self.quality.clone(), view: None, review: self.review.take(), me: self.me, flipped: self.flipped,
                last: self.last, loaded: self.loaded.clone(), both: self.both, resigned: self.resigned, reviewing: self.reviewing, game_idx: self.game_idx };
            self.main = Some((at, kept));
            self.both = true;
            self.resigned = false;
            self.result = None;
            self.reviewing = false;
        }
        if at < self.hist.len() { self.truncate_to(at); }
    }

    /// Leaves the line being tried: the game under review is back, at position `to`.
    pub(crate) fn back_to_main(&mut self, to: usize) {
        let Some((_, s)) = self.main.take() else { return };
        (self.pos, self.hist, self.mvs, self.quality, self.review, self.reviewing) = (s.pos, s.hist, s.mvs, s.quality, s.review, s.reviewing);
        (self.me, self.last, self.both, self.resigned) = (s.me, s.last, s.both, s.resigned);
        self.view = (to < self.hist.len()).then_some(to);
        self.sel = None;
        self.waiting_hint = false;
        self.check_review();
    }

    /// Which engine reviews the games, and how deep.
    fn set_reviewer(&mut self, engine: usize, level: usize) {
        self.rev = (engine, level);
        self.reviewer = engine::Reviewer::new(&self.engine_path(engine), level, self.tx.clone(), self.ctx.clone());
        self.evals.clear();
        if std::mem::take(&mut self.reviewing) { self.review_again(); }
    }

    /// "Stockfish 19, profundidade 16"
    fn reviewer_name(&self) -> String { tr!("{}, profundidade {}", self.engines[self.rev.0].name, engine::LEVELS[self.rev.1].1) }

    /// The positions of the game on the board, the last one included.
    fn all_fens(&self) -> Vec<String> { (0..=self.hist.len()).map(|i| fen_of(self.pos_at(i))).collect() }

    /// Where the evaluations of this game are kept (reviews\<hash of the start and the moves>.txt).
    fn review_file(&self) -> Option<PathBuf> {
        let mut id = fen_of(self.pos_at(0));
        for m in &self.mvs { id += &m.to_uci(CastlingMode::Standard).to_string(); }
        let h = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)); // FNV-1a: the same in every version
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Gambito").join("reviews").join(format!("{h:016x}.txt")))
    }

    /// Reviews the game on the board. One that was reviewed before comes from the disk, at once.
    fn start_review(&mut self) {
        if self.mvs.is_empty() || self.reviewing || self.review.is_some() || self.main.is_some() { return; }
        if let Some((by, evals)) = self.review_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| parse_evals(&t)).filter(|x| x.1.len() == self.hist.len() + 1) {
            self.finish_review(&evals, by);
            return;
        }
        self.review_again();
    }

    /// This position has its final evaluation.
    fn deep(&self, fen: &str) -> bool { self.evals.get(fen).is_some_and(|e| e.1) }

    /// Reviews the game with the engine and depth chosen, whatever is on the disk.
    fn review_again(&mut self) {
        self.review = None;
        self.reviewing = true;
        let todo: Vec<String> = self.all_fens().into_iter().filter(|f| !self.deep(f)).collect();
        self.reviewer.add(todo, false);
        self.check_review();
    }

    /// Called as evaluations arrive. Once every position has one there is a review on screen, which gets more exact
    /// until all of them are final; only then is it kept.
    fn check_review(&mut self) {
        if !self.reviewing { return; }
        let fens = self.all_fens();
        let evals: Vec<Option<Ev>> = fens.iter().filter_map(|f| self.evals.get(f).map(|e| e.0.clone())).collect();
        let all = evals.len() == fens.len();
        let done = if all { fens.iter().filter(|f| self.deep(f)).count() } else { evals.len() };
        self.review_prog = (done, fens.len());
        if !all { return; }
        let by = self.reviewer_name();
        if done < fens.len() {
            self.finish_review(&evals, by);
            self.reviewing = true;
            return;
        }
        if let Some(p) = self.review_file() {
            if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(p, evals_text(&by, &evals));
        }
        self.finish_review(&evals, by);
        if let Some(r) = &self.review {
            let acc = r.acc;
            self.notify(0, tr!("Análise pronta: precisão {}% das brancas e {}% das pretas.", format!("{:.1}", acc[0]), format!("{:.1}", acc[1])));
        }
    }

    fn finish_review(&mut self, evals: &[Option<Ev>], by: String) {
        let r = self.build_review(evals);
        for (i, row) in r.rows.iter().enumerate() { self.quality[i] = Some((row.class, row.best_san.clone())); }
        self.review = Some(r);
        self.review_by = by;
        self.reviewing = false;
        if self.loaded.is_some() { self.msg.clear(); }
    }

    /// Rates move `k` once the positions before and after it are evaluated.
    fn rate(&mut self, k: usize) {
        let (a, b) = (self.evals.get(&fen_of(self.pos_at(k))), self.evals.get(&fen_of(self.pos_at(k + 1))));
        let (Some((a, _)), Some((b, _))) = (a, b) else { return };
        let (class, _, best) = self.classify(self.pos_at(k), &self.mvs[k], a.as_ref(), b.as_ref());
        let best_san = if class >= Class::Inaccuracy { best.map(|b| SanPlus::from_move(self.pos_at(k).clone(), b).to_string()) } else { None };
        self.quality[k] = Some((class, best_san));
    }

    /// Rates one move from the engine's eval before (e0) and after (e1) it. Evals are for the side to move.
    /// Returns (class, win% lost, engine's best move).
    fn classify(&self, prev: &Chess, mv: &Move, e0: Option<&Ev>, e1: Option<&Ev>) -> (Class, f64, Option<Move>) {
        let after = prev.clone().play(mv.clone()).unwrap();
        let cp0 = e0.map_or(0.0, |e| e.0 as f64);
        let cp1 = e1.map_or(if after.is_checkmate() { -1000.0 } else { 0.0 }, |e| e.0 as f64);
        let (w0, w1) = (win_pct(cp0), win_pct(-cp1)); // mover's winning chances before / after
        let drop = (w0 - w1).max(0.0);
        let best = e0.and_then(|e| UciMove::from_ascii(e.1.as_bytes()).ok()?.to_move(prev).ok());
        let is_best = best.as_ref() == Some(mv);
        let second = e0.and_then(|e| e.2).map(|s| win_pct(s as f64)); // without this move, how good was the position?
        let only_move = second.is_some_and(|s| w0 - s >= 15.0);
        let class = if after.is_checkmate() { Class::Best } else if drop < 15.0 && self.book.name(&book::key(&after)).is_some() { Class::Book }
            // as chess.com describes it: a good sacrifice, not in a lost position, and not one that was winning anyway
            else if (is_best || drop < 2.0) && w1 >= 45.0 && (if is_best { second.unwrap_or(w0) } else { w0 }) < 88.0 && is_sacrifice(prev, mv) { Class::Brilliant }
            else if is_best && only_move && w1 >= 30.0 { Class::Great }
            else if is_best { Class::Best }
            else if drop < 3.0 { Class::Excellent } else if drop < 8.0 { Class::Good }
            else if drop < 15.0 { Class::Inaccuracy } else if drop < 30.0 { Class::Mistake } else { Class::Blunder };
        (class, drop, best)
    }

    fn build_review(&self, ev: &[Option<Ev>]) -> Review {
        let (mut rows, mut counts, mut sum, mut n) = (vec![], [[0u32; 9]; 2], [0.0f64; 2], [0u32; 2]);
        let (mut psum, mut pn) = ([[0.0f64; 3]; 2], [[0u32; 3]; 2]);
        for i in 0..self.mvs.len() {
            let (prev, mv) = (self.pos_at(i), &self.mvs[i]);
            let side = (prev.turn() == Color::Black) as usize;
            let (class, drop, best) = self.classify(prev, mv, ev[i].as_ref(), ev[i + 1].as_ref());
            let acc = (103.1668 * (-0.04354 * drop).exp() - 3.1669).clamp(0.0, 100.0);
            sum[side] += acc;
            n[side] += 1;
            let ph = phase_of(prev, i);
            psum[side][ph] += acc;
            pn[side][ph] += 1;
            counts[side][class as usize] += 1;
            let best_san = if class >= Class::Inaccuracy { best.map(|b| SanPlus::from_move(prev.clone(), b).to_string()) } else { None };
            rows.push(Row { class, san: self.hist.get(i).map(|h| h.1.clone()).unwrap_or_default(), best_san, color: prev.turn() });
        }
        // white's winning chances after each position, for the charts
        let series: Vec<f32> = (0..=self.mvs.len()).map(|i| {
            let pos = self.pos_at(i);
            match &ev[i] {
                Some((cp, _, _)) => win_pct((if pos.turn() == Color::White { *cp } else { -*cp }) as f64) as f32,
                None => if pos.is_checkmate() { if pos.turn() == Color::White { 0.0 } else { 100.0 } } else { 50.0 },
            }
        }).collect();
        let phase = [0, 1].map(|s| [0, 1, 2].map(|k| (pn[s][k] >= 3).then(|| psum[s][k] / pn[s][k] as f64)));
        Review { rows, acc: [sum[0] / n[0].max(1) as f64, sum[1] / n[1].max(1) as f64], counts, series, phase }
    }

    /// Per-move rating, requested right after each move so the icon shows up on the board.
    fn rate_last_move(&mut self) {
        let n = self.mvs.len();
        if n == 0 || matches!(self.mode, Mode::Puzzle(_) | Mode::Opening(_)) { return; } // puzzles and openings mark right/wrong themselves
        let todo: Vec<String> = [fen_of(self.pos_at(n - 1)), fen_of(&self.pos)].into_iter().filter(|f| !self.deep(f)).collect();
        if todo.is_empty() { self.rate(n - 1); } else { self.reviewer.add(todo, true); }
    }

    fn opening(&self, idx: usize) -> Option<&(String, String)> {
        (0..=idx.min(40)).rev().find_map(|j| self.book.name(&book::key(self.pos_at(j))))
    }

    /// Drop every move after position `i` and make it the live position (to play another move from there).
    fn truncate_to(&mut self, i: usize) {
        self.marks.clear();
        self.pos = self.hist[i].0.clone();
        self.hist.truncate(i);
        self.mvs.truncate(i);
        self.quality.truncate(i);
        self.view = None;
        self.review = None;
        self.reviewing = false;
        self.thinking = false; // any engine reply still in flight is for the old position and gets ignored
        self.anim = None;
        self.badge_t.0 = usize::MAX;
        self.last = i.checked_sub(1).and_then(|j| self.mvs[j].from().map(|f| (f, dest(&self.mvs[j]))));
    }

    /// Plays from the position being shown (live, or an earlier one picked with the arrow keys).
    fn try_move(&mut self, from: Square, to: Square) -> bool {
        let base = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        let cands: Vec<Move> = base.legal_moves().into_iter().filter(|m| m.from() == Some(from) && (dest(m) == to || m.to() == to)).collect();
        // a pawn reaching the last rank: the player picks the piece (chess.com's column of four)
        if cands.len() > 1 && cands.iter().all(|m| m.promotion().is_some()) {
            self.promo = Some((from, to));
            return true;
        }
        match cands.first().cloned() {
            Some(m) => {
                // the move of the game under review: just step to it
                let at = self.view.unwrap_or(self.hist.len());
                if self.under_review() && self.mvs.get(at) == Some(&m) { let e = self.enter.take(); self.goto(at + 1); if let (Some(a), Some((start, lift))) = (&mut self.anim, e) { (a.start, a.lift, a.dur) = (Some(start), lift, motion::DROP * motion::slow()); } return true; }
                self.branch();
                self.play(m);
                true
            }
            None => false,
        }
    }

    /// The promotion picked in the column: the move is played; None cancels it.
    fn promote(&mut self, role: Option<Role>) {
        let Some((from, to)) = self.promo.take() else { return };
        let Some(role) = role else { self.sel = None; self.enter = None; return };
        self.enter = Some((self.cell_of(to), 0.8)); // it is already there: it only settles
        let base = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        if let Some(m) = base.legal_moves().into_iter().find(|m| m.from() == Some(from) && m.to() == to && m.promotion() == Some(role)) {
            self.branch();
            self.play(m);
        }
    }

    /// Right-button drawing: same mark again removes it, same place with another colour recolours it.
    fn toggle_mark(&mut self, m: Mark) {
        let same = |a: &Mark| match (a, &m) {
            (Mark::Square(x, _), Mark::Square(y, _)) => x == y,
            (Mark::Arrow(a1, b1, _), Mark::Arrow(a2, b2, _)) => a1 == a2 && b1 == b2,
            _ => false,
        };
        match self.marks.iter().position(same) {
            Some(i) if self.marks[i] == m => { self.marks.remove(i); }
            Some(i) => self.marks[i] = m,
            None => self.marks.push(m),
        }
    }

    /// A press on a square, with the left button. The move is made on the press when a piece was already selected;
    /// otherwise my piece is picked up, and the release decides (`release`).
    fn press(&mut self, sq: Square, movable: bool) {
        if let Some(s) = self.sel.filter(|s| movable && *s != sq) { if self.try_move(s, sq) { return; } }
        let base = self.pos_at(self.view.unwrap_or(self.hist.len()));
        let mine = movable && base.board().piece_at(sq).is_some_and(|p| p.color == base.turn());
        if mine {
            sound::warm();
            self.lift = (self.sel == Some(sq), self.time);
            self.drag = Some(sq);
        }
        self.sel = mine.then_some(sq);
    }

    /// The piece in the hand is let go over `to` (None: off the board); `at` is its top left corner, in squares.
    fn release(&mut self, to: Option<Square>, at: Vec2) {
        let Some(from) = self.drag.take() else { return };
        let lift = if motion::on() { motion::LIFT } else { 1.0 };
        if let Some(to) = to.filter(|t| *t != from) {
            self.enter = Some((at, lift));
            if self.try_move(from, to) { return; }
            self.enter = None;
        }
        // back home: quickly to the square it never left, a little slower when the move wasn't legal
        if motion::on() { self.back = Some((from, at, self.time, if to == Some(from) { 0.09 } else { 0.19 } * motion::slow())); }
        if to == Some(from) && self.lift.0 { self.sel = None; } // a click on the selected piece lets it go
    }

    /// A square's place on the screen, in squares from the board's top left.
    fn cell_of(&self, sq: Square) -> Vec2 {
        let (f, rk) = (u32::from(sq.file()), u32::from(sq.rank()));
        let (c, r) = if self.flipped { (7 - f, rk) } else { (f, 7 - rk) };
        Vec2::new(c as f32, r as f32)
    }

    /// Takes back my last move (and the engine's reply, if it already answered), so I can play something else.
    fn undo(&mut self) {
        if self.main.is_some() { let at = self.view.unwrap_or(self.hist.len()); return self.goto(at.saturating_sub(1)); }
        self.empty_hand();
        self.marks.clear();
        for _ in 0..2 {
            if let Some((p, _)) = self.hist.pop() { self.pos = p; self.mvs.pop(); self.quality.pop(); }
            if self.both || self.pos.turn() == self.me { break; }
        }
        self.view = None;
        self.review = None;
        self.reviewing = false;
        self.anim = None;
        self.badge_t.0 = usize::MAX;
        self.last = self.mvs.last().and_then(|m| m.from().map(|f| (f, dest(m))));
        self.sel = None;
        self.after_move();
    }

    // ---------- engines ----------
    fn engine_path(&self, i: usize) -> PathBuf {
        match (&self.engines[i].known, &self.engines[i].path) {
            (Some(k), _) => engine::path(&engine::known()[*k]),
            (_, Some(p)) => p.clone(),
            _ => unreachable!(),
        }
    }

    fn spawn(&self, i: usize) -> Engine {
        Engine::new(&self.engine_path(i), self.tx.clone(), self.ctx.clone())
    }

    /// The engine for suggestions and reviews: more threads and hash than the one that plays.
    fn spawn_heavy(&self, i: usize) -> Engine {
        Engine::heavy(&self.engine_path(i), self.tx.clone(), self.ctx.clone())
    }

    fn add_engine(&mut self, path: PathBuf) {
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Engine".into());
        let i = match self.engines.iter().position(|e| e.path.as_ref() == Some(&path)) {
            Some(i) => i,
            None => {
                self.engines.push(EngineEntry { name, known: None, path: Some(path) });
                save_engines(&self.engines);
                self.engines.len() - 1
            }
        };
        self.opp = i;
        self.human = false;
        i18n::save_setting("human", false.into());
        self.spawn_player();
        self.msg = tr!("Engine \"{}\" adicionada e escolhida como adversária.", self.engines[i].name);
        if self.thinking { self.after_move(); }
    }

    fn poll_engines(&mut self) {
        while let Ok(m) = self.net_rx.try_recv() {
            self.cc_busy = false;
            match m {
                chesscom::Msg::Games { user, archives, loaded, games } => {
                    if user == self.cc_query {
                        self.cc_archives = archives;
                        self.cc_loaded = loaded;
                        let n = games.len();
                        self.cc_games.extend(games);
                        self.cc_games.sort_by(|a, b| b.end_time.cmp(&a.end_time));
                        if self.cc_games.is_empty() { self.cc_err = tl("Sem partidas de xadrez normal nesses meses.").into(); }
                        else if n > 0 { self.notify(0, tr!("{} partidas carregadas do {}.", n, if self.cc_site == 1 { "Lichess" } else { "chess.com" })); }
                    }
                }
                chesscom::Msg::Err(e) => self.cc_err = e,
            }
        }
        let mut fresh = false;
        if let Some(p) = self.picture.as_ref().and_then(|r| r.try_recv().ok()) { self.picture = None; self.show_picture(p); }
        while let Ok(r) = self.rx.try_recv() {
            match r {
                Reply::Play { fen, uci } if !self.both && !self.resigned && fen == fen_of(&self.pos) => {
                    if let Some(m) = UciMove::from_ascii(uci.as_bytes()).ok().and_then(|u| u.to_move(&self.pos).ok()) {
                        self.play(m);
                    }
                }
                Reply::People { fen, odds, judged, second } if self.by_people() && fen == fen_of(self.pos_at(self.view.unwrap_or(self.hist.len()))) => {
                    self.waiting_hint = false;
                    let shown = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
                    self.show_people(&shown, &odds, &judged, second);
                }
                Reply::Why { fen, moves, judged } => self.op_why(&fen, &moves, &judged),
                Reply::Hint { fen, depth, lines } if !self.by_people() && fen == fen_of(self.pos_at(self.view.unwrap_or(self.hist.len()))) => {
                    let first = std::mem::take(&mut self.waiting_hint); // later replies are the same search, deeper
                    self.hint_at = depth;
                    let shown = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
                    let stm = shown.turn();
                    let cp_of = |l: &engine::Line| if l.mate { if l.score > 0 { 1000 } else { -1000 } } else { l.score };
                    let gap = if lines.len() >= 2 { Some(cp_of(&lines[0]) - cp_of(&lines[1])) } else { None };
                    let base = explain::material(shown.board(), stm) - explain::material(shown.board(), !stm);
                    self.hints = lines.iter().enumerate().filter_map(|(k, l)| {
                        let first = UciMove::from_ascii(l.pv.first()?.as_bytes()).ok()?.to_move(&shown).ok()?;
                        let (san, why, _) = explain(&shown, &first);
                        // principal line in SAN, and where it leaves the material
                        let (mut p, mut sans) = (shown.clone(), vec![]);
                        for u in &l.pv {
                            let m = UciMove::from_ascii(u.as_bytes()).ok()?.to_move(&p).ok()?;
                            sans.push(SanPlus::from_move(p.clone(), m.clone()).to_string());
                            p = p.play(m).ok()?;
                        }
                        let mut text = why;
                        if l.mate && l.score > 0 {
                            text += " ";
                            text += &if l.score == 1 { tl("Mate forçado em 1 lance.").to_string() } else { tr!("Mate forçado em {} lances.", l.score) };
                        } else {
                            let gain = explain::material(p.board(), stm) - explain::material(p.board(), !stm) - base;
                            if gain >= 1 {
                                text += " ";
                                text += &if gain == 1 { tl("Na linha principal ganha 1 ponto de material.").to_string() } else { tr!("Na linha principal ganha {} pontos de material.", gain) };
                            }
                        }
                        if let (0, Some(g)) = (k, gap) {
                            if g >= 150 && !l.mate { text += " "; text += &tr!("É claramente a melhor: a segunda opção perde {} peões de vantagem.", format!("{:.1}", g as f32 / 100.0)); }
                        }
                        let cp = cp_of(l);
                        let white_cp = if stm == Color::White { cp } else { -cp };
                        let ev = if l.mate { format!("{}#{}", if white_cp >= 0 { "+" } else { "-" }, l.score.abs()) } else { format!("{:+.1}", white_cp as f32 / 100.0) };
                        Some(Hint { san, text, line: numbered(&shown, &sans), ev, white_cp, role: first.role(), color: stm, from: first.from()?, to: dest(&first), played: None })
                    }).collect();
                    if let Some(h) = self.hints.first() { self.eval_cp = h.white_cp; self.eval_mate = h.ev.contains('#'); }
                    if first { self.hints_t0 = self.time; }
                }
                Reply::Dead(name) => {
                    if self.opp == 0 && self.ana == 0 && self.rev.0 == 0 {
                        self.msg = tr!("O motor \"{}\" não arranca.", name);
                    } else {
                        // a user-added engine failed: fall back to the built-in one
                        self.msg = tr!("A engine \"{}\" parou ou não é UCI. Voltei ao {}.", name, self.engines[0].name);
                        self.opp = 0;
                        self.ana = 0;
                        self.player = self.spawn(0);
                        self.analyst = self.spawn_heavy(0);
                        self.reviewing = false;
                        self.set_reviewer(0, self.rev.1);
                        self.after_move();
                    }
                }
                Reply::Eval { fen, ev, last } => {
                    if !last && self.deep(&fen) { continue; }
                    self.evals.insert(fen.clone(), (ev, last));
                    if let Some(k) = (0..=self.hist.len()).rev().find(|&k| fen_of(self.pos_at(k)) == fen) {
                        if k > 0 { self.rate(k - 1); }
                        if k < self.mvs.len() { self.rate(k); }
                    }
                    fresh = true;
                }
                _ => {}
            }
        }
        if fresh { self.check_review(); }
    }

    // ---------- screenshot import ----------
    fn templates(&mut self) -> &mut std::sync::Arc<vision::Templates> {
        self.tpl.get_or_insert_with(|| std::sync::Arc::new(vision::Templates::new(&skin::known_shapes())))
    }

    /// Reads a screenshot in the background: a big one can take a few seconds.
    fn load_image(&mut self, img: image::RgbImage) {
        let (tpl, ctx) = (self.templates().clone(), self.ctx.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let _ = tx.send(moves::read_picture(&img, &tpl)); ctx.request_repaint(); });
        self.picture = Some(rx);
        self.notify(0, tl("A ler o print…"));
    }

    /// The screenshot was read: show the game or the position, and say how it went.
    fn show_picture(&mut self, p: moves::Picture) {
        let ok = match p {
            moves::Picture::Game(moves, at) => {
                let mut pos = Chess::default();
                let sans = moves.into_iter().map(|m| { let s = SanPlus::from_move(pos.clone(), m.clone()).to_string(); pos.play_unchecked(m); s }).collect();
                self.load_pgn_game(&pgn::Game { headers: vec![], moves: sans });
                if at > 0 { self.view = (at < self.hist.len()).then_some(at); }
                self.msg = tr!("Partida lida do print: {} lances.", self.mvs.len());
                true
            }
            moves::Picture::Board(scan) => {
                let white_top = vision::white_on_top(&scan.grid);
                self.import = Some(Import { grid: scan.grid, sils: scan.sils, white_top, white_to_move: scan.turn.map_or(!white_top, |t| t == Color::White), edit: false });
                self.brush = None;
                self.tab = 0; // show it, wherever the picture was pasted
                self.panel_tab = 0;
                self.apply_import(tl("Posição lida do print. Se houver peças mal lidas, corrige-as com o editor."))
            }
            moves::Picture::Nothing(e) => { self.msg = e; false }
        };
        let m = self.msg.clone();
        self.notify(if ok { 0 } else { 1 }, m);
    }

    /// Builds the position from the (possibly edited) scan. If it is illegal with the chosen side to move,
    /// tries the other side before giving up.
    fn apply_import(&mut self, ok_msg: &str) -> bool {
        let Some(i) = &self.import else { return false };
        let (grid, white_top, wtm) = (i.grid, i.white_top, i.white_to_move);
        let parse = |wtm: bool| -> Result<Chess, String> {
            vision::grid_to_fen(&grid, white_top, wtm).parse::<Fen>().map_err(|e| e.to_string())
                .and_then(|f| f.into_position::<Chess>(CastlingMode::Standard).map_err(|e| pos_error(&e.to_string())))
        };
        let (pos, wtm, adjusted) = match parse(wtm) {
            Ok(p) => (Ok(p), wtm, false),
            Err(e) => match parse(!wtm) { Ok(p) => (Ok(p), !wtm, true), Err(_) => (Err(e), wtm, false) },
        };
        if let Some(i) = self.import.as_mut() { i.white_to_move = wtm; }
        match pos {
            Ok(p) => {
                self.leave_training();
                self.me = p.turn();
                self.flipped = white_top; // show it like the screenshot
                self.pos = p;
                self.loaded = None;
                self.reset_history();
                self.last = None;
                self.sel = None;
                self.msg = if adjusted { format!("{ok_msg} {}", tl("(Ajustei de quem é a vez para a posição ser legal.)")) } else { ok_msg.to_string() };
                self.after_move();
                true
            }
            Err(e) => { self.msg = tr!("A posição lida não é legal: {}. Corrige as peças com o editor ou muda a vez.", e); false }
        }
    }

    /// Put (or erase) a piece on a square of the scanned position.
    fn edit_square(&mut self, sq: Square, piece: Option<shakmaty::Piece>) {
        let Some(i) = self.import.as_mut() else { return };
        let (r, c) = vision::grid_index(u32::from(sq.file()) as usize, u32::from(sq.rank()) as usize, i.white_top);
        i.grid[r][c] = piece.map(|p| (p.color, p.role));
        self.apply_import(tl("Posição editada."));
    }

    /// Remember the piece shapes of the current (corrected) scan, so the next screenshots of this style read right.
    fn learn_import(&mut self) {
        let Some(i) = &self.import else { return };
        let n = std::sync::Arc::make_mut(self.tpl.get_or_insert_with(|| std::sync::Arc::new(vision::Templates::new(&skin::known_shapes())))).learn(&i.grid, &i.sils);
        self.msg = tr!("Aprendi {} peças deste print. Os próximos prints com este estilo devem sair melhores.", n);
    }

    /// Ctrl+V: a screenshot becomes a position, PGN text becomes a game. Always says what happened.
    fn paste_any(&mut self) {
        self.last_paste = self.time;
        if let Ok(d) = arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            if let Some(im) = image::RgbaImage::from_raw(d.width as u32, d.height as u32, d.bytes.into_owned()) {
                return self.paste_image(image::DynamicImage::ImageRgba8(im).to_rgb8());
            }
        }
        if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            if self.try_pgn(&t) { let m = self.msg.clone(); return self.notify(0, if m.is_empty() { tl("Partida importada.").to_string() } else { m }); }
        }
        self.notify(1, tl("Na área de transferência não há um print nem um PGN."));
    }

    fn paste_image(&mut self, img: image::RgbImage) {
        self.last_paste = self.time;
        self.load_image(img);
    }

    fn open_file(&mut self, path: &std::path::Path) {
        let is_pgn = path.extension().map_or(false, |e| e.eq_ignore_ascii_case("pgn") || e.eq_ignore_ascii_case("txt"));
        if is_pgn {
            match std::fs::read_to_string(path) {
                Ok(t) => { self.pgn_text = t.clone(); if !self.try_pgn(&t) { self.msg = tl("Não encontrei nenhuma partida neste ficheiro.").into(); } }
                Err(e) => self.msg = tr!("Não consegui abrir o ficheiro: {}", e),
            }
            return;
        }
        match image::open(path) {
            Ok(im) => self.load_image(im.to_rgb8()),
            Err(e) => self.msg = tr!("Não consegui abrir a imagem: {}", e),
        }
    }

    fn status(&self) -> String {
        if self.both {
            let check = if self.pos.is_check() { tl(" (xeque!)") } else { "" };
            if self.pos.is_checkmate() { return if self.pos.turn() == Color::Black { tl("Xeque-mate. Ganham as brancas.") } else { tl("Xeque-mate. Ganham as pretas.") }.into(); }
            if self.pos.is_game_over() { return tl("Empate.").into(); }
            return format!("{}{check}", if self.pos.turn() == Color::White { tl("Vez das brancas") } else { tl("Vez das pretas") });
        }
        if self.pos.is_checkmate() {
            return if self.pos.turn() == self.me { tl("Xeque-mate. Perdeste.").into() } else { tl("Xeque-mate. Ganhaste!").into() };
        }
        if self.pos.is_game_over() { return tl("Empate.").into(); }
        if self.pos.turn() == self.me { format!("{}{}", tl("A tua vez"), if self.pos.is_check() { tl(" (xeque!)") } else { "" }) } else if self.human && matches!(self.mode, Mode::Free) { tl("O Humano está a pensar…").into() } else { tl("A engine está a pensar…").into() }
    }

    // ---------- UI ----------
    fn board_ui(&mut self, ui: &mut egui::Ui, side: f32) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        self.board_rect = rect;
        let cell = side / 8.0;
        let flipped = self.flipped;
        let now = self.time;
        self.fit_pieces((cell * ui.ctx().pixels_per_point()).round() as u32);
        // when browsing with the arrow keys we draw an earlier position (read-only)
        let live = self.view.is_none();
        let shown: Chess = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        let to_sq = |p: Pos2| -> Option<Square> {
            if !rect.contains(p) { return None; }
            let (c, r) = ((((p.x - rect.left()) / cell) as u32).min(7), (((p.y - rect.top()) / cell) as u32).min(7));
            let (f, rk) = if flipped { (7 - c, r) } else { (c, 7 - r) };
            Some(Square::from_coords(shakmaty::File::new(f), shakmaty::Rank::new(rk)))
        };

        // moves are allowed on any shown position (playing from an earlier one drops the later moves)
        let editing = self.import.is_some() && self.brush.is_some();
        let trying = self.under_review(); // any move may be tried in a game under review
        let movable = !editing && !shown.is_game_over() && (trying || !self.resigned && (self.both || shown.turn() == self.me)) && !(self.thinking && live) && self.can_move(live);
        // the promotion column: Q, N, R, B from the promotion square toward the middle of the board
        let promo_col: Vec<(Square, Role)> = self.promo.map(|(_, to)| {
            let down = if to.rank() == shakmaty::Rank::Eighth { -1 } else { 1 };
            [Role::Queen, Role::Knight, Role::Rook, Role::Bishop].into_iter().enumerate()
                .map(|(k, r)| (Square::from_coords(to.file(), shakmaty::Rank::new((u32::from(to.rank()) as i32 + down * k as i32) as u32)), r)).collect()
        }).unwrap_or_default();
        let promo_open = !promo_col.is_empty();
        // egui can draw a frame twice: only the first time acts on the mouse
        let first = ui.ctx().current_pass_index() == 0;
        let (down, up, held) = ui.input(|i| (first && i.pointer.primary_pressed(), first && i.pointer.primary_released(), i.pointer.primary_down()));
        let pressed = down && (resp.is_pointer_button_down_on() || resp.clicked());
        let ptr = ui.ctx().pointer_interact_pos();
        // a new press picks (the column may have opened on the press before, whose release must not count)
        if promo_open && (pressed || first && resp.secondary_clicked()) {
            let pick = if pressed { promo_col.iter().find(|(s, _)| Some(*s) == ptr.and_then(to_sq)).map(|x| x.1) } else { None };
            self.promote(pick);
        }
        // right button, chess.com style: drag = arrow, click = square; Shift / Ctrl / Alt pick the colour
        let mods = ui.input(|i| i.modifiers);
        let mark_col: u8 = if mods.shift { 1 } else if mods.ctrl || mods.command { 2 } else if mods.alt { 3 } else { 0 };
        // the square where the button went down (by the time a drag is recognised the pointer may be past it)
        if resp.drag_started_by(egui::PointerButton::Secondary) { self.mark_from = ui.input(|i| i.pointer.press_origin()).and_then(to_sq); }
        if first && resp.drag_stopped_by(egui::PointerButton::Secondary) {
            if let (Some(a), Some(b)) = (self.mark_from.take(), ui.ctx().pointer_interact_pos().and_then(to_sq)) {
                self.toggle_mark(if a == b { Mark::Square(a, mark_col) } else { Mark::Arrow(a, b, mark_col) });
            }
        }
        if first && resp.secondary_clicked() && !promo_open {
            if let Some(sq) = resp.interact_pointer_pos().and_then(to_sq) { self.toggle_mark(Mark::Square(sq, mark_col)); }
        }
        // the left button moves pieces, and answers on the press, not on the release
        let hand = |q: Pos2| (rect.clamp(q) - rect.min) / cell - Vec2::splat(0.5); // the held piece's top left, in squares
        if pressed {
            if !matches!(self.mode, Mode::Example) { self.marks.clear(); } // a left press wipes the drawings (not a lesson's arrows)
            if let (Some(sq), false, false) = (ptr.and_then(to_sq), promo_open, editing) { self.press(sq, movable); }
        }
        if up && self.drag.is_some() { if let Some(q) = ptr { self.release(to_sq(q), hand(q)); } }
        if !held { self.drag = None; } // let go where the window couldn't see it
        if let (true, Some(brush), Some(sq)) = (first && editing && resp.clicked(), self.brush, resp.interact_pointer_pos().and_then(to_sq)) { self.edit_square(sq, brush); }

        // what is shown may have just changed
        let live = self.view.is_none();
        let shown: Chess = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        let shown_idx = self.view.unwrap_or(self.hist.len());
        let last = match self.view { None => self.last, Some(0) => None, Some(i) => self.mvs.get(i - 1).and_then(|m| m.from().map(|f| (f, dest(m)))) };
        let cells: [Vec2; 64] = std::array::from_fn(|i| self.cell_of(Square::new(i as u32)));
        let pos_of = |sq: Square| rect.min + cells[u32::from(sq) as usize] * cell;
        let legal: Vec<Move> = self.sel.filter(|_| movable).map(|s| shown.legal_moves().into_iter().filter(|m| m.from() == Some(s)).collect()).unwrap_or_default();
        let over = if resp.hovered() || self.drag.is_some() { ptr.and_then(to_sq) } else { None };
        if self.drag.is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing); }
        else if let Some(sq) = over.filter(|_| movable && !promo_open) {
            if shown.board().piece_at(sq).is_some_and(|p| p.color == shown.turn()) { ui.ctx().set_cursor_icon(egui::CursorIcon::Grab); }
            else if legal.iter().any(|m| dest(m) == sq) { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        }

        let anim = self.anim.filter(|a| a.idx == shown_idx && now - a.t0 < a.len());
        let landed = anim.map_or(0.0, |a| a.t0 + a.dur); // when the piece on its way arrives; 0 = nothing is moving (not `now`: that would push what waits for it forward for ever)
        let mut moving = anim.is_some();
        let p = ui.painter_at(rect.expand(cell * 0.3).intersect(ui.ctx().content_rect()));
        self.draw_board(&p, rect);

        // ---- the squares: last move, selection, drawings, check, coordinates, where the piece can go
        let cls = if shown_idx > 0 { self.quality.get(shown_idx - 1).and_then(|q| q.as_ref()).map(|q| q.0) } else { None };
        // in a review the last move takes the colour of its rating, as on chess.com
        let hl = cls.filter(|_| self.review.is_some()).map_or(skin::highlight(), |c| c.color().gamma_multiply(0.55));
        let textured = skin::highlight().a() != 128;
        let king_chk = if shown.is_check() { shown.board().king_of(shown.turn()) } else { None };
        let font = f_semi((cell * 0.19).max(9.0));
        for i in 0..64u32 {
            let sq = Square::new(i);
            let r0 = Rect::from_min_size(pos_of(sq), Vec2::splat(cell));
            let at = cells[i as usize];
            let round = skin::square_corner(rect, at.x as u32, at.y as u32);
            let light = sq.is_light();
            if last.is_some_and(|(a, b)| a == sq || b == sq) { p.rect_filled(r0, round, hl); }
            else if movable && self.sel == Some(sq) { p.rect_filled(r0, round, skin::highlight()); }
            for m in &self.marks { if let Mark::Square(ms, c) = m { if *ms == sq { p.rect_filled(r0, round, square_color(*c)); } } }
            if king_chk == Some(sq) {
                // once, when the check lands on the live position, the glow opens up
                if self.check_t.0 != shown_idx { self.check_t = (shown_idx, if live { landed.max(now) } else { 0.0 }); }
                let k = if motion::on() { ((now - self.check_t.1) / 0.22) as f32 } else { 1.0 };
                if k < 1.0 { moving = true; }
                let e = motion::ease_out(k);
                if k > 0.0 { skin::draw_check(&p, r0.center(), cell * (0.6 + 0.4 * e), e); }
            }
            let txt = if light { crate::dark() } else { crate::light() };
            let pad = cell * 0.055;
            if at.x == 0.0 { p.text(r0.left_top() + Vec2::new(pad, pad * 0.6), egui::Align2::LEFT_TOP, sq.rank().char(), font.clone(), txt); }
            if at.y == 7.0 { p.text(r0.right_bottom() - Vec2::new(pad, pad * 0.4), egui::Align2::RIGHT_BOTTOM, sq.file().char(), font.clone(), txt); }
            if let Some(m) = legal.iter().find(|m| dest(m) == sq) {
                let c = Color32::from_black_alpha(if textured { 56 } else { 36 });
                if shown.board().piece_at(sq).is_some() || m.is_en_passant() { p.circle_stroke(r0.center(), cell * 0.455, Stroke::new(cell * 0.09, c)); } else { p.circle_filled(r0.center(), cell * 0.165, c); }
            }
        }
        if let Some(sq) = over.filter(|_| self.drag.is_some()) {
            let at = cells[u32::from(sq) as usize];
            p.rect_stroke(Rect::from_min_size(pos_of(sq), Vec2::splat(cell)), skin::square_corner(rect, at.x as u32, at.y as u32), Stroke::new(cell * 0.05, Color32::from_white_alpha(176)), egui::StrokeKind::Inside);
        }

        // ---- the pieces
        let size = Vec2::splat(cell);
        let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let at_cell = |c: Vec2, scale: f32| Rect::from_min_size(rect.min + c * cell, size).scale_from_center(scale);
        let mated = if shown.is_checkmate() { shown.board().king_of(shown.turn()) } else { None };
        // a piece on its way home (let go where it can't move)
        let back = self.back.filter(|b| now - b.2 < b.3);
        let rook = anim.and_then(|a| a.rook);
        let hidden_pawn = self.promo.map(|x| x.0); // it stands on the last rank, as the column of four
        for i in 0..64u32 {
            let sq = Square::new(i);
            if self.drag == Some(sq) && ptr.is_some() || anim.is_some_and(|a| a.to == sq) || rook.is_some_and(|r| r.1 == sq) || back.is_some_and(|b| b.0 == sq) || mated == Some(sq) || hidden_pawn == Some(sq) { continue; }
            if let Some(pc) = shown.board().piece_at(sq) { skin::draw_piece(&p, self.piece(pc), Rect::from_min_size(pos_of(sq), size), Color32::WHITE); }
        }
        if let Some(a) = anim {
            let k = ((now - a.t0) / a.dur).clamp(0.0, 1.0) as f32;
            if let Some((sq, pc)) = a.capture {
                // the captured piece gives way as the other one arrives
                let out = if a.start.is_some() { k } else { ((k - 0.3) / 0.6).clamp(0.0, 1.0) };
                if out < 1.0 { p.image(self.piece(pc), at_cell(cells[u32::from(sq) as usize], 1.0 - 0.15 * out), full, Color32::from_white_alpha((255.0 * (1.0 - out)) as u8)); }
            }
            let between = |from: Vec2, to: Vec2, k: f32| from + (to - from) * motion::ease_slide(k);
            if let Some((f, t)) = a.rook {
                let k = ((now - a.t0) / (motion::ROOK * motion::slow())) as f32;
                if let Some(pc) = shown.board().piece_at(t) { p.image(self.piece(pc), at_cell(between(cells[u32::from(f) as usize], cells[u32::from(t) as usize], k), 1.0), full, Color32::WHITE); }
            }
            if let Some(pc) = shown.board().piece_at(a.to) {
                let to = cells[u32::from(a.to) as usize];
                let c = between(a.start.unwrap_or(cells[u32::from(a.from) as usize]), to, k);
                let mut scale = a.lift + (1.0 - a.lift) * motion::ease_slide(k);
                let mut shown_pc = pc;
                if let Some(pawn) = a.pawn { if k < 1.0 { shown_pc = pawn; } else { scale = 0.8 + 0.2 * motion::ease_out(((now - a.t0 - a.dur) / PROMO_SECS) as f32); } }
                let r = at_cell(c, scale);
                if a.lift > 1.0 { skin::draw_lifted(&p, self.piece(shown_pc), r, (scale - 1.0) / (motion::LIFT - 1.0)); } else { p.image(self.piece(shown_pc), r, full, Color32::WHITE); }
            }
        }
        // the beaten king falls, once the mating piece has landed
        if let Some((sq, pc)) = mated.and_then(|k| shown.board().piece_at(k).map(|p| (k, p))) {
            if self.mate_t.0 != shown_idx { self.mate_t = (shown_idx, landed.max(now) + 0.2, false); }
            let k = if motion::on() { ((now - self.mate_t.1) / motion::FALL) as f32 } else { 1.0 };
            if k < 1.0 { moving = true; }
            if k >= 0.6 && !std::mem::replace(&mut self.mate_t.2, true) && k < 1.0 { sound::play(sound::Snd::Tap); }
            skin::draw_fallen(&p, self.piece(pc), Rect::from_min_size(pos_of(sq), size), motion::fall(k));
        }
        let mid = |sq: Square| pos_of(sq) + size / 2.0;
        // checkmate: a crown on the winner's king
        if let (true, Some(k)) = (mated.is_some(), shown.board().king_of(!shown.turn())) {
            let b = pos_of(k) + Vec2::new(cell * 0.84, cell * 0.16);
            p.circle_filled(b + Vec2::new(0.0, cell * 0.015), cell * 0.18, Color32::from_black_alpha(70));
            p.circle_filled(b, cell * 0.17, GOLD);
            ico(&p, Ico::Crown, b, cell * 0.2, Color32::from_rgb(26, 18, 4));
        }
        // the rating of the last move lands on the corner of its square, after the piece
        if let Some(class) = cls {
            if self.badge_t.0 != shown_idx { self.badge_t = (shown_idx, now); }
            let t0 = self.badge_t.1.max(landed);
            let t = if motion::on() { ((now - t0) / 0.24).clamp(0.0, 1.0) as f32 } else { 1.0 };
            if t < 1.0 { moving = true; }
            let c = pos_of(dest(&self.mvs[shown_idx - 1])) + Vec2::new(cell * 0.86, cell * 0.14);
            if now >= t0 { draw_icon(&p, c, cell * 0.19 * (0.6 + 0.4 * motion::ease_out_back(t)), class); }
        }
        // top-3 arrows (fade in)
        let fade = ((now - self.hints_t0) / 0.25).clamp(0.0, 1.0) as f32;
        for (i, h) in self.hints.iter().enumerate().filter(|_| !promo_open) {
            let col = Color32::from_rgba_unmultiplied(10, 123, 214, ([190.0, 135.0, 90.0][i] * fade) as u8);
            skin::draw_arrow(&p, mid(h.from), mid(h.to), cell, col, skin::knight_jump(h.from, h.to));
            // rank badge on the destination square (top-left corner; top-right is for the move rating icon)
            let badge = mid(h.to) + Vec2::new(-cell * 0.33, -cell * 0.33);
            let badge = badge + Vec2::new(cell * 0.29 * self.hints[..i].iter().filter(|o| o.to == h.to).count() as f32, 0.0); // side by side on the same square
            p.circle_filled(badge, cell * 0.14, Color32::from_rgba_unmultiplied(10, 123, 214, (255.0 * fade) as u8));
            p.text(badge, egui::Align2::CENTER_CENTER, i + 1, f_semi(cell * 0.19), Color32::from_white_alpha((255.0 * fade) as u8));
        }
        // arrows drawn by the user (above the pieces) + the one being dragged
        let preview = if resp.dragged_by(egui::PointerButton::Secondary) {
            self.mark_from.zip(ptr.and_then(to_sq)).filter(|(a, b)| a != b).map(|(a, b)| Mark::Arrow(a, b, mark_col))
        } else { None };
        for (m, k) in self.marks.iter().copied().map(|m| (m, 1.0)).chain(preview.map(|m| (m, 0.8))) {
            if let Mark::Arrow(a, b, c) = m { skin::draw_arrow(&p, mid(a), mid(b), cell, arrow_color(c).gamma_multiply(k), skin::knight_jump(a, b)); }
        }
        if promo_open {
            p.rect_filled(rect, skin::corner(rect), Color32::from_black_alpha(90));
            let col = promo_col.iter().map(|(sq, _)| Rect::from_min_size(pos_of(*sq), size)).reduce(Rect::union).unwrap_or(rect);
            let r = (cell * 0.08) as u8;
            p.rect_filled(col.translate(Vec2::new(0.0, cell * 0.06)).expand(cell * 0.03), r, Color32::from_black_alpha(80));
            p.rect_filled(col, r, Color32::from_rgb(246, 243, 235));
            let color = shown.turn();
            for (sq, role) in &promo_col {
                let r = Rect::from_min_size(pos_of(*sq), size);
                let hot = over == Some(*sq);
                if hot { p.rect_filled(r.shrink(cell * 0.05), cell * 0.08, GOLD); }
                p.image(self.tex[&(color, *role)].id(), r.shrink(if hot { 0.0 } else { cell * 0.06 }), full, Color32::WHITE);
            }
            if over.is_some() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        }
        if let Some((sq, from, t0, dur)) = back {
            moving = true;
            let k = motion::ease_slide(((now - t0) / dur) as f32);
            if let Some(pc) = shown.board().piece_at(sq) { skin::draw_lifted(&p, self.piece(pc), at_cell(from + (cells[u32::from(sq) as usize] - from) * k, motion::LIFT + (1.0 - motion::LIFT) * k), 1.0 - k); }
        }
        if let (Some(d), Some(q)) = (self.drag, ptr) {
            let k = if motion::on() { motion::ease_out(((now - self.lift.1) / 0.1) as f32) } else { 1.0 };
            if k < 1.0 { moving = true; }
            if let Some(pc) = shown.board().piece_at(d) { skin::draw_lifted(&p, self.piece(pc), at_cell(hand(q), 1.0 + (motion::LIFT - 1.0) * k), k); }
        }
        if moving { ui.ctx().request_repaint(); }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        self.time = ctx.input(|i| i.time);
        self.dev_screenshot(ctx);
        if self.playing {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            if self.time - self.play_t > 0.9 {
                self.play_t = self.time;
                let cur = self.view.unwrap_or(self.hist.len());
                if cur < self.hist.len() { self.goto(cur + 1); }
                if cur + 1 >= self.hist.len() { self.playing = false; }
            }
        }
        self.poll_engines();
        // An uncapped search pauses while no board is on screen (play, analysis, lessons), and starts again on return.
        let on_board = self.board_on_screen() && !self.reviewing;
        if self.hint_deep && !on_board { self.stop_deep_hint(); self.hint_paused = true; }
        if self.hint_paused && on_board { self.hint_paused = false; self.request_hints(); }
        self.poll_update();
        self.tick_training();
        self.tick_opening();
        // shortcuts: F = flip, Ctrl+V = paste screenshot, dropped file = import.
        // egui turns Ctrl+V into Paste(text) or PasteImage(picture), or into nothing at all when the clipboard
        // holds neither (then only the V key coming back up arrives): every case ends in paste_any / paste_image.
        let (flip, paste_text, paste_img, v_up, dropped) = ctx.input(|i| (
            i.key_pressed(egui::Key::F) && !i.modifiers.command,
            i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
            i.events.iter().find_map(|e| if let egui::Event::PasteImage(im) = e { Some(im.clone()) } else { None }),
            i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } if modifiers.command)),
            i.raw.dropped_files.iter().find_map(|f| Some(f.path().to_path_buf())),
        ));
        let paste = paste_text || v_up && self.time - self.last_paste > 1.0;
        if flip { self.flipped = !self.flipped; }
        // ←/→ step through the game, Home/End jump to start/live. Consumed so a focused slider doesn't take them.
        let (l, r, h, e) = ctx.input_mut(|i| {
            let m = egui::Modifiers::NONE;
            (i.consume_key(m, egui::Key::ArrowLeft), i.consume_key(m, egui::Key::ArrowRight), i.consume_key(m, egui::Key::Home), i.consume_key(m, egui::Key::End))
        });
        let cur = self.view.unwrap_or(self.hist.len());
        if l { self.goto(cur.saturating_sub(1)); }
        if r { self.goto(cur + 1); }
        if h { self.goto(0); }
        if e { self.goto(usize::MAX); }
        if l || r || h || e { self.anim = None; } // keyboard stepping is done hundreds of times: no slide
        if !ctx.egui_wants_keyboard_input() { // inside a text box, Ctrl+V is just text
            if let Some(im) = paste_img {
                let [w, h] = im.size;
                self.paste_image(image::RgbImage::from_fn(w as u32, h as u32, |x, y| { let c = im.pixels[y as usize * w + x as usize]; image::Rgb([c.r(), c.g(), c.b()]) }));
            } else if paste { self.paste_any(); }
        }
        if let Some(p) = dropped { self.open_file(&p); }
    }

    /// Dev: GAMBITO_MOUSE="3.0:d:e2 3.3:m:e4 3.6:u:e4" moves the mouse over the board by itself: at that second, d / u =
    /// left button down / up, r / t = right button down / up, m = move there,
    /// n / b = the right / left arrow key (the square doesn't matter). Anywhere else in the window: "3.0:d:950,600".
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        static STEPS: std::sync::OnceLock<Vec<(f64, char, Result<Square, Pos2>)>> = std::sync::OnceLock::new();
        let steps = STEPS.get_or_init(|| std::env::var("GAMBITO_MOUSE").unwrap_or_default().split_whitespace().filter_map(|t| {
            let mut it = t.split(':');
            Some((it.next()?.parse().ok()?, it.next()?.chars().next()?, { let at = it.next()?; match at.split_once(',') { Some((x, y)) => Err(Pos2::new(x.parse().ok()?, y.parse().ok()?)), None => Ok(at.parse().ok()?) } }))
        }).collect());
        // a window opened to be photographed ignores the real mouse, so nobody's hand changes the picture
        if dev_window() { raw.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone | egui::Event::PointerButton { .. } | egui::Event::MouseWheel { .. })); }
        let Some(&(at, kind, sq)) = steps.get(self.dev_mouse) else { return };
        ctx.request_repaint();
        if self.time < at { return; }
        self.dev_mouse += 1;
        let pos = sq.map_or_else(|p| p, |sq| self.board_rect.min + (self.cell_of(sq) + Vec2::splat(0.5)) * self.board_rect.width() / 8.0);
        if matches!(kind, 'n' | 'b') { for pressed in [true, false] { raw.events.push(egui::Event::Key { key: if kind == 'n' { egui::Key::ArrowRight } else { egui::Key::ArrowLeft }, physical_key: None, pressed, repeat: false, modifiers: Default::default() }); } return; }
        raw.events.push(egui::Event::PointerMoved(pos));
        if kind != 'm' {
            let button = if matches!(kind, 'd' | 'u') { egui::PointerButton::Primary } else { egui::PointerButton::Secondary };
            raw.events.push(egui::Event::PointerButton { pos, button, pressed: matches!(kind, 'd' | 'r'), modifiers: Default::default() });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let t0 = std::time::Instant::now();
        self.screens(ui); // src/screens.rs
        // dev: GAMBITO_PERF=1 prints, every second, the frames drawn, the average time of our own drawing code, and why
        if std::env::var_os("GAMBITO_PERF").is_some() {
            thread_local! { static ST: std::cell::Cell<(f64, u32, f64)> = const { std::cell::Cell::new((0.0, 0, 0.0)) }; }
            // who asked for this frame (the first few causes, by file:line)
            thread_local! { static WHY: std::cell::RefCell<std::collections::BTreeMap<String, u32>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) }; }
            WHY.with(|w| for c in ui.ctx().repaint_causes() { *w.borrow_mut().entry(format!("{}:{} {}", c.file.rsplit(['\\', '/']).next().unwrap_or(""), c.line, c.reason)).or_default() += 1; });
            let (start, n, ms) = ST.get();
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| eprintln!("startup first frame: {:.0} ms after main", START.get().map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0)));
            let ms = ms + t0.elapsed().as_secs_f64() * 1000.0;
            if self.time - start >= 1.0 {
                eprintln!("perf t={:.0} frames={} avg_ui={:.2}ms tab={} anim={} engines_busy={}", self.time, n + 1, (ms) / (n + 1) as f64, self.tab, self.anim.is_some(), self.thinking || self.waiting_hint);
                if n > 0 { WHY.with(|w| eprintln!("   causes: {:?}", w.borrow())); }
                WHY.with(|w| w.borrow_mut().clear());
                ST.set((self.time, 0, 0.0));
            } else { ST.set((start, n + 1, ms)); }
        }
    }
}

// ---------- look: warm greys, gold and white (design-html/css/app.css) ----------
const BG: Color32 = Color32::from_rgb(38, 36, 33);
const RAIL: Color32 = Color32::from_rgb(28, 27, 25);
const PANEL: Color32 = Color32::from_rgb(30, 28, 26);
const HEAD: Color32 = Color32::from_rgb(25, 24, 22);     // top and bottom of the panel
const CARD: Color32 = Color32::from_rgb(43, 41, 38);
const CARD2: Color32 = Color32::from_rgb(43, 41, 38);
const FACE: Color32 = Color32::from_rgb(58, 56, 53);     // a button
const FACE_HI: Color32 = Color32::from_rgb(69, 66, 62);  // ... under the mouse
const ROW_ALT: Color32 = Color32::from_rgb(25, 24, 22);
const LINE: Color32 = Color32::from_rgb(51, 49, 45);
const LINE2: Color32 = Color32::from_rgb(69, 66, 62);
const CREAM: Color32 = Color32::WHITE;
const TEXT2: Color32 = Color32::from_rgb(220, 217, 212);
const MUTED: Color32 = Color32::from_rgb(156, 152, 147);
const GOLD: Color32 = Color32::from_rgb(240, 182, 62);
const GOLD_HI: Color32 = Color32::from_rgb(255, 201, 85);
const GOLD_LO: Color32 = Color32::from_rgb(200, 146, 31);
const GOLD_BG: Color32 = Color32::from_rgb(59, 50, 31);
const GOLD_LINE: Color32 = Color32::from_rgb(146, 113, 46);
/// The suggestions: their numbers and bars.
const BLUE: Color32 = Color32::from_rgb(27, 111, 209);
const INK: Color32 = Color32::from_rgb(28, 20, 4);       // text on gold
const POS: Color32 = Color32::from_rgb(129, 182, 76);
const NEG: Color32 = Color32::from_rgb(229, 101, 79);
const AMBER: Color32 = Color32::from_rgb(240, 200, 60);
const IVORY: Color32 = Color32::from_rgb(241, 236, 224); // white's side of the evaluation
const UV: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1.0, y: 1.0 } };

/// Dev: with GAMBITO_PERF=1, prints how long `f` took (startup work).
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t0 = std::time::Instant::now();
    let v = f();
    if std::env::var_os("GAMBITO_PERF").is_some() { eprintln!("startup {what}: {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0); }
    v
}

fn f_semi(size: f32) -> egui::FontId { egui::FontId::new(size, egui::FontFamily::Name("bold".into())) }
fn f_med(size: f32) -> egui::FontId { egui::FontId::new(size, egui::FontFamily::Name("semibold".into())) }
/// The letters of the name (Outfit): for "Gambito" and the titles of the big cards.
fn f_brand(size: f32) -> egui::FontId { egui::FontId::new(size, egui::FontFamily::Name("brand".into())) }
fn f_text(size: f32) -> egui::FontId { egui::FontId::proportional(size) }
fn text(t: impl Into<String>, size: f32, col: Color32) -> egui::RichText { egui::RichText::new(t).size(size).color(col) }
fn semi(t: impl Into<String>, size: f32) -> egui::RichText { egui::RichText::new(t).font(f_semi(size)) }
fn med(t: impl Into<String>, size: f32) -> egui::RichText { egui::RichText::new(t).font(f_med(size)) }

/// Card that fills the width of its parent.
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(CARD).corner_radius(5.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(10.0);
}

/// Evaluation pill: cream when white is better, dark when black is.
fn eval_pill(ui: &mut egui::Ui, text: &str, white_better: bool, size: f32) {
    let (bg, fg) = if white_better { (IVORY, Color32::from_rgb(26, 23, 18)) } else { (LINE2, CREAM) };
    egui::Frame::new().fill(bg).corner_radius(size * 0.45).inner_margin(egui::Margin::symmetric((size * 0.62) as i8, (size * 0.14) as i8)).show(ui, |ui| {
        ui.label(semi(text, size).color(fg));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Ico { Bars, Book, ChevL, ChevR, ChevD, SkipPrev, SkipNext, Play, Pause, Flip, Restart, Pencil, Image, Copy, CheckCircle, Target,
    Download, Dots, Folder, List, Bulb, Undo, Trophy, Crown, Bolt, Cross, Flag, King, Knight, Users, Turn }

/// Small vector icons, drawn with strokes so they take any colour and size.
fn ico(p: &egui::Painter, k: Ico, c: Pos2, s: f32, col: Color32) {
    let u = s / 24.0;
    let pt = |x: f32, y: f32| c + Vec2::new((x - 12.0) * u, (y - 12.0) * u);
    let sw = Stroke::new((1.8 * u).max(1.2), col);
    let line = |pts: &[(f32, f32)]| { p.add(egui::Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), sw)); };
    let closed = |pts: &[(f32, f32)]| { p.add(egui::Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), sw)); };
    let fill = |pts: &[(f32, f32)]| { p.add(egui::Shape::convex_polygon(pts.iter().map(|&(x, y)| pt(x, y)).collect(), col, Stroke::NONE)); };
    let rect_s = |a: (f32, f32), b: (f32, f32), r: f32| { p.rect_stroke(Rect::from_two_pos(pt(a.0, a.1), pt(b.0, b.1)), r * u, sw, egui::StrokeKind::Middle); };
    match k {
        Ico::Bars => { for (x, y, h) in [(4.0, 13.0, 7.0), (10.0, 8.0, 12.0), (16.0, 4.0, 16.0)] { p.rect_filled(Rect::from_two_pos(pt(x, y), pt(x + 4.0, y + h)), 1.0 * u, col); } }
        Ico::Book => { line(&[(3.0, 5.5), (12.0, 6.5), (12.0, 19.5), (3.0, 18.5), (3.0, 5.5)]); line(&[(21.0, 5.5), (12.0, 6.5), (12.0, 19.5), (21.0, 18.5), (21.0, 5.5)]); }
        Ico::ChevL => line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Ico::ChevR => line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Ico::ChevD => line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Ico::SkipPrev => { p.rect_filled(Rect::from_two_pos(pt(4.0, 5.0), pt(6.5, 19.0)), 1.0 * u, col); fill(&[(19.0, 5.0), (19.0, 19.0), (8.5, 12.0)]); }
        Ico::SkipNext => { p.rect_filled(Rect::from_two_pos(pt(17.5, 5.0), pt(20.0, 19.0)), 1.0 * u, col); fill(&[(5.0, 5.0), (5.0, 19.0), (15.5, 12.0)]); }
        Ico::Play => fill(&[(7.0, 4.5), (7.0, 19.5), (19.0, 12.0)]),
        Ico::Pause => { p.rect_filled(Rect::from_two_pos(pt(6.5, 5.0), pt(10.5, 19.0)), 1.0 * u, col); p.rect_filled(Rect::from_two_pos(pt(13.5, 5.0), pt(17.5, 19.0)), 1.0 * u, col); }
        Ico::Flip => { fill(&[(12.0, 3.0), (18.0, 10.0), (6.0, 10.0)]); fill(&[(12.0, 21.0), (6.0, 14.0), (18.0, 14.0)]); }
        Ico::Restart => {
            let pts: Vec<(f32, f32)> = (0..=16).map(|i| { let a = 0.7 + i as f32 * 0.3; (12.0 + a.cos() * 8.0, 12.0 + a.sin() * 8.0) }).collect();
            let end = *pts.last().unwrap();
            line(&pts);
            fill(&[(end.0 - 1.0, end.1 - 6.0), (end.0 - 1.0, end.1 + 4.0), (end.0 + 6.0, end.1 - 1.0)]);
        }
        Ico::Pencil => { closed(&[(4.0, 20.0), (8.0, 20.0), (19.0, 9.0), (15.0, 5.0), (4.0, 16.0)]); line(&[(13.0, 7.0), (17.0, 11.0)]); }
        Ico::Image => { rect_s((3.5, 4.5), (20.5, 19.5), 2.5); p.circle_stroke(pt(9.0, 10.0), 1.8 * u, sw); line(&[(20.0, 16.0), (15.0, 11.5), (7.0, 19.5)]); }
        Ico::Copy => { rect_s((8.0, 8.0), (20.0, 20.0), 2.0); line(&[(16.0, 8.0), (16.0, 6.0), (14.0, 4.0), (6.0, 4.0), (4.0, 6.0), (4.0, 14.0), (6.0, 16.0), (8.0, 16.0)]); }
        Ico::CheckCircle => { p.circle_stroke(pt(12.0, 12.0), 9.0 * u, sw); line(&[(8.0, 12.5), (11.0, 15.5), (16.0, 9.5)]); }
        Ico::Target => { p.circle_stroke(pt(12.0, 12.0), 7.0 * u, sw); p.circle_stroke(pt(12.0, 12.0), 2.5 * u, sw); for (a, b) in [((12.0, 2.0), (12.0, 5.0)), ((12.0, 19.0), (12.0, 22.0)), ((2.0, 12.0), (5.0, 12.0)), ((19.0, 12.0), (22.0, 12.0))] { line(&[a, b]); } }
        Ico::Download => { line(&[(12.0, 4.0), (12.0, 14.0)]); line(&[(8.0, 10.5), (12.0, 14.5), (16.0, 10.5)]); line(&[(5.0, 19.0), (19.0, 19.0)]); }
        Ico::Dots => { for x in [5.0, 12.0, 19.0] { p.circle_filled(pt(x, 12.0), 1.8 * u, col); } }
        Ico::Folder => closed(&[(3.0, 6.0), (9.0, 6.0), (11.0, 8.5), (21.0, 8.5), (21.0, 19.0), (3.0, 19.0)]),
        Ico::List => { for y in [6.0, 12.0, 18.0] { p.circle_filled(pt(4.5, y), 1.4 * u, col); line(&[(9.0, y), (20.0, y)]); } }
        Ico::Bulb => {
            let pts: Vec<(f32, f32)> = (0..=14).map(|i| { let a = 2.2 + i as f32 * (std::f32::consts::TAU - 1.26) / 14.0; (12.0 + a.cos() * 6.5, 9.5 + a.sin() * 6.5) }).collect();
            line(&pts);
            closed(&[(8.2, 14.8), (15.8, 14.8), (15.0, 18.0), (9.0, 18.0)]);
            line(&[(10.5, 21.0), (13.5, 21.0)]);
        }
        Ico::Undo => { line(&[(9.0, 5.0), (4.5, 9.5), (9.0, 14.0)]); line(&[(4.5, 9.5), (15.0, 9.5), (18.5, 11.5), (19.5, 14.5), (18.5, 17.5), (15.0, 19.5), (11.0, 19.5)]); }
        Ico::Trophy => {
            closed(&[(8.0, 4.0), (16.0, 4.0), (16.0, 9.0), (14.5, 12.0), (12.0, 13.0), (9.5, 12.0), (8.0, 9.0)]);
            line(&[(8.0, 6.0), (5.0, 6.0), (5.0, 8.0), (8.0, 10.5)]); line(&[(16.0, 6.0), (19.0, 6.0), (19.0, 8.0), (16.0, 10.5)]);
            line(&[(12.0, 13.0), (12.0, 17.0)]); line(&[(8.0, 20.0), (16.0, 20.0)]);
        }
        Ico::Crown => closed(&[(3.0, 8.0), (7.5, 12.0), (12.0, 5.0), (16.5, 12.0), (21.0, 8.0), (19.0, 19.0), (5.0, 19.0)]),
        Ico::Bolt => closed(&[(13.0, 2.0), (5.0, 14.0), (11.0, 14.0), (10.0, 22.0), (18.0, 10.0), (12.0, 10.0)]),
        Ico::Cross => { line(&[(5.0, 5.0), (19.0, 19.0)]); line(&[(19.0, 5.0), (5.0, 19.0)]); }
        Ico::Flag => { line(&[(5.0, 21.0), (5.0, 4.0)]); closed(&[(5.0, 4.0), (16.0, 4.0), (14.0, 8.0), (16.0, 12.0), (5.0, 12.0)]); }
        Ico::King => { line(&[(12.0, 3.0), (12.0, 8.0)]); line(&[(10.0, 5.0), (14.0, 5.0)]); closed(&[(6.0, 20.0), (18.0, 20.0), (17.0, 15.0), (15.0, 11.0), (12.0, 10.0), (9.0, 11.0), (7.0, 15.0)]); }
        Ico::Knight => closed(&[(7.0, 20.0), (18.0, 20.0), (17.5, 14.0), (16.0, 9.0), (12.5, 5.5), (10.0, 4.5), (10.5, 7.5), (6.0, 11.5), (7.0, 13.5), (10.5, 12.5), (8.0, 16.5)]),
        Ico::Users => {
            p.circle_stroke(pt(8.0, 8.0), 3.0 * u, sw); p.circle_stroke(pt(16.0, 8.0), 3.0 * u, sw);
            line(&[(3.0, 20.0), (3.5, 17.0), (5.5, 15.0), (8.0, 14.5), (10.5, 15.0), (12.5, 17.0), (13.0, 20.0)]);
            line(&[(13.5, 15.2), (16.0, 14.5), (18.5, 15.0), (20.5, 17.0), (21.0, 20.0)]);
        }
        Ico::Turn => {
            // half white, half black circle with an arrow: whose turn it is
            p.circle_stroke(pt(11.0, 13.0), 8.0 * u, sw);
            let half: Vec<Pos2> = (0..=16).map(|i| { let a = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 16.0; pt(11.0 + a.cos() * 8.0, 13.0 + a.sin() * 8.0) }).collect();
            p.add(egui::Shape::convex_polygon(half, col, Stroke::NONE));
            line(&[(17.0, 2.5), (21.0, 2.5), (21.0, 6.5)]);
            line(&[(21.0, 2.5), (16.5, 7.0)]);
        }
    }
}

/// A raised face with a short lip, like chess.com's buttons: pressing moves it down over the lip. Returns where it is.
fn raised(ui: &egui::Ui, resp: &egui::Response, rect: Rect, gold: bool, radius: f32) -> Rect {
    let (face, lip, light, h) = if gold { (if resp.hovered() { GOLD_HI } else { GOLD }, Color32::from_rgb(138, 97, 20), Color32::from_rgba_unmultiplied(255, 236, 170, 140), 3.0) }
        else { (if resp.hovered() { FACE_HI } else { FACE }, Color32::from_black_alpha(80), Color32::from_white_alpha(20), 2.0) };
    let k = if !motion::on() { 0.0 } else { ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.07) };
    let p = ui.painter();
    p.rect_filled(rect.translate(Vec2::new(0.0, h)), radius, lip);
    let r = rect.translate(Vec2::new(0.0, k * h));
    p.rect_filled(r, radius, face);
    p.line_segment([r.left_top() + Vec2::new(radius * 0.8, 0.8), r.right_top() + Vec2::new(-radius * 0.8, 0.8)], Stroke::new(1.0, light));
    r
}

/// An icon and a text, centred in `r`.
fn centred(p: &egui::Painter, r: Rect, label: &str, icon: Option<Ico>, font: egui::FontId, col: Color32) {
    let s = font.size;
    let g = p.layout_no_wrap(label.to_string(), font, col);
    let iw = if icon.is_some() { s * 1.25 + if label.is_empty() { 0.0 } else { 8.0 } } else { 0.0 };
    let x = r.center().x - (g.size().x + iw) / 2.0;
    if let Some(i) = icon { ico(p, i, Pos2::new(x + s * 0.62, r.center().y), s * 1.25, col); }
    p.galley(Pos2::new(x + iw, r.center().y - g.size().y / 2.0), g, col);
}

/// The primary button of a screen.
fn gold_btn(ui: &mut egui::Ui, label: &str, icon: Option<Ico>, size: Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let r = raised(ui, &resp, rect, true, 5.0);
    centred(ui.painter(), r, label, icon, f_semi(if size.y >= 56.0 { 20.0 } else if size.y >= 46.0 { 17.0 } else { 14.5 }), INK);
    named(resp, label).clicked()
}

/// Dark button; `outline` is the one that is switched on.
fn dark_btn(ui: &mut egui::Ui, label: &str, icon: Option<Ico>, size: Vec2, outline: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let r = raised(ui, &resp, rect, false, 5.0);
    if outline { ui.painter().rect_stroke(r, 5.0, Stroke::new(1.5, GOLD), egui::StrokeKind::Inside); }
    centred(ui.painter(), r, label, icon, f_med(if size.y >= 46.0 { 16.0 } else if size.y >= 38.0 { 14.5 } else { 13.5 }), if outline { GOLD } else { TEXT2 });
    named(resp, label).clicked()
}

/// What a screen reader says for a painted button, and the hand cursor.
fn named(resp: egui::Response, label: &str) -> egui::Response {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An on/off switch (Settings): gold when on; the knob slides.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 26.0), Sense::click());
    if resp.clicked() { *on = !*on; }
    let t = if motion::on() { ui.ctx().animate_bool_with_time_and_easing(resp.id, *on, 0.15, egui::emath::easing::quadratic_out) } else if *on { 1.0 } else { 0.0 };
    let p = ui.painter();
    p.rect_filled(rect, 5.0, Color32::from_rgb(69, 66, 62).lerp_to_gamma(GOLD, t));
    if resp.hovered() { p.rect_stroke(rect, 5.0, Stroke::new(1.0, GOLD_HI), egui::StrokeKind::Outside); }
    let c = Pos2::new(rect.left() + 13.0 + t * (rect.width() - 26.0), rect.center().y);
    p.circle_filled(c, 10.0, if t > 0.5 { Color32::from_rgb(28, 20, 4) } else { CREAM });
    resp.clicked()
}

/// Icon button; `active` gives it the gold highlight, `enabled` off greys it out.
fn icon_btn(ui: &mut egui::Ui, k: Ico, size: Vec2, active: bool, enabled: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if !enabled {
        ui.painter().rect_filled(rect, 5.0, CARD);
        ico(ui.painter(), k, rect.center(), 20.0, Color32::from_rgb(98, 95, 90));
        return false;
    }
    let r = raised(ui, &resp, rect, false, 5.0);
    if active { ui.painter().rect_filled(r, 5.0, GOLD_BG); ui.painter().rect_stroke(r, 5.0, Stroke::new(1.0, GOLD_LINE), egui::StrokeKind::Inside); }
    ico(ui.painter(), k, r.center(), 20.0, if active { GOLD } else { TEXT2 });
    named(resp, tip).on_hover_text(tip).clicked()
}

/// A slider with the app's gold track.
fn gold_slider(ui: &mut egui::Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>, step: f64, width: f32) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        ui.visuals_mut().selection.bg_fill = GOLD;
        ui.visuals_mut().widgets.inactive.bg_fill = LINE2;
        ui.add(egui::Slider::new(v, range).step_by(step).show_value(false).trailing_fill(true))
    }).inner
}

/// What somebody says: white, with a tail to the left, where the mascot is. The text inside is dark.
fn bubble<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let out = egui::Frame::new().fill(Color32::WHITE).corner_radius(5.0).inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 11 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.visuals_mut().override_text_color = Some(Color32::from_rgb(75, 71, 65));
        add(ui)
    });
    let r = out.response.rect;
    let y = r.top() + 26.0;
    ui.painter().add(egui::Shape::convex_polygon(vec![Pos2::new(r.left() + 0.5, y - 7.0), Pos2::new(r.left() + 0.5, y + 7.0), Pos2::new(r.left() - 7.0, y)], Color32::WHITE, Stroke::NONE));
    out.inner
}
const BUBBLE_INK: Color32 = Color32::from_rgb(49, 46, 43);
/// The first line of a bubble, with the icon of the move's class if it is about one.
fn bubble_title(ui: &mut egui::Ui, class: Option<Class>, t: &str) {
    if t.is_empty() { return; }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        if let Some(c) = class {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
            draw_icon(ui.painter(), r.center(), 10.5, c);
        }
        ui.add(egui::Label::new(egui::RichText::new(t).font(f_semi(16.0)).color(BUBBLE_INK)).wrap());
    });
}
/// A pale green line in a bubble: the better move, or how far a lesson is.
fn bubble_tag(ui: &mut egui::Ui, t: &str) {
    ui.add_space(6.0);
    egui::Frame::new().fill(Color32::from_rgb(238, 245, 230)).corner_radius(5.0).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
        ui.label(egui::RichText::new(t).font(f_semi(14.0)).color(Color32::from_rgb(60, 106, 25)));
    });
}

/// "1. e4 e5 2. Nf3" (or "1... e5 2. Nf3" when black is to move)
fn numbered(shown: &Chess, sans: &[String]) -> String {
    let mut n = shown.fullmoves().get();
    let mut white = shown.turn() == Color::White;
    let mut out: Vec<String> = vec![];
    for (i, s) in sans.iter().enumerate() {
        if white { out.push(format!("{n}. {s}")); } else {
            out.push(if i == 0 { format!("{n}... {s}") } else { s.clone() });
            n += 1;
        }
        white = !white;
    }
    out.join(" ")
}

/// The evaluation over a game (white's chances, 0-100): white's share in ivory. A gold line marks the position shown,
/// `marks` the big moments; a click jumps to a position (returned).
fn win_chart(ui: &mut egui::Ui, series: &[f32], h: f32, mark: Option<usize>, marks: &[(usize, Class)]) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 5.0, FACE);
    if series.len() < 2 { return None; }
    let n = (series.len() - 1) as f32;
    let pt = |i: usize| Pos2::new(rect.left() + rect.width() * i as f32 / n, rect.top() + 2.0 + (rect.height() - 4.0) * (1.0 - series[i] / 100.0));
    let mut mesh = egui::Mesh::default();
    for i in 0..series.len() {
        mesh.colored_vertex(pt(i), IVORY);
        mesh.colored_vertex(Pos2::new(pt(i).x, rect.bottom()), IVORY);
        let k = i as u32 * 2;
        if i > 0 { mesh.add_triangle(k - 2, k - 1, k); mesh.add_triangle(k - 1, k + 1, k); }
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line((0..series.len()).map(pt).collect(), Stroke::new(1.0, IVORY))); // a smooth edge
    p.add(egui::Shape::dashed_line(&[rect.left_center(), rect.right_center()], Stroke::new(1.0, Color32::from_rgb(150, 146, 138)), 4.0, 4.0));
    if let Some(m) = mark { let x = pt(m.min(series.len() - 1)).x; p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, GOLD)); }
    for &(i, class) in marks { if i < series.len() { p.circle(pt(i), 4.0, class.color(), Stroke::new(1.0, Color32::from_rgb(40, 38, 35))); } }
    let i = resp.hover_pos().map(|q| (((q.x - rect.left()) / rect.width() * n).round().max(0.0) as usize).min(series.len() - 1))?;
    p.line_segment([Pos2::new(pt(i).x, rect.top()), Pos2::new(pt(i).x, rect.bottom())], Stroke::new(1.0, Color32::from_black_alpha(110)));
    resp.clicked().then_some(i)
}

/// A small line of values with a soft area under it (the rating).
fn spark(p: &egui::Painter, rect: Rect, v: &[f32]) {
    if v.len() < 2 { return; }
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, x)| Pos2::new(rect.left() + rect.width() * i as f32 / (v.len() - 1) as f32, rect.bottom() - 3.0 - (rect.height() - 6.0) * (x - lo) / (hi - lo).max(1.0))).collect();
    let mut m = egui::Mesh::default();
    for (i, q) in pts.iter().enumerate() {
        m.colored_vertex(*q, Color32::from_rgba_unmultiplied(240, 182, 62, 45));
        m.colored_vertex(Pos2::new(q.x, rect.bottom()), Color32::from_rgba_unmultiplied(240, 182, 62, 25));
        let k = i as u32 * 2;
        if i > 0 { m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k + 1, k); }
    }
    p.add(egui::Shape::mesh(m));
    p.add(egui::Shape::line(pts, Stroke::new(1.6, GOLD)));
}

/// A thin progress bar.
fn bar(ui: &mut egui::Ui, f: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, FACE);
    if f > 0.0 { ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new((r.width() * f.min(1.0)).max(6.0), 6.0)), 3.0, GOLD); }
}

/// One line of text, cut with "…" at `w`.
fn fit(ui: &egui::Ui, t: String, font: egui::FontId, col: Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(t, font, col);
    job.wrap = egui::text::TextWrapping { max_width: w.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, data: egui::FontData| { fonts.font_data.insert(name.into(), std::sync::Arc::new(data)); };
    add("Inter", egui::FontData::from_static(include_bytes!("../assets/fonts/Inter.ttf")));
    add("Outfit", egui::FontData::from_static(include_bytes!("../assets/fonts/Outfit-SemiBold.ttf")));
    // the font of Windows itself, read from its own folder; Inter where there is none
    let dir = std::env::var_os("WINDIR").map(|d| PathBuf::from(d).join("Fonts")).unwrap_or_default();
    let faces = [("text", "segoeui.ttf"), ("semibold", "seguisb.ttf"), ("bold", "segoeuib.ttf")].map(|(name, file)| {
        let face = std::fs::read(dir.join(file)).ok().map(|b| add(name, egui::FontData::from_owned(b)));
        (name, if face.is_some() { vec![name.to_string(), "Inter".into()] } else { vec!["Inter".to_string()] })
    });
    for (name, list) in faces {
        if name == "text" { let f = fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap(); f.splice(0..0, list); }
        else { fonts.families.insert(egui::FontFamily::Name(name.into()), list); }
    }
    fonts.families.insert(egui::FontFamily::Name("brand".into()), vec!["Outfit".into(), "Inter".into()]);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.extreme_bg_color = BG;
    v.faint_bg_color = ROW_ALT;
    v.hyperlink_color = GOLD;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, CREAM);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, CREAM);
    v.widgets.inactive.weak_bg_fill = CARD2;
    v.widgets.inactive.bg_fill = Color32::from_rgb(58, 56, 53);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, CREAM);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(58, 56, 53);
    v.widgets.active.weak_bg_fill = GOLD_BG;
    v.widgets.active.fg_stroke = Stroke::new(1.0, GOLD);
    v.selection.bg_fill = Color32::from_rgb(110, 84, 28);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] { w.corner_radius = 5.0.into(); }
    v.widgets.open.weak_bg_fill = FACE;
    v.window_corner_radius = 10.0.into();
    v.menu_corner_radius = 10.0.into();
    v.selection.stroke = Stroke::new(1.0, GOLD);
    ctx.set_visuals(v);
    ctx.global_style_mut(|st| {
        use egui::TextStyle::*;
        for (ts, sz) in [(Body, 14.5), (Button, 14.5), (Small, 12.5), (Monospace, 13.0), (Heading, 22.0)] { st.text_styles.insert(ts, egui::FontId::proportional(sz)); }
        st.spacing.item_spacing = Vec2::new(8.0, 6.0);
    });
}

/// The logo, with its black background made transparent so it sits on any dark surface.
fn load_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let img = image::load_from_memory(include_bytes!("../assets/logo.webp")).expect("logo").to_rgba8();
    let mut img = image::imageops::resize(&img, 640, 640, image::imageops::FilterType::Triangle);
    for px in img.pixels_mut() {
        let m = px[0].max(px[1]).max(px[2]);
        px[3] = if m < 16 { 0 } else if m < 44 { ((m as u32 - 16) * 255 / 28) as u8 } else { 255 };
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()), egui::TextureOptions::LINEAR)
}

/// Window / taskbar icon: the logo's mark (a small picture: the whole logo would take 40 ms to decode).
fn app_icon() -> egui::IconData {
    let img = image::load_from_memory(art::bytes("icon")).expect("icon").to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

impl App {
    fn player_name(&self, c: Color) -> String {
        match &self.mode {
            Mode::Puzzle(_) => return if c == self.me { tl("Tu").into() } else { "Puzzle".into() },
            Mode::Example => return if c == Color::White { tl("Brancas").into() } else { tl("Pretas").into() },
            _ => {}
        }
        if let Some(i) = &self.loaded {
            let (n, e) = if c == Color::White { (&i.white, i.white_elo) } else { (&i.black, i.black_elo) };
            return match e { Some(e) => format!("{n} ({e})"), None => n.clone() };
        }
        if self.both { return if c == Color::White { tl("Brancas").into() } else { tl("Pretas").into() }; }
        if c == self.me { tl("Tu").into() } else { self.opp_name() }
    }

    /// Second line under a player's name.
    fn player_sub(&self, c: Color, shown: &Chess, top: bool) -> String {
        match &self.mode {
            Mode::Puzzle(r) => return if c == self.me { format!("Rating {:.0}", self.progress.rating) } else { format!("Rating {}", self.puzzles[r.idx].rating) },
            Mode::Example => return String::new(),
            Mode::Drill(_) if c != self.me => return tl("Defesa máxima").into(),
            _ => {}
        }
        if let Some(i) = &self.loaded { return if top { i.result.clone() } else { String::new() }; }
        let diff = explain::material(shown.board(), c) - explain::material(shown.board(), !c);
        if !self.both && c != self.me { return format!("Elo {}", self.elo); }
        if diff > 0 { tr!("+{} de material", diff) } else { String::new() }
    }

    fn finished(&self) -> bool { self.pos.is_game_over() || self.loaded.is_some() || self.resigned }

    /// Dev only: with GAMBITO_SHOT=<png>, saves a picture of this window after a few seconds and quits.
    fn dev_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = std::env::var_os("GAMBITO_SHOT") else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
        let at: f64 = std::env::var("GAMBITO_SHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(9.0);
        if self.time > at && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(im) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, bytes) { let _ = im.save(&path); }
                std::process::exit(0);
            })));
        }
    }

    /// (kind 0 chess.com / 1 PGN, index, count) of the game list the open game came from.
    fn game_pos(&self) -> Option<(u8, usize, usize)> {
        match self.game_idx {
            Some((0, i)) if !self.cc_games.is_empty() => Some((0, i, self.cc_games.len())),
            Some((1, i)) if !self.pgn_games.is_empty() => Some((1, i, self.pgn_games.len())),
            _ => None,
        }
    }

    fn open_game(&mut self, kind: u8, i: usize) {
        if kind == 0 { self.load_cc_game(i); } else { let g = self.pgn_games[i].clone(); self.load_pgn_game(&g); self.game_idx = Some((1, i)); }
    }

    /// The game as PGN text (what the download icon copies).
    fn export_pgn(&self) -> String {
        let (w, b) = self.loaded.as_ref().map(|i| (i.white.clone(), i.black.clone())).unwrap_or((tl("Brancas").into(), tl("Pretas").into()));
        let last = &self.pos;
        let res = if self.resigned { if self.me == Color::White { "0-1" } else { "1-0" } }
            else if last.is_checkmate() { if last.turn() == Color::Black { "1-0" } else { "0-1" } }
            else if last.is_game_over() { "1/2-1/2" }
            else {
                // the result text was written in the language of the moment: accept either
                let is = |r: &str, pt: &'static str| r.starts_with(pt) || r.starts_with(tl(pt));
                match self.loaded.as_ref().map(|i| i.result.as_str()) { Some(r) if is(r, "Brancas ganham") => "1-0", Some(r) if is(r, "Pretas ganham") => "0-1", Some(r) if is(r, "Empate") => "1/2-1/2", _ => "*" }
            };
        let sans: Vec<String> = self.hist.iter().map(|h| h.1.clone()).collect();
        let start = self.pos_at(0);
        let mut s = format!("[Event \"Gambito\"]\n[Site \"?\"]\n[Date \"????.??.??\"]\n[White \"{w}\"]\n[Black \"{b}\"]\n[Result \"{res}\"]\n");
        if fen_of(start) != fen_of(&Chess::default()) { s += &format!("[SetUp \"1\"]\n[FEN \"{}\"]\n", fen_of(start)); }
        s += &format!("\n{} {res}\n", numbered(start, &sans));
        s
    }

    /// Opens the board editor on the position being shown.
    fn start_edit(&mut self) {
        let shown = self.pos_at(self.view.unwrap_or(self.hist.len())).clone();
        let white_top = self.flipped;
        let mut grid: vision::Grid = Default::default();
        for i in 0..64u32 {
            let sq = Square::new(i);
            if let Some(p) = shown.board().piece_at(sq) {
                let (r, c) = vision::grid_index(u32::from(sq.file()) as usize, u32::from(sq.rank()) as usize, white_top);
                grid[r][c] = Some((p.color, p.role));
            }
        }
        self.import = Some(Import { grid, sils: Default::default(), white_top, white_to_move: shown.turn() == Color::White, edit: true });
        self.brush = None;
        self.msg = tl("Editor aberto: escolhe uma peça e clica nas casas.").into();
    }

    /// Loads a position from a FEN typed in the FEN box.
    fn load_fen(&mut self, fen: &str) {
        match fen.trim().parse::<Fen>().map_err(|e| e.to_string())
            .and_then(|f| f.into_position::<Chess>(CastlingMode::Standard).map_err(|e| pos_error(&e.to_string())))
        {
            Ok(p) => {
                self.leave_training();
                self.pos = p;
                self.loaded = None;
                self.reset_history();
                self.me = self.pos.turn();
                self.last = None;
                self.sel = None;
                self.msg = tl("Posição carregada do FEN.").into();
                self.after_move();
            }
            Err(e) => self.msg = tr!("FEN inválido: {}", e),
        }
    }

    // ---------- PGN / chess.com games ----------
    fn cc_search(&mut self, more: bool) {
        let user = chesscom::clean_user(&self.cc_user);
        if user.is_empty() { self.cc_err = tl("Escreve o nome de utilizador.").into(); return; }
        if !more || user != self.cc_query {
            self.cc_games.clear();
            self.cc_archives.clear();
            self.cc_loaded = 0;
            self.cc_query = user.clone();
        }
        self.cc_err.clear();
        self.cc_busy = true;
        if self.cc_site == 1 {
            let until = self.cc_archives.first().and_then(|u| u.parse().ok()).filter(|_| more);
            chesscom::fetch_lichess(user, until, self.net_tx.clone(), self.ctx.clone());
        } else {
            chesscom::fetch(user, self.cc_archives.clone(), self.cc_loaded, if more { 3 } else { 2 }, self.net_tx.clone(), self.ctx.clone());
        }
    }

    fn load_cc_game(&mut self, i: usize) {
        let g = self.cc_games[i].clone();
        let Some(pgn) = pgn::parse_games(&g.pgn).into_iter().find(|p| !p.moves.is_empty()) else {
            self.msg = tl("Esta partida não tem lances.").into();
            return;
        };
        let me = if g.black.eq_ignore_ascii_case(&self.cc_query) { Color::Black } else { Color::White };
        let result = match (g.white_result.as_str(), g.black_result.as_str()) {
            ("win", _) => tl("Brancas ganham"),
            (_, "win") => tl("Pretas ganham"),
            _ => tl("Empate"),
        };
        let how = chesscom::termination(&g);
        let info = GameInfo {
            white: g.white.clone(), black: g.black.clone(), white_elo: g.white_elo, black_elo: g.black_elo,
            result: format!("{result}{} · {} · {}", if how.is_empty() { String::new() } else { format!(" {}", tr!("por {}", how)) }, g.time_class, chesscom::date(g.end_time)),
            cc_acc: g.acc,
        };
        self.load_game(&pgn, info, me);
        self.game_idx = Some((0, i));
    }

    fn load_pgn_game(&mut self, g: &pgn::Game) {
        let elo = |k: &str| g.header(k).and_then(|v| v.parse::<u32>().ok());
        let result = match g.header("Result") { Some("1-0") => tl("Brancas ganham"), Some("0-1") => tl("Pretas ganham"), Some("1/2-1/2") => tl("Empate"), _ => "" };
        let mut extra: Vec<&str> = vec![result];
        extra.extend(g.header("Termination"));
        extra.extend(g.header("Date").filter(|d| !d.contains('?')));
        let info = GameInfo {
            white: g.header("White").unwrap_or(tl("Brancas")).to_string(), black: g.header("Black").unwrap_or(tl("Pretas")).to_string(),
            white_elo: elo("WhiteElo"), black_elo: elo("BlackElo"),
            result: extra.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), cc_acc: None,
        };
        self.load_game(g, info, Color::White);
    }

    /// Puts a whole game on the board, opens it at the first move (like chess.com) and evaluates it.
    fn load_game(&mut self, g: &pgn::Game, info: GameInfo, me: Color) {
        let (start, moves) = match g.replay() {
            Ok(x) => x,
            Err(e) => { self.msg = tr!("Não consegui ler a partida: {}", e); return; }
        };
        self.leave_training();
        self.import = None;
        self.brush = None;
        self.reset_history();
        let mut pos = start;
        for m in moves {
            let san = SanPlus::from_move(pos.clone(), m.clone()).to_string();
            let next = pos.clone().play(m.clone()).unwrap();
            self.hist.push((std::mem::replace(&mut pos, next), san));
            self.mvs.push(m);
            self.quality.push(None);
        }
        self.pos = pos;
        self.both = true; // analysing: you move both sides, no engine replies
        self.me = self.pos.turn();
        self.flipped = me == Color::Black;
        self.sel = None;
        self.anim = None;
        self.last = self.mvs.last().and_then(|m| m.from().map(|f| (f, dest(m))));
        self.loaded = Some(info);
        self.view = if self.hist.is_empty() { None } else { Some(0) };
        self.tab = 2; // opens in Análise da partida
        self.panel_tab = 2;
        self.msg = tr!("Partida carregada: {} lances. A avaliar…", self.mvs.len());
        self.after_move();
        self.request_hints();
        self.start_review();
    }

    /// Loads a PGN text: one game opens at once, several are listed to pick from. False if there is none.
    fn try_pgn(&mut self, text: &str) -> bool {
        let games: Vec<pgn::Game> = pgn::parse_games(text).into_iter().filter(|g| !g.moves.is_empty()).collect();
        match games.len() {
            0 => false,
            1 => { self.pgn_games.clear(); self.game_idx = None; self.load_pgn_game(&games[0]); true }
            n => {
                self.pgn_games = games;
                self.tab = 1;
                self.msg = tr!("O PGN tem {} partidas: escolhe uma.", n);
                true
            }
        }
    }
}

/// The app used to be called Xadrez: carry its saved engines and learned piece shapes over.
fn migrate_old_data() {
    let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) else { return };
    let (old, new) = (a.join("Xadrez"), a.join("Gambito"));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::create_dir_all(&new);
        if let Ok(rd) = std::fs::read_dir(&old) { for e in rd.flatten() { let _ = std::fs::copy(e.path(), new.join(e.file_name())); } }
    }
}

/// Dev only: the window is for a picture (GAMBITO_SHOT) or drives itself (GAMBITO_MOUSE).
fn dev_window() -> bool { std::env::var_os("GAMBITO_SHOT").is_some() || std::env::var_os("GAMBITO_MOUSE").is_some() }

/// Dev only: GAMBITO_SIZE=1280x800 opens the window at that size.
fn dev_size() -> Option<[f32; 2]> {
    let v = std::env::var("GAMBITO_SIZE").ok()?;
    let (w, h) = v.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); // dev: see GAMBITO_PERF

fn main() -> eframe::Result {
    let _ = START.set(std::time::Instant::now());
    if let Some(m) = setup::mode() { i18n::init(); return setup::run(m); } // Gambito-Setup.exe / --uninstall
    migrate_old_data();
    i18n::init();
    // read while the window is being made
    let book = std::thread::spawn(|| timed("openings", book::Book::new));
    let puzzles = std::thread::spawn(|| timed("puzzles", train::load_puzzles));
    std::thread::spawn(|| timed("opening lines", || { openings::all(); })); // Aberturas asks for them later: read by then
    let mut opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(dev_size().unwrap_or([1366.0, 860.0])).with_min_inner_size([1000.0, 680.0]).with_active(!dev_window()).with_title("Gambito").with_icon(std::sync::Arc::new(timed("icon", app_icon))),
        ..Default::default()
    };
    if dev_window() { opts.viewport = opts.viewport.with_position([-6000.0, 60.0]); } // off the screen: in nobody's way, and the real mouse can't wake it
    eframe::run_native("Gambito", opts, Box::new(|cc| Ok(Box::new(timed("app", || App::new(cc, book, puzzles))))))
}

/// Square the moved piece ends on (shakmaty reports the rook's square for castling).
fn dest(m: &Move) -> Square {
    match m.from() {
        Some(from) if m.is_castle() => {
            let f = if m.to().file() > from.file() { shakmaty::File::G } else { shakmaty::File::C };
            Square::from_coords(f, from.rank())
        }
        _ => m.to(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(pos: &Chess, san: &str) -> Move {
        shakmaty::san::San::from_ascii(san.as_bytes()).unwrap().to_move(pos).unwrap()
    }

    #[test]
    fn sacrifice_detection() {
        let pos: Chess = "4k3/2p5/3p4/8/8/8/8/3QK3 w - - 0 1".parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
        assert!(is_sacrifice(&pos, &mv(&pos, "Qxd6")));  // queen takes a pawn and is lost to cxd6
        assert!(!is_sacrifice(&pos, &mv(&pos, "Qd2")));  // quiet safe move
    }

    #[test]
    fn reviews_survive_the_disk() {
        let e = vec![Some((35, "e2e4".to_string(), Some(-20))), Some((-1000, "e1e2".into(), None)), None];
        assert_eq!(parse_evals(&evals_text("Stockfish 19, profundidade 16", &e)), Some(("Stockfish 19, profundidade 16".into(), e)));
        assert!(parse_evals("x\nlixo").is_none());
    }

    #[test]
    fn exchanges() {
        let at = |fen: &str, sq| exchange(&fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap(), sq);
        assert_eq!(at("4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1", Square::D5), 0); // queen for a pawn: not worth it
        assert_eq!(at("4k3/8/2p5/3n4/4P3/8/8/4K3 w - - 0 1", Square::D5), 2); // pawn takes knight, pawn takes pawn
        assert_eq!(at("4k3/8/8/3r4/8/8/8/3QK3 w - - 0 1", Square::D5), 5);
    }

    #[test]
    fn castling_destination() {
        let pos: Chess = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1".parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
        assert_eq!(dest(&mv(&pos, "O-O")), Square::G1);
        assert_eq!(dest(&mv(&pos, "O-O-O")), Square::C1);
    }
}

/// Round rating badge. Symbols the default font lacks (star, check, thumb, book) are drawn as shapes.
fn draw_icon(p: &egui::Painter, c: Pos2, r: f32, class: Class) {
    let white = Color32::WHITE;
    // a coin: a soft shadow, a darker rim below, the face
    p.circle_filled(c + Vec2::new(0.0, r * 0.14), r * 1.04, Color32::from_black_alpha(60));
    p.circle_filled(c + Vec2::new(0.0, r * 0.07), r, class.color().lerp_to_gamma(Color32::BLACK, 0.28));
    p.circle_filled(c - Vec2::new(0.0, r * 0.03), r * 0.97, class.color());
    let u = r * 0.58; // unit length inside the badge
    let pt = |x: f32, y: f32| c + Vec2::new(x * u, y * u);
    let poly = |pts: Vec<Pos2>| p.add(egui::Shape::convex_polygon(pts, white, Stroke::NONE));
    match class {
        Class::Best => {
            let ring: Vec<Pos2> = (0..10).map(|k| {
                let (a, rad) = (-std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0, if k % 2 == 0 { 1.15 } else { 0.5 });
                pt(a.cos() * rad, a.sin() * rad)
            }).collect();
            for k in 0..10 { poly(vec![c, ring[k], ring[(k + 1) % 10]]); }
        }
        Class::Excellent => { // thumbs up
            p.rect_filled(Rect::from_two_pos(pt(-1.0, -0.1), pt(-0.55, 0.9)), 1.0, white);
            p.rect_filled(Rect::from_two_pos(pt(-0.4, 0.0), pt(1.0, 0.9)), u * 0.2, white);
            poly(vec![pt(-0.35, 0.05), pt(0.1, -1.0), pt(0.45, -0.95), pt(0.5, 0.05)]);
        }
        Class::Good => { // check mark
            let s = Stroke::new(u * 0.38, white);
            p.line_segment([pt(-0.75, 0.05), pt(-0.2, 0.65)], s);
            p.line_segment([pt(-0.2, 0.65), pt(0.8, -0.6)], s);
        }
        Class::Book => { // open book
            poly(vec![pt(-1.05, -0.55), pt(-0.05, -0.3), pt(-0.05, 0.75), pt(-1.05, 0.5)]);
            poly(vec![pt(1.05, -0.55), pt(0.05, -0.3), pt(0.05, 0.75), pt(1.05, 0.5)]);
        }
        _ => {
            let g = class.glyph();
            p.text(c, egui::Align2::CENTER_CENTER, g, f_semi(r * if g.len() > 1 { 1.2 } else { 1.4 }), white);
        }
    }
}

/// Every legal move with the position after it (kind: 0 normal, 1 checkmate, 2 other game end).
/// Lets engines without MultiPV still give three suggestions.
fn children(pos: &Chess) -> Vec<(String, String, u8)> {
    pos.legal_moves().iter().map(|m| {
        let next = pos.clone().play(m.clone()).unwrap();
        let kind = if next.is_checkmate() { 1 } else if next.is_game_over() { 2 } else { 0 };
        (m.to_uci(CastlingMode::Standard).to_string(), fen_of(&next), kind)
    }).collect()
}

#[cfg(test)]
mod icon {
    // Writes assets/icon.ico (the logo's mark at several sizes, PNG-compressed entries). Run once after changing the logo:
    //   cargo test gen_icon -- --ignored
    #[test]
    #[ignore]
    fn gen_icon() {
        let img = image::load_from_memory(include_bytes!("../assets/logo.webp")).unwrap().to_rgba8();
        let crop = image::imageops::crop_imm(&img, 340, 250, 575, 575).to_image();
        let sizes = [16u32, 24, 32, 48, 64, 128, 256];
        let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| {
            let small = image::imageops::resize(&crop, s, s, image::imageops::FilterType::Lanczos3);
            let mut out = std::io::Cursor::new(Vec::new());
            small.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        }).collect();
        let mut ico: Vec<u8> = vec![0, 0, 1, 0];
        ico.extend((sizes.len() as u16).to_le_bytes());
        let mut offset = 6 + 16 * sizes.len() as u32;
        for (s, png) in sizes.iter().zip(&pngs) {
            let b = if *s >= 256 { 0 } else { *s as u8 };
            ico.extend([b, b, 0, 0]);
            ico.extend(1u16.to_le_bytes());
            ico.extend(32u16.to_le_bytes());
            ico.extend((png.len() as u32).to_le_bytes());
            ico.extend(offset.to_le_bytes());
            offset += png.len() as u32;
        }
        for png in &pngs { ico.extend(png); }
        std::fs::write("assets/icon.ico", ico).unwrap();
    }
}
