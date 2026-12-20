use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::collections::VecDeque;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use shakmaty::{CastlingMode, Chess, Move, Square};
use crate::human;

/// An engine the installer (src/setup.rs) puts in `engines\` next to Gambito.exe, downloaded from its official
/// release. scripts/fetch-engines.ps1 fetches the same files for development builds and tests.
pub struct Known {
    pub name: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    /// SHA-256 of the .exe (for Stockfish, of the .exe inside the zip)
    pub sha256: &'static str,
    /// size of the .exe in KB
    pub kb: u64,
    /// who makes it (its GitHub name) and its licence, for the installer's list
    pub by: &'static str,
    pub license: &'static str,
}

/// The first one is the default, and the one the app can't work without.
pub fn known() -> Vec<Known> {
    let list: [(&str, &str, &str, &str, u64, &str, &str); 7] = [
        ("Stockfish 19", "stockfish", "https://github.com/official-stockfish/Stockfish/releases/download/sf_19/stockfish-windows-x86-64-universal.zip", "45bc8e4969147db9c2eb533810637994619bff0eacc81ccfd9854394901bcbd0", 100631, "official-stockfish", "GPL-3.0"),
        ("Berserk 14", "berserk", "https://github.com/jhonnold/berserk/releases/download/14/berserk-14-avx2.exe", "129df854a536d72143d431d1b764ddbd7e50e2f54c28e6ac9ffb50d7a85d6462", 25944, "jhonnold", "GPL-3.0"),
        ("Obsidian 16", "obsidian", "https://github.com/gab8192/Obsidian/releases/download/v16.0/Obsidian160-avx2.exe", "00f9f5566e815275e29fec85f1e4d1dff0b8301ceb23f6bb79de68dcdce98743", 31483, "gab8192", "GPL-3.0"),
        ("Koivisto 9", "koivisto", "https://github.com/Luecx/Koivisto/releases/download/v9.0/Koivisto_9.0-windows-avx2-pgo.exe", "9fcea126ed7dc882718bd22804d6c1227377009cd24fb983a1694a6d625e443e", 15317, "Luecx", "GPL-3.0"),
        ("Alexandria 9.1", "alexandria", "https://github.com/PGG106/Alexandria/releases/download/v9.1.0/Alexandria-9.1.0-avx2.exe", "21fe201c21d7178f520fce94c7f9a6e378597b13f5d3a7e8aa00b4c1adf533b6", 40097, "PGG106", "GPL-3.0"),
        ("Caissa 2.0", "caissa", "https://github.com/Witek902/Caissa/releases/download/2.0/caissa-2.0-x64-avx2.exe", "043c0925df8c608d0d87b9e6b1c761240ddd1901ee8cba49e346686b28816b97", 77318, "Witek902", "MIT"),
        ("Viridithas 20", "viridithas", "https://github.com/cosmobobak/viridithas/releases/download/v20.0.0/viridithas-20-win-x86-64-v3.exe", "c7fa86b2b46fe1c34b0ea3715ad3b4a61d3d984ec63d50b1d6b4f187332fbc51", 55224, "cosmobobak", "AGPL-3.0"),
    ];
    list.into_iter().map(|(name, file, url, sha256, kb, by, license)| Known { name, file, url, sha256, kb, by, license }).collect()
}

/// Where the engine's .exe is: `engines\` next to the app, or assets/engines/ in a development build.
pub fn path(k: &Known) -> PathBuf {
    let name = format!("{}.exe", k.file);
    let installed = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("engines").join(&name)));
    match installed {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("engines").join(name),
    }
}

/// An engine process uses 100–250 MB: it starts with its first job and quits after this long without work.
const IDLE: std::time::Duration = std::time::Duration::from_secs(120);

/// The move that led to a position: people answer it.
pub type Last = Option<(Square, Square)>;

pub enum Job {
    Play { fen: String, elo: u32 },
    /// depth 0: no cap (`go infinite`, until the next job arrives; send Stop to end it)
    Hint { fen: String, depth: u32, children: Vec<(String, String, u8)> }, // every legal move: (uci, fen after it, 0 normal / 1 mate / 2 other game end)
    /// a move like a person's (human.rs); `seed`: for the dice
    Human { pos: Chess, last: Last, elo: u32, seed: u64 },
    /// what people play here, and what it is worth
    People { pos: Chess, last: Last, elo: u32 },
    /// a wrong move in an opening and the right one: what is each worth?
    Why { fen: String, moves: [String; 2] },
    /// ends an uncapped hint search
    Stop,
}

#[derive(Clone)]
pub struct Line {
    pub mate: bool,
    pub score: i32,
    pub pv: Vec<String>,
}

pub enum Reply {
    Play { fen: String, uci: String },
    /// `depth`: the depth the lines come from (an uncapped hint sends one of these per depth)
    Hint { fen: String, depth: u32, lines: Vec<Line> },
    /// every move with the odds that people play it; the likeliest three and the best one, judged: centipawns and the line
    /// (the best first); and what the second best is worth
    People { fen: String, odds: Vec<(Move, f32)>, judged: Vec<Scored>, second: Option<i32> },
    /// the two moves of `Job::Why`, judged (the best first), each with the reply to it
    Why { fen: String, moves: [String; 2], judged: Vec<Scored> },
    /// one position of a game review (see `Reviewer`); None if it has no moves. `last`: no deeper one will follow
    Eval { fen: String, ev: Option<Ev>, last: bool },
    /// the engine process could not start or died
    Dead(String),
}

/// A line the engine looked at: centipawns for the side to move clamped to +-1000, and its moves.
pub type Scored = (i32, Vec<String>);

/// (centipawns for the side to move clamped to +-1000, best move, centipawns of the 2nd best move)
pub type Ev = (i32, String, Option<i32>);

/// What the engine says it can do (from its `uci` option list).
#[derive(Default)]
struct Caps {
    elo: Option<(u32, u32)>,
    limit: bool,
    skill: bool,
    multipv: bool,
    threads: bool,
    hash: bool,
}

type Lines = std::io::Lines<BufReader<ChildStdout>>;

/// Starts the engine's process and reads what it can do; None if it won't start.
fn start(exe: &Path, threads: usize, hash_mb: u32) -> Option<(Child, ChildStdin, Lines, Caps)> {
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS: the engines never take the CPU from the interface
        .creation_flags(0x0800_0000 | 0x0000_4000)
        .spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let _ = writeln!(stdin, "uci");
    let mut caps = Caps::default();
    while let Some(Ok(l)) = lines.next() {
        if l.trim() == "uciok" { break; }
        let Some(rest) = l.strip_prefix("option name ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let num = |k: &str| t.iter().position(|x| *x == k).and_then(|i| t.get(i + 1)).and_then(|v| v.parse::<u32>().ok());
        match rest.split(" type ").next().unwrap_or("") {
            "UCI_Elo" => caps.elo = num("min").zip(num("max")),
            "UCI_LimitStrength" => caps.limit = true,
            "Skill Level" => caps.skill = true,
            "MultiPV" => caps.multipv = true,
            "Threads" => caps.threads = true,
            "Hash" => caps.hash = true,
            _ => {}
        }
    }
    if caps.threads { let _ = writeln!(stdin, "setoption name Threads value {threads}"); }
    if caps.hash { let _ = writeln!(stdin, "setoption name Hash value {hash_mb}"); }
    Some((child, stdin, lines, caps))
}

/// How deep a game is analysed: name, depth, and the most a position may take (ms).
pub const LEVELS: [(&str, u32, u32); 4] = [("Rápida", 12, 400), ("Normal", 16, 1500), ("Profunda", 20, 3000), ("Máxima", 24, 5000)];

/// The first look at each position: a quick one, with the two best moves.
const FIRST: u32 = 14;

#[derive(Default)]
struct Todo { first: VecDeque<String>, deep: VecDeque<(String, Vec<(i32, String)>)> } // deep: with the lines of the first look
struct Queue { todo: Mutex<Todo>, more: Condvar, closed: AtomicBool }

/// Analyses the positions of a game, several at a time: each worker is an engine process with one thread, which is
/// much faster over a whole game than one process with many threads. Every position gets a quick look first, so there
/// is a review within seconds, and then a deep one for the best move only (half the work of two). A worker starts when there is work for it and
/// its process quits after a while without any.
pub struct Reviewer { q: Arc<Queue> }

impl Reviewer {
    pub fn new(exe: &Path, level: usize, out: Sender<Reply>, ctx: eframe::egui::Context) -> Self {
        let q = Arc::new(Queue { todo: Default::default(), more: Condvar::new(), closed: AtomicBool::new(false) });
        let (_, depth, ms) = LEVELS[level];
        // most of the processor: the engines run below normal priority, so the interface stays smooth
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get() - n.get() / 5).clamp(1, 16);
        for _ in 0..workers {
            let (q, exe, out, ctx) = (q.clone(), exe.to_path_buf(), out.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut proc: Option<(Child, ChildStdin, Lines, Caps)> = None;
                loop {
                    let mut todo = q.todo.lock().unwrap();
                    let (fen, quick) = loop {
                        if q.closed.load(Relaxed) { if let Some(mut p) = proc { let _ = p.0.kill(); } return; }
                        if let Some(f) = todo.first.pop_front() { break (f, None); }
                        if let Some((f, l)) = todo.deep.pop_front() { break (f, Some(l)); }
                        if proc.is_none() { todo = q.more.wait(todo).unwrap(); continue; }
                        let (t, r) = q.more.wait_timeout(todo, std::time::Duration::from_secs(20)).unwrap();
                        todo = t;
                        if r.timed_out() && todo.first.is_empty() && todo.deep.is_empty() { if let Some(mut p) = proc.take() { let _ = p.0.kill(); } } // gives the memory back
                    };
                    drop(todo);
                    if proc.is_none() {
                        proc = start(&exe, 1, 32);
                    }
                    let d = if quick.is_some() { depth } else { depth.min(FIRST) };
                    let found = proc.as_mut().and_then(|(_, stdin, lines, c)| {
                        if c.multipv { let _ = writeln!(stdin, "setoption name MultiPV value {}", if quick.is_some() { 1 } else { 2 }); }
                        evaluate(stdin, lines, &fen, d, ms)
                    });
                    let Some(found) = found else {
                        if !q.closed.swap(true, Relaxed) { q.more.notify_all(); let _ = out.send(Reply::Dead(exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())); ctx.request_repaint(); }
                        continue;
                    };
                    // a won or lost position, or one without moves, stays as it is
                    let last = quick.is_some() || d == depth || found.first().is_none_or(|l| l.0.abs() >= 1000);
                    let _ = out.send(Reply::Eval { fen: fen.clone(), ev: to_ev(&found, quick.as_deref().unwrap_or(&found)), last });
                    if !last { q.todo.lock().unwrap().deep.push_back((fen, found)); q.more.notify_one(); }
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
            });
        }
        Reviewer { q }
    }

    /// Positions to evaluate; `first` puts them ahead of what is waiting (the move just played).
    pub fn add(&self, fens: Vec<String>, first: bool) {
        let mut todo = self.q.todo.lock().unwrap();
        for f in fens {
            todo.first.retain(|x| *x != f);
            todo.deep.retain(|x| x.0 != f);
            if first { todo.first.push_front(f) } else { todo.first.push_back(f) }
        }
        drop(todo);
        self.q.more.notify_all();
    }

    /// Forgets what is still waiting: another game is on the board.
    pub fn clear(&self) { *self.q.todo.lock().unwrap() = Todo::default(); }
}

impl Drop for Reviewer {
    fn drop(&mut self) { self.q.closed.store(true, Relaxed); self.q.more.notify_all(); }
}

/// The evaluation of a position from its best line, and the best of the `others` that starts with another move.
fn to_ev(lines: &[(i32, String)], others: &[(i32, String)]) -> Option<Ev> {
    let (cp, mv) = lines.first()?.clone();
    let second = others.iter().find(|o| o.1 != mv).map(|o| o.0);
    Some((cp, mv, second))
}

/// One position at a depth (at most `ms`): its best lines (score, first move), none if it has no moves; None if the engine died.
fn evaluate(stdin: &mut ChildStdin, lines: &mut Lines, fen: &str, depth: u32, ms: u32) -> Option<Vec<(i32, String)>> {
    Some(search(stdin, lines, fen, &format!("depth {depth} movetime {ms}"))?.into_iter().map(|(cp, mut pv)| (cp, pv.swap_remove(0))).collect())
}

/// The best lines of a position, as many as MultiPV was set to; None if the engine died.
fn search(stdin: &mut ChildStdin, lines: &mut Lines, fen: &str, go: &str) -> Option<Vec<Scored>> {
    let _ = writeln!(stdin, "position fen {fen}\ngo {go}");
    let mut cur: [Option<Scored>; human::LOOK] = Default::default();
    while let Some(Ok(l)) = lines.next() {
        if l.starts_with("bestmove") {
            return Some(cur.into_iter().flatten().collect());
        }
        if !l.starts_with("info") || !l.contains(" pv ") { continue; }
        let t: Vec<&str> = l.split_whitespace().collect();
        let get = |k: &str| t.iter().position(|x| *x == k);
        let (Some(sc), Some(pv)) = (get("score"), get("pv")) else { continue };
        let idx: usize = get("multipv").and_then(|m| t[m + 1].parse().ok()).unwrap_or(1);
        if !(1..=cur.len()).contains(&idx) { continue; }
        let v: i32 = t[sc + 2].parse().unwrap_or(0);
        let cp = if t[sc + 1] == "mate" { if v > 0 { 1000 } else { -1000 } } else { v.clamp(-1000, 1000) };
        cur[idx - 1] = Some((cp, t[pv + 1..].iter().take(2).map(|s| s.to_string()).collect()));
    }
    None
}

/// The engine at its best, to judge moves: `n` lines at a time.
fn judge(stdin: &mut ChildStdin, caps: &Caps, n: usize) {
    if caps.limit { let _ = writeln!(stdin, "setoption name UCI_LimitStrength value false"); }
    if caps.skill { let _ = writeln!(stdin, "setoption name Skill Level value 20"); }
    if caps.multipv { let _ = writeln!(stdin, "setoption name MultiPV value {n}"); }
}

pub fn uci(m: &Move) -> String { m.to_uci(CastlingMode::Standard).to_string() }

/// What each of these moves gives away against the best of them, in winning chances (0..100), at a quick look.
fn given_away(stdin: &mut ChildStdin, lines: &mut Lines, caps: &Caps, fen: &str, moves: &[(Move, f32)]) -> Option<Vec<f64>> {
    judge(stdin, caps, moves.len());
    let names: Vec<String> = moves.iter().map(|m| uci(&m.0)).collect();
    let seen = search(stdin, lines, fen, &format!("depth 6 searchmoves {}", names.join(" ")))?;
    let win = |cp: i32| crate::win_pct(cp as f64);
    let best = seen.iter().map(|s| win(s.0)).fold(0.0, f64::max);
    Some(names.iter().map(|n| seen.iter().find(|s| s.1[0] == *n).map_or(0.0, |s| best - win(s.0))).collect())
}

pub struct Engine {
    tx: Sender<Job>,
}

impl Engine {
    /// A light engine: one thread, 16 MB of hash (about 260 MB of memory). Enough to play a move at a set Elo.
    pub fn new(exe: &Path, out: Sender<Reply>, ctx: eframe::egui::Context) -> Self { Self::with(exe, out, ctx, 1, 16) }

    /// An engine for the suggestions: a few threads and more hash, but never all the cores,
    /// so the board stays smooth. Each extra thread costs about 28 MB; ten of them made 600 MB per engine.
    pub fn heavy(exe: &Path, out: Sender<Reply>, ctx: eframe::egui::Context) -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self::with(exe, out, ctx, (cores / 4).clamp(1, 4), 64)
    }

    fn with(exe: &Path, out: Sender<Reply>, ctx: eframe::egui::Context, threads: usize, hash_mb: u32) -> Self {
        let (tx, rx) = channel::<Job>();
        let exe = exe.to_path_buf();
        std::thread::spawn(move || {
            let label = exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let Ok(mut job) = rx.recv() else { return }; // no process until there is something to do
            'run: loop {
            let Some((mut child, mut stdin, mut lines, caps)) = start(&exe, threads, hash_mb) else {
                let _ = out.send(Reply::Dead(label));
                ctx.request_repaint();
                return;
            };
            loop {
                while let Ok(newer) = rx.try_recv() { job = newer; } // only the latest request matters
                let mut ok = false; // false if the engine's output ended before an answer
                match job {
                    Job::Play { fen, elo } => {
                        // Strength: native UCI_Elo when the engine has it, else Skill Level, else search depth.
                        // ponytail: the depth/skill mappings are rough guesses, tune if an engine feels off.
                        let mut cmd = if caps.multipv { "setoption name MultiPV value 1\n".to_string() } else { String::new() }; // a person's move needs more
                        let go = match caps.elo.filter(|_| caps.limit) {
                            Some((lo, hi)) if elo >= lo => {
                                cmd += &format!("setoption name UCI_LimitStrength value true\nsetoption name UCI_Elo value {}\n", elo.min(hi));
                                "go movetime 400".to_string()
                            }
                            Some(_) => {
                                cmd += "setoption name UCI_LimitStrength value false\n";
                                if caps.skill { cmd += "setoption name Skill Level value 0\n"; }
                                format!("go depth {}", 1 + (elo - 1000) / 110)
                            }
                            None if caps.skill => {
                                cmd += &format!("setoption name Skill Level value {}\n", ((elo - 1000) / 80).min(20));
                                "go movetime 400".to_string()
                            }
                            None => format!("go depth {}", (1 + (elo - 1000) / 100).min(16)),
                        };
                        let _ = writeln!(stdin, "{cmd}position fen {fen}\n{go}");
                        while let Some(Ok(l)) = lines.next() {
                            if let Some(rest) = l.strip_prefix("bestmove ") {
                                let uci = rest.split_whitespace().next().unwrap_or("").to_string();
                                let _ = out.send(Reply::Play { fen, uci });
                                ok = true;
                                break;
                            }
                        }
                    }
                    Job::Hint { fen, depth, children } => {
                        // A capped depth follows the hint Elo: short, understandable lines.
                        // Uncapped (depth 0): search until the next job, sending the lines at each finished depth.
                        let mut best: Vec<Line> = vec![];
                        let reached;
                        ok = true;
                        if caps.multipv {
                            let go = if depth == 0 { "go infinite".to_string() } else { format!("go depth {depth}") };
                            let _ = writeln!(stdin, "setoption name MultiPV value 3\nposition fen {fen}\n{go}");
                            let mut cur: [Option<Line>; 3] = [None, None, None];
                            let (mut at, mut sent) = (0u32, 0u32); // depth of the lines in `cur`, depth last sent
                            let mut newer = None;
                            ok = false;
                            while let Some(Ok(l)) = lines.next() {
                                if l.starts_with("bestmove") { ok = true; break; }
                                if depth == 0 && newer.is_none() {
                                    if let Ok(j) = rx.try_recv() {
                                        newer = Some(j); // the user moved on: stop, and skip what is left of this one
                                        let _ = writeln!(stdin, "stop");
                                    }
                                }
                                if !l.starts_with("info") || !l.contains(" pv ") { continue; }
                                let t: Vec<&str> = l.split_whitespace().collect();
                                let get = |k: &str| t.iter().position(|x| *x == k);
                                let (Some(sc), Some(pv)) = (get("score"), get("pv")) else { continue };
                                let idx: usize = get("multipv").and_then(|m| t[m + 1].parse().ok()).unwrap_or(1);
                                if !(1..=3).contains(&idx) { continue; }
                                let d: u32 = get("depth").and_then(|i| t[i + 1].parse().ok()).unwrap_or(at);
                                // The first line of a new depth: the lines so far are a finished depth, send them.
                                if depth == 0 && newer.is_none() && idx == 1 && d > at && at > sent && at >= 8 {
                                    let _ = out.send(Reply::Hint { fen: fen.clone(), depth: at, lines: cur.iter().flatten().cloned().collect() });
                                    ctx.request_repaint();
                                    sent = at;
                                }
                                if idx == 1 { at = d; }
                                cur[idx - 1] = Some(Line {
                                    mate: t[sc + 1] == "mate",
                                    score: t[sc + 2].parse().unwrap_or(0),
                                    pv: t[pv + 1..].iter().take(6).map(|s| s.to_string()).collect(),
                                });
                            }
                            if let (true, Some(j)) = (ok, newer) {
                                job = j;
                                continue;
                            }
                            best = cur.into_iter().flatten().collect();
                            reached = at;
                        } else {
                            // No MultiPV (nor reliable `searchmoves`): score the position after every legal move
                            // with a shallower search, from the mover's side, and keep the best three.
                            let d = if depth == 0 { 10 } else { depth.saturating_sub(1).clamp(1, 10) };
                            reached = d + 1;
                            let mut scored: Vec<(i64, Line)> = vec![];
                            for (m, cfen, kind) in &children {
                                let line = match kind {
                                    1 => Line { mate: true, score: 1, pv: vec![m.clone()] },
                                    2 => Line { mate: false, score: 0, pv: vec![m.clone()] },
                                    _ => {
                                        let _ = writeln!(stdin, "position fen {cfen}\ngo depth {d}");
                                        let (mut cur, mut done) = (None, false);
                                        while let Some(Ok(l)) = lines.next() {
                                            if l.starts_with("bestmove") { done = true; break; }
                                            if !l.starts_with("info") || !l.contains(" pv ") { continue; }
                                            let t: Vec<&str> = l.split_whitespace().collect();
                                            let get = |k: &str| t.iter().position(|x| *x == k);
                                            let (Some(sc), Some(pv)) = (get("score"), get("pv")) else { continue };
                                            cur = Some((t[sc + 1] == "mate", t[sc + 2].parse::<i32>().unwrap_or(0), t[pv + 1..].iter().take(5).map(|s| s.to_string()).collect::<Vec<_>>()));
                                        }
                                        if !done { ok = false; break; }
                                        let Some((mate, v, rest)) = cur else { continue };
                                        let mut pv = vec![m.clone()];
                                        pv.extend(rest);
                                        Line { mate, score: -v, pv } // child score is for the opponent
                                    }
                                };
                                let key = if line.mate { if line.score > 0 { 100_000 - line.score as i64 } else { -100_000 - line.score as i64 } } else { line.score as i64 };
                                scored.push((key, line));
                            }
                            scored.sort_by(|a, b| b.0.cmp(&a.0));
                            best = scored.into_iter().take(3).map(|x| x.1).collect();
                        }
                        if ok {
                            let _ = out.send(Reply::Hint { fen, depth: reached, lines: best });
                        }
                    }
                    Job::Human { pos, last, elo, seed } => {
                        let t0 = std::time::Instant::now();
                        let (fen, odds) = (crate::fen_of(&pos), human::likely(&pos, last, elo));
                        if let Some(lost) = given_away(&mut stdin, &mut lines, &caps, &fen, &odds) {
                            ok = true;
                            let mut dice = crate::train::Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1); // spread out: a small seed would always give the favourite
                            let mut roll = || (dice.next() >> 11) as f64 / (1u64 << 53) as f64;
                            let k = human::pick(&human::weights(&odds, &lost, elo), roll());
                            // an obvious move comes at once, a hard one takes longer
                            let think = std::time::Duration::from_millis(500 + ((1.0 - odds[0].1 as f64) * (600.0 + 1600.0 * roll())) as u64);
                            if let Ok(j) = rx.recv_timeout(think.saturating_sub(t0.elapsed())) { job = j; continue; }
                            let _ = out.send(Reply::Play { fen, uci: uci(&odds[k].0) });
                        }
                    }
                    Job::People { pos, last, elo } => {
                        let (fen, odds) = (crate::fen_of(&pos), human::odds(&pos, last, elo));
                        judge(&mut stdin, &caps, 2);
                        if let Some(top) = search(&mut stdin, &mut lines, &fen, "depth 14 movetime 1500") {
                            let mut names: Vec<String> = odds.iter().take(3).map(|m| uci(&m.0)).collect();
                            if let Some(b) = top.first().filter(|b| !names.contains(&b.1[0])) { names.push(b.1[0].clone()); }
                            judge(&mut stdin, &caps, names.len());
                            if let Some(mut judged) = search(&mut stdin, &mut lines, &fen, &format!("depth 14 movetime 1500 searchmoves {}", names.join(" "))) {
                                ok = true;
                                judged.sort_by_key(|s| -s.0); // the best first
                                let second = judged.first().and_then(|b| top.iter().find(|t| t.1[0] != b.1[0])).map(|t| t.0);
                                let _ = out.send(Reply::People { fen, odds, judged, second });
                            }
                        }
                    }
                    Job::Why { fen, moves } => {
                        judge(&mut stdin, &caps, 2);
                        if let Some(judged) = search(&mut stdin, &mut lines, &fen, &format!("depth 10 searchmoves {} {}", moves[0], moves[1])) {
                            ok = true;
                            let _ = out.send(Reply::Why { fen, moves, judged });
                        }
                    }
                    Job::Stop => ok = true, // whatever it stopped already ended above

                }
                if !ok {
                    let _ = out.send(Reply::Dead(label.clone()));
                    ctx.request_repaint();
                    let _ = child.kill();
                    return;
                }
                ctx.request_repaint();
                match rx.recv_timeout(IDLE) {
                    Ok(j) => job = j,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        // idle: give the memory back, start again on the next job
                        let _ = writeln!(stdin, "quit");
                        let _ = child.wait();
                        match rx.recv() { Ok(j) => { job = j; continue 'run; } Err(_) => return }
                    }
                    Err(_) => { let _ = child.kill(); return; }
                }
            }
            }
        });
        Engine { tx }
    }

    pub fn send(&self, j: Job) {
        let _ = self.tx.send(j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fool's mate: 1.f3 e5 2.g4?? Qh4#. Review must see mate-in-1 after 2.g4 and no moves after the mate.
    #[test]
    fn review_fools_mate() {
        let (tx, rx) = channel();
        let r = Reviewer::new(&path(&known()[0]), 0, tx, eframe::egui::Context::default());
        let fens = [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2",
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3",
        ];
        r.add(fens.iter().map(|s| s.to_string()).collect(), false);
        let mut got = std::collections::HashMap::new();
        while got.len() < fens.len() {
            let Reply::Eval { fen, ev, .. } = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() else { panic!() };
            got.insert(fen, ev);
        }
        let e = got[fens[1]].as_ref().unwrap();
        assert_eq!((e.0, e.1.as_str()), (1000, "d8h4"));
        assert!(got[fens[0]].is_some() && got[fens[2]].is_none());
    }

    // The second best comes from the quick look, and is never the best move itself.
    #[test]
    fn second_best() {
        let l = |c: i32, m: &str| (c, m.to_string());
        let quick = [l(50, "e2e4"), l(20, "d2d4")];
        assert_eq!(to_ev(&[l(60, "e2e4")], &quick), Some((60, "e2e4".into(), Some(20))));
        assert_eq!(to_ev(&[l(90, "g1f3")], &quick), Some((90, "g1f3".into(), Some(50))));
        assert_eq!(to_ev(&quick, &quick), Some((50, "e2e4".into(), Some(20))));
        assert_eq!(to_ev(&[], &[]), None);
    }

    // How long a whole game takes at each depth: cargo test --release review_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn review_speed() {
        // Kasparov - Topalov, 1999
        let pgn = "1. e4 d6 2. d4 Nf6 3. Nc3 g6 4. Be3 Bg7 5. Qd2 c6 6. f3 b5 7. Nge2 Nbd7 8. Bh6 Bxh6 9. Qxh6 Bb7 10. a3 e5 11. O-O-O Qe7 12. Kb1 a6 13. Nc1 O-O-O 14. Nb3 exd4 15. Rxd4 c5 16. Rd1 Nb6 17. g3 Kb8 18. Na5 Ba8 19. Bh3 d5 20. Qf4+ Ka7 21. Rhe1 d4 22. Nd5 Nbxd5 23. exd5 Qd6 24. Rxd4 cxd4 25. Re7+ Kb6 26. Qxd4+ Kxa5 27. b4+ Ka4 28. Qc3 Qxd5 29. Ra7 Bb7 30. Rxb7 Qc4 31. Qxf6 Kxa3 32. Qxa6+ Kxb4 33. c3+ Kxc3 34. Qa1+ Kd2 35. Qb2+ Kd1 36. Bf1 Rd2 37. Rd7 Rxd7 38. Bxc4 bxc4 39. Qxh8 Rd3 40. Qa8 c3 41. Qa4+ Ke1 42. f4 f5 43. Kc1 Rd2 44. Qa7 1-0";
        let (mut pos, moves) = crate::pgn::parse_games(pgn)[0].replay().unwrap();
        let mut fens = vec![crate::fen_of(&pos)];
        for m in moves { pos = shakmaty::Position::play(pos, m).unwrap(); fens.push(crate::fen_of(&pos)); }
        std::fs::write(std::env::temp_dir().join("gambito_fens.txt"), fens.join("\n")).unwrap();
        for (k, l) in LEVELS.iter().enumerate() {
            let (tx, rx) = channel();
            let t0 = std::time::Instant::now();
            let r = Reviewer::new(&path(&known()[0]), k, tx, eframe::egui::Context::default());
            r.add(fens.clone(), false);
            let (mut seen, mut done, mut shown) = (std::collections::HashSet::new(), 0, 0.0);
            while done < fens.len() {
                let Reply::Eval { fen, last, .. } = rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap() else { panic!() };
                if seen.insert(fen) && seen.len() == fens.len() { shown = t0.elapsed().as_secs_f32(); }
                done += last as usize;
            }
            println!("{} positions, {}: first review {shown:.1} s, all {:.1} s", fens.len(), l.0, t0.elapsed().as_secs_f32());
        }
    }

    // An uncapped hint keeps sending deeper lines until stopped, then the engine takes the next job.
    #[test]
    fn uncapped_hint_deepens_until_stopped() {
        let (tx, rx) = channel();
        let e = Engine::new(&path(&known()[0]), tx, eframe::egui::Context::default());
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let children = crate::children(&shakmaty::Chess::default());
        e.send(Job::Hint { fen: start.into(), depth: 0, children: children.clone() });
        let mut depths = vec![];
        while depths.len() < 3 {
            match rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() {
                Reply::Hint { depth, lines, .. } => { assert_eq!(lines.len(), 3); depths.push(depth); }
                _ => panic!(),
            }
        }
        assert!(depths.windows(2).all(|w| w[1] > w[0]), "depths should grow: {depths:?}");
        e.send(Job::Stop);
        e.send(Job::Hint { fen: start.into(), depth: 4, children });
        // Replies of the stopped search may still be queued; the capped one must arrive.
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap() {
                Reply::Hint { depth: 4, lines, .. } => { assert_eq!(lines.len(), 3); break; }
                Reply::Hint { .. } => {}
                _ => panic!(),
            }
        }
    }

    // After 7...Bb4+ people rated 1500 block the check, and for the engine that is not a mistake.
    #[test]
    fn people_and_what_their_moves_are_worth() {
        let (tx, rx) = channel();
        let e = Engine::new(&path(&known()[0]), tx, eframe::egui::Context::default());
        let fen = "r1b1k2r/ppp2ppp/2n5/3qp3/1b2N3/3P1N2/PPP2PPP/R1BQK2R w KQkq - 1 8";
        let pos: Chess = fen.parse::<shakmaty::fen::Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
        let last = Some((Square::F8, Square::B4));
        e.send(Job::People { pos: pos.clone(), last, elo: 1500 });
        let Reply::People { odds, judged, .. } = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() else { panic!() };
        assert_eq!(uci(&odds[0].0), "c2c3");
        assert!(judged.len() >= 3 && judged.windows(2).all(|w| w[0].0 >= w[1].0));
        let win = |s: &Scored| crate::win_pct(s.0 as f64);
        assert!(win(&judged[0]) - win(judged.iter().find(|s| s.1[0] == "c2c3").unwrap()) < 15.0, "{judged:?}");
        for seed in 0..4 { // and the same engine then plays like one of them
            e.send(Job::Human { pos: pos.clone(), last, elo: 1500, seed });
            let Reply::Play { uci: u, .. } = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() else { panic!() };
            assert!(odds.iter().any(|m| uci(&m.0) == u && m.1 > 0.01), "{u}");
        }
    }

    // Does the Human give away as much as people of its rating? On positions nobody tuned it with (human\fresh.py):
    // cargo test --release like_people -- --ignored --nocapture
    #[test]
    #[ignore]
    fn like_people() {
        let text = std::fs::read_to_string("../human/runs/fresh.tsv").unwrap();
        let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
        let all = Mutex::new(vec![[0f64; 7]; 7]);
        std::thread::scope(|s| for t in 0..9 { let (rows, all) = (&rows, &all); s.spawn(move || {
            let (_p, mut stdin, mut lines, caps) = start(&path(&known()[0]), 1, 32).unwrap();
            for r in rows.iter().skip(t).step_by(9) {
                let pos: Chess = r[0].parse::<shakmaty::fen::Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
                let sq = |i: usize| r[1].get(i..i + 2).and_then(|s| s.parse::<Square>().ok());
                let (real, band) = (r[2].parse::<u32>().unwrap(), (r[2].parse::<usize>().unwrap() - 1000) / 200);
                let elo = real.min(human::MAX);
                let odds = human::likely(&pos, sq(0).zip(sq(2)), elo);
                let look = given_away(&mut stdin, &mut lines, &caps, r[0], &odds).unwrap();
                judge(&mut stdin, &caps, 1);
                let mut win = |go: String| crate::win_pct(search(&mut stdin, &mut lines, r[0], &go).unwrap().first().map_or(0, |s| s.0) as f64);
                let best = win("depth 12".into());
                let mut lost = |m: &str| (best - win(format!("depth 12 searchmoves {m}"))).max(0.0);
                let (person, each) = (lost(r[3]), odds.iter().map(|m| lost(&uci(&m.0))).collect::<Vec<_>>());
                let (w, raw) = (human::weights(&odds, &look, elo), human::weights(&odds, &vec![0.0; odds.len()], elo));
                let mean = |w: &[f64], f: &dyn Fn(usize) -> f64| w.iter().enumerate().map(|(i, w)| w * f(i)).sum::<f64>() / w.iter().sum::<f64>();
                let top = (0..w.len()).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap();
                let v = [1.0, person, mean(&w, &|i| each[i]), mean(&raw, &|i| each[i]), (person >= 20.0) as u8 as f64, mean(&w, &|i| (each[i] >= 20.0) as u8 as f64), (uci(&odds[top].0) == r[3]) as u8 as f64];
                for (a, b) in all.lock().unwrap()[band].iter_mut().zip(v) { *a += b; }
            }
        }); });
        println!("rating  lost a move: person, Human, (network alone)  big mistakes: person, Human  favourite = person's move");
        for (b, v) in all.lock().unwrap().iter().enumerate() { let n = v[0]; println!("{}  {:.2} {:.2} ({:.2})  {:.1}% {:.1}%  {:.1}%", 1000 + b * 200, v[1] / n, v[2] / n, v[3] / n, 100.0 * v[4] / n, 100.0 * v[5] / n, 100.0 * v[6] / n); }
    }

    // Whole games of the Human against itself, the way the app asks for its moves (a few minutes):
    // cargo test --release whole_games -- --ignored --nocapture
    #[test]
    #[ignore]
    fn whole_games() {
        use shakmaty::Position;
        std::thread::scope(|s| for (g, elo) in [1000, 1200, 1500, 1800, 2000, 2200].into_iter().enumerate() { s.spawn(move || {
            let (tx, rx) = channel();
            let e = Engine::new(&path(&known()[0]), tx, eframe::egui::Context::default());
            let (mut pos, mut last, mut sans, mut slowest) = (Chess::default(), None, vec![], 0);
            let mut seen = std::collections::HashMap::new();
            while !pos.is_game_over() && pos.halfmoves() < 100 && sans.len() < 400 && *seen.entry(crate::book::key(&pos)).and_modify(|n| *n += 1).or_insert(1) < 3 {
                let t0 = std::time::Instant::now();
                e.send(Job::Human { pos: pos.clone(), last, elo, seed: (g as u64 + 1) * 7919 + sans.len() as u64 * 104_729 });
                let Reply::Play { fen, uci: u } = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap() else { panic!() };
                assert_eq!(fen, crate::fen_of(&pos));
                slowest = slowest.max(t0.elapsed().as_millis());
                let m = shakmaty::uci::UciMove::from_ascii(u.as_bytes()).unwrap().to_move(&pos).unwrap(); // panics if illegal
                last = m.from().map(|f| (f, crate::dest(&m)));
                sans.push(shakmaty::san::SanPlus::from_move(pos.clone(), m.clone()).to_string());
                pos = pos.play(m).unwrap();
            }
            println!("{elo}: {} moves, {}, slowest {slowest} ms: {}", sans.len().div_ceil(2), if pos.is_checkmate() { "mate" } else { "drawn or cut" }, sans.join(" "));
        }); });
    }

    // A missing executable must report Dead instead of hanging the game.
    #[test]
    fn missing_engine_reports_dead() {
        let (tx, rx) = channel();
        let e = Engine::new(Path::new("C:/definitely/not/here.exe"), tx, eframe::egui::Context::default());
        e.send(Job::Play { fen: "8/8/8/8/8/8/8/K6k w - - 0 1".into(), elo: 1500 }); // the process only starts with a job
        assert!(matches!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Reply::Dead(_)));
    }
}

#[cfg(test)]
mod bundled {
    use super::*;

    // Every bundled engine must unpack, start, and answer a move at 1500 Elo and a 3-line hint.
    #[test]
    fn every_bundled_engine_plays_and_hints() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        for k in known() {
            let (tx, rx) = channel();
            let e = Engine::new(&path(&k), tx, eframe::egui::Context::default());
            e.send(Job::Play { fen: start.into(), elo: 1500 });
            match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                Ok(Reply::Play { uci, .. }) => assert!(uci.len() >= 4, "{}: bad move {uci:?}", k.name),
                _ => panic!("{} did not answer a Play job", k.name),
            }
            e.send(Job::Hint { fen: start.into(), depth: 6, children: crate::children(&shakmaty::Chess::default()) });
            match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                Ok(Reply::Hint { lines, .. }) => { println!("{}: {} hint line(s)", k.name, lines.len()); assert_eq!(lines.len(), 3, "{} should give 3 hints", k.name); }
                _ => panic!("{} did not answer a Hint job", k.name),
            }
        }
    }
}
