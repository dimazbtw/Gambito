//! Training data: the puzzles (a sample of the Lichess puzzle database, CC0), the player's puzzle
//! rating and lesson progress (kept in %APPDATA%\Gambito\progress.json), and the lessons.
use std::collections::HashMap;
use std::io::Read;
use crate::i18n::tl;

pub struct Puzzle {
    pub id: String,
    pub fen: String,        // position before the opponent's move
    pub moves: Vec<String>, // UCI; moves[0] is the opponent's, then the player and the opponent alternate
    pub rating: u32,
    pub themes: Vec<String>,
}

/// assets/puzzles.tsv.gz: id, FEN, moves, rating, themes (tab-separated; lists space-separated).
pub fn load_puzzles() -> Vec<Puzzle> {
    let mut text = String::new();
    let _ = flate2::read::GzDecoder::new(&include_bytes!("../assets/puzzles.tsv.gz")[..]).read_to_string(&mut text);
    text.lines().filter_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 5 { return None; }
        Some(Puzzle {
            id: f[0].into(), fen: f[1].into(), moves: f[2].split(' ').map(String::from).collect(),
            rating: f[3].parse().ok()?, themes: f[4].split(' ').map(String::from).collect(),
        })
    }).collect()
}

/// Lichess theme names in Portuguese (the ones worth showing).
pub fn theme_name(t: &str) -> Option<&'static str> {
    Some(tl(match t {
        "mate" => "Mate", "mateIn1" => "Mate em 1", "mateIn2" => "Mate em 2", "mateIn3" => "Mate em 3", "mateIn4" => "Mate em 4",
        "fork" => "Garfo", "pin" => "Cravada", "skewer" => "Espeto", "discoveredAttack" => "Ataque descoberto",
        "doubleCheck" => "Xeque duplo", "hangingPiece" => "Peça desprotegida", "deflection" => "Desvio", "attraction" => "Atração",
        "sacrifice" => "Sacrifício", "backRankMate" => "Mate na última fila", "smotheredMate" => "Mate abafado",
        "promotion" => "Promoção", "advancedPawn" => "Peão avançado", "endgame" => "Final", "middlegame" => "Meio-jogo",
        "opening" => "Abertura", "trappedPiece" => "Peça presa", "quietMove" => "Lance calmo", "defensiveMove" => "Defesa",
        "kingsideAttack" => "Ataque ao roque", "queensideAttack" => "Ataque na ala da dama", "exposedKing" => "Rei exposto",
        "capturingDefender" => "Eliminar o defensor", "interference" => "Interferência", "intermezzo" => "Lance intermédio",
        "xRayAttack" => "Raio X", "zugzwang" => "Zugzwang", "clearance" => "Desobstrução", "rookEndgame" => "Final de torres",
        "pawnEndgame" => "Final de peões", "queenEndgame" => "Final de damas", "bishopEndgame" => "Final de bispos",
        "knightEndgame" => "Final de cavalos", "castling" => "Roque", "enPassant" => "En passant", "underPromotion" => "Subpromoção",
        "anastasiaMate" => "Mate de Anastácia", "arabianMate" => "Mate árabe", "bodenMate" => "Mate de Boden",
        "hookMate" => "Mate do gancho", "doubleBishopMate" => "Mate dos dois bispos", "dovetailMate" => "Mate da cauda de andorinha",
        "crushing" => "Vantagem decisiva", "advantage" => "Vantagem", "equality" => "Igualar", "short" => "Curto", "long" => "Longo",
        "veryLong" => "Muito longo", "oneMove" => "Um lance",
        _ => return None,
    }))
}

// ---------- progress ----------

pub struct Progress {
    pub rating: f64,
    pub solved: u32,
    pub failed: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub seen: Vec<String>,            // puzzle ids already played (not offered again)
    pub lessons: HashMap<String, u32>, // lesson id -> practice items done
    pub history: Vec<f64>,            // rating after each puzzle (last 60)
    pub daily: Option<(u64, bool)>,   // (day, solved) of the puzzle of the day
    pub games: HashMap<String, f64>,  // best score of each mini-game (games.rs)
}

fn progress_path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Gambito").join("progress.json"))
}

impl Progress {
    pub fn load() -> Self {
        let v: serde_json::Value = progress_path().and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let n = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
        Progress {
            rating: v["rating"].as_f64().unwrap_or(1200.0),
            solved: n("solved"), failed: n("failed"), streak: n("streak"), best_streak: n("best_streak"),
            seen: v["seen"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            lessons: v["lessons"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x.as_u64().unwrap_or(0) as u32)).collect()).unwrap_or_default(),
            history: v["history"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default(),
            daily: v["daily"].as_array().and_then(|a| Some((a.first()?.as_u64()?, a.get(1)?.as_bool()?))),
            games: v["games"].as_object().map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_f64()?))).collect()).unwrap_or_default(),
        }
    }

    pub fn save(&self) {
        let v = serde_json::json!({
            "rating": self.rating, "solved": self.solved, "failed": self.failed, "streak": self.streak,
            "best_streak": self.best_streak, "seen": self.seen, "lessons": self.lessons, "history": self.history,
            "daily": self.daily.map(|(d, s)| serde_json::json!([d, s])),
            "games": self.games,
        });
        if let Some(p) = progress_path() {
            if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(p, v.to_string());
        }
    }

    /// Elo update after a puzzle; returns the change. Bigger steps for the first 15 puzzles.
    pub fn record(&mut self, puzzle_rating: u32, won: bool) -> f64 {
        let k = if self.solved + self.failed < 15 { 40.0 } else { 20.0 };
        let expected = 1.0 / (1.0 + 10f64.powf((puzzle_rating as f64 - self.rating) / 400.0));
        if self.history.is_empty() { self.history.push(self.rating); } // where it all starts: the results are the steps
        let delta = k * (if won { 1.0 } else { 0.0 } - expected);
        self.rating = (self.rating + delta).clamp(400.0, 3000.0);
        if won {
            self.solved += 1;
            self.streak += 1;
            self.best_streak = self.best_streak.max(self.streak);
        } else {
            self.failed += 1;
            self.streak = 0;
        }
        self.history.push(self.rating);
        if self.history.len() > 60 { self.history.remove(0); }
        delta
    }
}

/// Days since 1970 (for the puzzle of the day).
pub fn today() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400)
}

/// Small xorshift generator: enough to pick puzzles.
pub struct Rng(pub u64);
impl Rng {
    pub fn new() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Rng(t | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// A puzzle near `target` rating with the theme, not played before. The window widens until one is found.
pub fn pick(puzzles: &[Puzzle], seen: &[String], theme: Option<&str>, target: f64, rng: &mut Rng) -> Option<usize> {
    let fits = |p: &Puzzle| p.rating > 0 && theme.map_or(true, |t| p.themes.iter().any(|x| x == t));
    for (w, allow_seen) in [(100.0, false), (200.0, false), (400.0, false), (9999.0, false), (9999.0, true)] {
        let c: Vec<usize> = (0..puzzles.len())
            .filter(|&i| fits(&puzzles[i]) && (puzzles[i].rating as f64 - target).abs() <= w && (allow_seen || !seen.contains(&puzzles[i].id)))
            .collect();
        if !c.is_empty() { return Some(c[(rng.next() % c.len() as u64) as usize]); }
    }
    None
}

/// The puzzle of the day: same for everyone on a given day, from the 1000–1800 range.
pub fn daily(puzzles: &[Puzzle], day: u64) -> Option<usize> {
    let c: Vec<usize> = (0..puzzles.len()).filter(|&i| (1000..=1800).contains(&puzzles[i].rating)).collect();
    (!c.is_empty()).then(|| c[(day.wrapping_mul(2_654_435_761) % c.len() as u64) as usize])
}

// ---------- lessons ----------

pub enum Practice {
    /// Solve puzzles of this theme (up to this rating).
    Puzzles(&'static str, u32),
    /// Play this position against the engine until the goal.
    Endgame(&'static str, Goal),
    /// Play an opening's moves (the last one is the player's); and how many of them are on the board at each step of the text.
    Line(&'static str, &'static [usize]),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Goal { Mate, Promote }

pub struct Lesson {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// Example on the board (FEN) and arrows (from, to); None = the easiest puzzle of the theme.
    pub example: Option<(&'static str, &'static [(&'static str, &'static str, u8)])>, // arrows: from, to, colour (1 green = the move, 2 red = a threat, 0 = only the target square, red)
    pub practice: Practice,
}

/// How many puzzles complete a lesson.
pub const LESSON_PUZZLES: u32 = 5;

pub const LESSONS: &[Lesson] = &[
    Lesson { id: "fork", group: "Táticas", title: "Garfo",
        text: "Uma peça ataca duas ao mesmo tempo. O adversário só consegue salvar uma, e tu ganhas a outra. O cavalo é o rei dos garfos, porque salta e ataca em todas as direções, mas qualquer peça pode dar um, até um peão.\n\nNo exemplo, Cc7+ dá xeque ao rei e ataca a torre: o rei tem de sair e a torre cai.",
        example: Some(("r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1", &[("d5", "c7", 1), ("c7", "e8", 0), ("c7", "a8", 0)])),
        practice: Practice::Puzzles("fork", 1600) },
    Lesson { id: "pin", group: "Táticas", title: "Cravada",
        text: "Uma peça fica presa porque, se sair, deixa exposta uma peça mais valiosa atrás dela. Se atrás está o rei, a peça cravada nem pode mexer-se (cravada absoluta).\n\nNo exemplo, o bispo crava o cavalo ao rei: o cavalo não sai de c6. A seguir, ataca a peça cravada com outra, porque ela não foge.",
        example: Some(("4k3/8/2n5/8/B7/8/8/4K3 w - - 0 1", &[("a4", "e8", 2)])),
        practice: Practice::Puzzles("pin", 1600) },
    Lesson { id: "skewer", group: "Táticas", title: "Espeto",
        text: "É uma cravada ao contrário: a peça mais valiosa está à frente. Quando ela foge do ataque, a peça de trás fica à mercê.\n\nNo exemplo, Tb1+ dá xeque ao rei. O rei tem de sair da coluna b e a torre come a dama em b8.",
        example: Some(("1q6/8/8/1k6/8/8/4K3/7R w - - 0 1", &[("h1", "b1", 1), ("b1", "b8", 2)])),
        practice: Practice::Puzzles("skewer", 1700) },
    Lesson { id: "discoveredAttack", group: "Táticas", title: "Ataque descoberto",
        text: "Mexes uma peça e abres a linha de outra que estava atrás dela. Ficam duas ameaças num só lance: a da peça que se mexeu e a da que ficou a descoberto.\n\nNo exemplo, o bispo come a dama em a8 e, ao sair da coluna e, a torre dá xeque ao rei.",
        example: Some(("q3k3/8/8/8/4B3/8/8/K3R3 w - - 0 1", &[("e4", "a8", 1), ("e1", "e8", 2)])),
        practice: Practice::Puzzles("discoveredAttack", 1700) },
    Lesson { id: "doubleCheck", group: "Táticas", title: "Xeque duplo",
        text: "Duas peças dão xeque ao mesmo tempo. Não há bloqueio nem captura que resolva os dois xeques: o rei é obrigado a fugir. É o ataque descoberto mais forte que existe.\n\nNo exemplo, Cf6+ dá xeque com o cavalo e, ao mesmo tempo, abre a coluna e para a torre.",
        example: Some(("4k3/8/8/8/4N3/8/8/K3R3 w - - 0 1", &[("e4", "f6", 1), ("e1", "e8", 2)])),
        practice: Practice::Puzzles("doubleCheck", 1800) },
    Lesson { id: "hangingPiece", group: "Táticas", title: "Peças desprotegidas",
        text: "Antes de cada lance, faz duas perguntas: o que é que o adversário deixou sem defesa? E o que é que eu deixei? Uma peça atacada e sem defensores pode simplesmente ser comida.\n\nNo exemplo, o bispo em e6 não tem quem o defenda: Cxe6.",
        example: Some(("4k3/8/4b3/8/3N4/8/8/4K3 w - - 0 1", &[("d4", "e6", 1)])),
        practice: Practice::Puzzles("hangingPiece", 1400) },
    Lesson { id: "deflection", group: "Táticas", title: "Desvio",
        text: "Uma peça do adversário tem uma tarefa: defender uma casa ou outra peça. Obriga-a a sair (com um xeque, uma captura ou uma oferta) e o que ela guardava fica desprotegido.",
        example: None, practice: Practice::Puzzles("deflection", 1800) },
    Lesson { id: "attraction", group: "Táticas", title: "Atração",
        text: "Atrais uma peça do adversário, muitas vezes o rei, para uma casa má, quase sempre com um sacrifício. Lá, ela fica sujeita a um garfo, a uma cravada ou a mate.",
        example: None, practice: Practice::Puzzles("attraction", 1900) },
    Lesson { id: "mateIn1", group: "Mates", title: "Mate em 1",
        text: "Procura primeiro os xeques. Para cada xeque, vê se o rei tem para onde fugir, se alguém pode tapar a linha ou comer a peça que dá xeque. Se nada disso for possível, é mate.\n\nNo exemplo, Dg7# é mate: a dama está protegida pelo rei e tira todas as casas ao rei preto.",
        example: Some(("7k/2Q5/6K1/8/8/8/8/8 w - - 0 1", &[("c7", "g7", 1)])),
        practice: Practice::Puzzles("mateIn1", 1400) },
    Lesson { id: "backRankMate", group: "Mates", title: "Mate na última fila",
        text: "O rei rocado fica atrás dos seus peões. Se nenhuma peça guardar a última fila, uma torre ou a dama dá mate lá atrás. Para te defenderes, abre uma \"janela\" (h3 ou g3) ou mantém uma torre na primeira fila.\n\nNo exemplo, Ta8#.",
        example: Some(("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", &[("a1", "a8", 1)])),
        practice: Practice::Puzzles("backRankMate", 1600) },
    Lesson { id: "smotheredMate", group: "Mates", title: "Mate abafado",
        text: "O rei está rodeado pelas próprias peças e não tem para onde ir. Basta um xeque de cavalo, que não se pode tapar.\n\nNo exemplo, Cf7#.",
        example: Some(("6rk/6pp/8/6N1/8/8/8/6K1 w - - 0 1", &[("g5", "f7", 1)])),
        practice: Practice::Puzzles("smotheredMate", 1900) },
    Lesson { id: "mateIn2", group: "Mates", title: "Mate em 2",
        text: "Dois lances para o mate. Muitas vezes o primeiro é um xeque ou um sacrifício que tira a última casa de fuga ao rei. Pensa em todas as respostas do adversário antes de jogar.",
        example: None, practice: Practice::Puzzles("mateIn2", 1700) },
    Lesson { id: "kq", group: "Finais", title: "Rei e dama contra rei",
        text: "Com a dama, empurra o rei adversário para a borda: põe-na a um salto de cavalo dele e vai seguindo-o. Quando ele estiver na borda, traz o teu rei e dá mate.\n\nCuidado com o afogamento: se o rei adversário não tiver nenhum lance e não estiver em xeque, é empate. Deixa-lhe sempre uma casa até dares o mate.",
        example: Some(("8/8/8/4k3/8/8/8/3QK3 w - - 0 1", &[])),
        practice: Practice::Endgame("8/8/8/4k3/8/8/8/3QK3 w - - 0 1", Goal::Mate) },
    Lesson { id: "kr", group: "Finais", title: "Rei e torre contra rei",
        text: "A torre corta o rei numa fila ou coluna, como uma parede. O teu rei aproxima-se de frente ao outro (oposição), e então um xeque de torre empurra-o uma fila para trás. Repete até à borda e dá mate.\n\nSe o rei adversário atacar a torre, afasta-a para o outro lado do tabuleiro.",
        example: Some(("8/8/8/4k3/8/8/8/R3K3 w - - 0 1", &[])),
        practice: Practice::Endgame("8/8/8/4k3/8/8/8/R3K3 w - - 0 1", Goal::Mate) },
    Lesson { id: "kp", group: "Finais", title: "Rei e peão: a oposição",
        text: "O rei vai à frente do peão e abre-lhe caminho. Oposição: os reis frente a frente, com uma casa entre eles, e o adversário é que tem de jogar. Quem tem a oposição obriga o outro rei a ceder.\n\nCom o teu rei na sexta fila à frente do peão, a vitória é certa. Leva o peão até à promoção.",
        example: Some(("3k4/8/3K4/3P4/8/8/8/8 w - - 0 1", &[("d6", "e6", 1)])),
        practice: Practice::Endgame("3k4/8/3K4/3P4/8/8/8/8 w - - 0 1", Goal::Promote) },
    Lesson { id: "promotion", group: "Finais", title: "Promoção",
        text: "Um peão que chega à última fila vira dama (ou outra peça). Às vezes vale tudo, até sacrificar uma peça, para o fazer passar. Conta os tempos: quem chega primeiro?",
        example: None, practice: Practice::Puzzles("promotion", 1700) },
    Lesson { id: "opening", group: "Aberturas", title: "Princípios da abertura",
        text: "1. Ocupa o centro com peões (e4, d4).\n2. Desenvolve cavalos e bispos antes de mexer a dama.\n3. Faz o roque cedo para pôr o rei em segurança.\n4. Não mexas a mesma peça duas vezes sem razão.\n5. Liga as torres.\n\nDepois pratica com puzzles da abertura: armadilhas e táticas que aparecem logo nos primeiros lances.",
        example: Some(("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", &[("e2", "e4", 1), ("g1", "f3", 1), ("f1", "c4", 1), ("e1", "g1", 1)])),
        practice: Practice::Puzzles("opening", 1600) },
    Lesson { id: "queensGambit", group: "Gambitos", title: "Gambito da Dama",
        text: "Ofereces o peão de c4 para tirar o peão preto do centro. Quase não é um sacrifício: se as pretas o comerem, vais recuperá-lo com calma, e o centro fica teu.\n\nSe elas tentarem guardar o peão com b5, ataca a cadeia com a4 antes que ela fique firme.\n\nTrocados os peões, Df3 ataca a torre de a8 pela diagonal aberta, e as pretas perdem uma peça. É por isso que, neste gambito, o melhor é devolver o peão.",
        example: None, practice: Practice::Line("d4 d5 c4 dxc4 e3 b5 a4 c6 axb5 cxb5 Qf3", &[3, 7, 11]) },
    Lesson { id: "kingsGambit", group: "Gambitos", title: "Gambito do Rei",
        text: "A abertura dos românticos do século XIX. Dás o peão de f para dominar o centro e abrir a coluna f contra o rei preto.\n\nO cavalo em f3 impede o xeque da dama em h4. Se as pretas seguram o peão com g5, ataca logo a cadeia com h4.\n\nO cavalo salta para e5, o bispo aponta a f7 e o centro é teu. Mas atenção: o teu rei também ficou sem um peão à frente, por isso desenvolve depressa.",
        example: None, practice: Practice::Line("e4 e5 f4 exf4 Nf3 g5 h4 g4 Ne5 Nf6 Bc4 d5 exd5 Bd6 d4", &[3, 7, 15]) },
    Lesson { id: "evansGambit", group: "Gambitos", title: "Gambito Evans",
        text: "Na Abertura Italiana, b4 oferece um peão para afastar o bispo preto. O que ganhas é tempo: c3 ataca o bispo e prepara d4.\n\nCom c3 e d4, abres o centro enquanto o rei preto ainda está em e8.\n\nFaz o roque sem pressa de recuperar os peões. Db3, e5 e Ba3 são as ideias seguintes: todas apontam ao rei que ficou no meio.",
        example: None, practice: Practice::Line("e4 e5 Nf3 Nc6 Bc4 Bc5 b4 Bxb4 c3 Ba5 d4 exd4 O-O", &[7, 11, 13]) },
    Lesson { id: "scotchGambit", group: "Gambitos", title: "Gambito Escocês",
        text: "Abres o centro com d4 e, em vez de recuperares o peão, desenvolves o bispo para c4. É um gambito seguro, bom para começar.\n\nSe o cavalo preto sai para f6, e5 ataca-o. A resposta certa das pretas é d5, a atacar o teu bispo ao mesmo tempo.\n\nO bispo vai para b5, crava o cavalo de c6, e o teu cavalo recupera o peão em d4. Ficas com jogo ativo e sem material a menos.",
        example: None, practice: Practice::Line("e4 e5 Nf3 Nc6 d4 exd4 Bc4 Nf6 e5 d5 Bb5 Ne4 Nxd4", &[7, 9, 13]) },
    Lesson { id: "danishGambit", group: "Gambitos", title: "Gambito Dinamarquês",
        text: "Dois peões por desenvolvimento. Começas com d4 e, quando as pretas comem, ofereces outro com c3.\n\nDeixa-as comer e põe o bispo em c4, a olhar para f7.\n\nOs teus dois bispos apontam ao rei preto em diagonais abertas, e as pretas ainda não desenvolveram nada. A melhor defesa delas é devolver um peão com d5, para respirar.",
        example: None, practice: Practice::Line("e4 e5 d4 exd4 c3 dxc3 Bc4 cxb2 Bxb2", &[5, 7, 9]) },
    Lesson { id: "viennaGambit", group: "Gambitos", title: "Gambito Vienense",
        text: "Parecido com o Gambito do Rei, mas com o cavalo já em c3 a proteger e4. É um dos gambitos mais jogados online.\n\nSe as pretas comem em f4, e5 ataca o cavalo, e ele não tem boa casa: tem de voltar para g8.\n\nTens o centro e várias peças à frente; a seguir, d4 e Bxf4. A resposta certa das pretas era d5 no terceiro lance, a lutar pelo centro.",
        example: None, practice: Practice::Line("e4 e5 Nc3 Nf6 f4 exf4 e5 Ng8 Nf3", &[5, 7, 9]) },
    Lesson { id: "smithMorra", group: "Gambitos", title: "Gambito Smith-Morra",
        text: "Uma arma contra a Defesa Siciliana. Em vez das linhas longas, abres o centro com d4 e ofereces um peão com c3.\n\nO cavalo recupera em c3 e ficas com as colunas c e d abertas para as torres.\n\nO plano é simples e sempre o mesmo: bispo em c4, roque, dama em e2 e torre em d1, a fazer pressão na coluna d.",
        example: None, practice: Practice::Line("e4 c5 d4 cxd4 c3 dxc3 Nxc3 Nc6 Nf3 d6 Bc4 e6 O-O Nf6 Qe2", &[5, 7, 15]) },
    Lesson { id: "alienGambit", group: "Gambitos", title: "Alien Gambit",
        text: "Nasceu na internet, contra a Defesa Caro-Kann. Em vez de trocares os cavalos, saltas para g5, a olhar para f7.\n\nQuando o peão de h6 te ataca, sacrificas o cavalo em f7. O rei preto tem de o comer e fica a descoberto no meio do tabuleiro.\n\nDepois, Cf3 ameaça logo um xeque em e5. Se as pretas cravam esse cavalo com Bg4, ele salta na mesma: dá xeque e ataca o bispo. Para a engine, as pretas estão melhor se se defenderem bem, mas em partidas rápidas é muito difícil.",
        example: None, practice: Practice::Line("e4 c6 d4 d5 Nc3 dxe4 Nxe4 Nf6 Ng5 h6 Nxf7 Kxf7 Nf3 Bg4 Ne5+", &[9, 11, 15]) },
    Lesson { id: "friedLiver", group: "Gambitos", title: "Ataque Fígado Frito",
        text: "Na Defesa dos Dois Cavalos, o cavalo em g5 e o bispo em c4 atacam juntos a casa f7. As pretas têm de jogar d5.\n\nSe elas recapturam em d5 com o cavalo, sacrificas o teu em f7, e o rei tem de sair.\n\nDf3+ dá xeque e ataca o cavalo de d5. O rei vai para e6 para o defender, e Cc3 junta mais um atacante. Com as pretas, evita tudo isto com Ca5 em vez de recapturar.",
        example: None, practice: Practice::Line("e4 e5 Nf3 Nc6 Bc4 Nf6 Ng5 d5 exd5 Nxd5 Nxf7 Kxf7 Qf3+ Ke6 Nc3", &[7, 11, 15]) },
    Lesson { id: "budapestGambit", group: "Gambitos", title: "Gambito Budapeste",
        text: "Com as pretas, contra d4 e c4. Ofereces o peão de e5 e o cavalo salta para g4, para o recuperar.\n\nTodas as peças atacam e5: os dois cavalos e a dama em e7. O bispo dá xeque em b4 pelo caminho.\n\nE há uma armadilha famosa. Se as brancas comem o bispo com o peão de a3, o cavalo dá mate em d3: o peão de e2 está cravado pela dama e não o pode comer.",
        example: None, practice: Practice::Line("d4 Nf6 c4 e5 dxe5 Ng4 Bf4 Nc6 Nf3 Bb4+ Nbd2 Qe7 a3 Ngxe5 axb4 Nd3#", &[4, 12, 16]) },
    Lesson { id: "englundGambit", group: "Gambitos", title: "Gambito Englund",
        text: "Respondes a d4 com e5, logo no primeiro lance. Não é uma abertura sólida, mas tem uma armadilha em que muita gente cai.\n\nA dama sai para e7, dá xeque em b4 e come em b2. Agora as brancas têm de jogar Cc3.\n\nSe, em vez disso, atacam a dama com Bc3, o teu bispo crava-o em b4. Depois das trocas em c3, a dama dá mate em c1. Se as brancas conhecem a armadilha, ficam melhor: usa-o em partidas rápidas.",
        example: None, practice: Practice::Line("d4 e5 dxe5 Nc6 Nf3 Qe7 Bf4 Qb4+ Bd2 Qxb2 Bc3 Bb4 Qd2 Bxc3 Qxc3 Qc1#", &[2, 10, 16]) },
    Lesson { id: "staffordGambit", group: "Gambitos", title: "Gambito Stafford",
        text: "Na Defesa Russa, deixas o peão de e5 e ofereces a troca de cavalos. Em troca, as tuas peças saem muito depressa.\n\nO bispo em c5 e o cavalo em f6 apontam a f2, o ponto fraco das brancas.\n\nSe as brancas cravam o cavalo com Bg5, come em e4 na mesma! Quem leva a tua dama recebe mate com os dois bispos e o cavalo. Contra uma boa defesa ficas com um peão a menos, por isso usa-o em partidas rápidas.",
        example: None, practice: Practice::Line("e4 e5 Nf3 Nf6 Nxe5 Nc6 Nxc6 dxc6 d3 Bc5 Bg5 Nxe4 Bxd8 Bxf2+ Ke2 Bg4#", &[6, 10, 16]) },
    Lesson { id: "benkoGambit", group: "Gambitos", title: "Gambito Benko",
        text: "Um gambito de paciência. As pretas dão o peão de b para abrir as colunas a e b na ala da dama.\n\nCom o bispo em a6, se as brancas jogam e4, trocas os bispos e o rei delas perde o roque.\n\nO bispo vai para g7, e as torres para a8 e b8. A pressão sobre os peões de a2 e b2 dura a partida toda, até no final.",
        example: None, practice: Practice::Line("d4 Nf6 c4 c5 d5 b5 cxb5 a6 bxa6 Bxa6 Nc3 d6 e4 Bxf1 Kxf1 g6", &[6, 10, 16]) },
    Lesson { id: "albinGambit", group: "Gambitos", title: "Contragambito Albin",
        text: "A resposta agressiva ao Gambito da Dama: as pretas respondem a um gambito com outro.\n\nO peão de d4 crava-se no campo das brancas e incomoda o desenvolvimento delas. O lance natural, e3, é um erro.\n\nÉ a armadilha de Lasker: o peão chega a f2 com xeque e come em g1. Promove a cavalo, não a dama, porque o cavalo dá xeque!",
        example: None, practice: Practice::Line("d4 d5 c4 e5 dxe5 d4 e3 Bb4+ Bd2 dxe3 Bxb4 exf2+ Ke2 fxg1=N+", &[4, 6, 14]) },
    Lesson { id: "sicilian", group: "Defesas", title: "Defesa Siciliana",
        text: "A resposta mais jogada a e4. Em vez de copiares o peão do centro, controlas d4 a partir do lado.\n\nQuando as brancas abrem com d4, trocas o teu peão de c por um peão central. Ficas com a coluna c aberta e dois peões no centro contra um.\n\nEsta é a variante Najdorf: a6 tira a casa b5 às peças brancas e prepara b5. Muitas vezes há roques opostos e ataques dos dois lados.",
        example: None, practice: Practice::Line("e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6", &[2, 6, 10]) },
    Lesson { id: "french", group: "Defesas", title: "Defesa Francesa",
        text: "Sólida e de contra-ataque. Com e6 preparas d5, e o centro fica logo em disputa.\n\nSe as brancas avançam para e5, ataca a base da cadeia de peões com c5.\n\nO cavalo em c6 e a dama em b6 fazem pressão sobre d4. O ponto fraco é o bispo de c8, preso atrás do peão de e6: procura trocá-lo ou tirá-lo mais tarde.",
        example: None, practice: Practice::Line("e4 e6 d4 d5 e5 c5 c3 Nc6 Nf3 Qb6", &[4, 6, 10]) },
    Lesson { id: "caroKann", group: "Defesas", title: "Defesa Caro-Kann",
        text: "Das defesas mais seguras contra e4. Com c6 apoias d5 sem prender o bispo de c8, ao contrário da Francesa.\n\nTrocas em e4 e o bispo sai logo para f5, a atacar o cavalo.\n\nSe as brancas avançam o peão de h, abre a casa h7 para o bispo com h6. Depois: cavalo em d7, o outro em f6, e6 e roque.",
        example: None, practice: Practice::Line("e4 c6 d4 d5 Nc3 dxe4 Nxe4 Bf5 Ng3 Bg6 h4 h6", &[4, 8, 12]) },
    Lesson { id: "scandinavian", group: "Defesas", title: "Defesa Escandinava",
        text: "A mais direta: atacas o peão de e4 logo no primeiro lance. Há pouca teoria para decorar.\n\nA dama recaptura e, quando o cavalo a ataca, vai para a5, onde está segura e crava o cavalo se o peão de d2 sair.\n\nCom c6 a dama ganha uma saída e o centro fica firme. O bispo de c8 sai para f5 ou g4 antes de jogares e6.",
        example: None, practice: Practice::Line("e4 d5 exd5 Qxd5 Nc3 Qa5 d4 Nf6 Nf3 c6", &[2, 6, 10]) },
    Lesson { id: "pirc", group: "Defesas", title: "Defesa Pirc",
        text: "Deixas as brancas ocuparem o centro, para o atacares depois com as peças.\n\nO bispo vai para g7 e olha para o centro pela diagonal grande.\n\nCom o rei em segurança, rompe com e5 ou c5. Não esperes demasiado: sem esse contra-ataque, as brancas ficam com espaço a mais.",
        example: None, practice: Practice::Line("e4 d6 d4 Nf6 Nc3 g6 Nf3 Bg7 Be2 O-O", &[4, 8, 10]) },
    Lesson { id: "petrov", group: "Defesas", title: "Defesa Russa",
        text: "Em vez de defenderes o peão de e5, atacas o de e4. Também se chama Petrov e é muito sólida.\n\nAtenção: não comas em e4 logo a seguir, porque De2 ganha material. Primeiro expulsa o cavalo com d6.\n\nSó depois recuperas o peão. Com d5 o teu cavalo fica firme no centro e a posição é simétrica e segura.",
        example: None, practice: Practice::Line("e4 e5 Nf3 Nf6 Nxe5 d6 Nf3 Nxe4 d4 d5", &[4, 6, 10]) },
    Lesson { id: "queensDeclined", group: "Defesas", title: "Gambito da Dama Recusado",
        text: "A resposta clássica ao Gambito da Dama: não comes o peão, seguras o centro com e6.\n\nSe as brancas cravam o teu cavalo com Bg5, o bispo em e7 desfaz a cravada.\n\nFazes o roque e tens uma posição sem fraquezas. Depois, o cavalo vai para d7, e o avanço c5 liberta as tuas peças.",
        example: None, practice: Practice::Line("d4 d5 c4 e6 Nc3 Nf6 Bg5 Be7 e3 O-O", &[4, 8, 10]) },
    Lesson { id: "slav", group: "Defesas", title: "Defesa Eslava",
        text: "Defendes d5 com o peão de c, para deixares a diagonal do bispo de c8 aberta.\n\nCom os cavalos cá fora, podes mesmo comer em c4 e ameaçar b5. Por isso as brancas costumam responder com a4.\n\nO bispo sai para f5 antes de jogares e6. É a grande vantagem da Eslava sobre o Gambito da Dama Recusado.",
        example: None, practice: Practice::Line("d4 d5 c4 c6 Nf3 Nf6 Nc3 dxc4 a4 Bf5", &[4, 8, 10]) },
    Lesson { id: "kingsIndian", group: "Defesas", title: "Defesa Índia do Rei",
        text: "Contra d4, para quem gosta de atacar. Deixas as brancas fazerem um centro enorme e pões o bispo em g7.\n\nFazes o roque primeiro: o rei fica seguro antes de o centro abrir.\n\nAgora e5. Se as brancas fecham o centro com d5, o plano é avançar o peão de f e atacar o rei delas.",
        example: None, practice: Practice::Line("d4 Nf6 c4 g6 Nc3 Bg7 e4 d6 Nf3 O-O Be2 e5", &[6, 10, 12]) },
    Lesson { id: "nimzoIndian", group: "Defesas", title: "Defesa Nimzo-Índia",
        text: "Das mais respeitadas contra d4. O bispo crava o cavalo em b4 e impede as brancas de jogarem e4.\n\nFazes o roque e manténs a escolha: podes trocar em c3 e deixar às brancas peões dobrados.\n\nCom d5 e c5 atacas o centro pelos dois lados, com todas as peças a sair com facilidade.",
        example: None, practice: Practice::Line("d4 Nf6 c4 e6 Nc3 Bb4 e3 O-O Bd3 d5 Nf3 c5", &[6, 8, 12]) },
    Lesson { id: "grunfeld", group: "Defesas", title: "Defesa Grünfeld",
        text: "Uma defesa moderna: ofereces o centro às brancas para o bombardeares a seguir.\n\nTrocas o cavalo em c3 e as brancas ficam com um centro grande, mas que precisa de ser defendido.\n\nO bispo em g7 já ataca d4. O peão em c5 e o cavalo em c6 juntam-se a seguir. Se o centro branco cair, estás melhor.",
        example: None, practice: Practice::Line("d4 Nf6 c4 g6 Nc3 d5 cxd5 Nxd5 e4 Nxc3 bxc3 Bg7", &[6, 10, 12]) },
    Lesson { id: "dutch", group: "Defesas", title: "Defesa Holandesa",
        text: "Contra d4, f5 controla a casa e4 e mostra logo a intenção: atacar na ala do rei.\n\nO cavalo em f6 e o peão em e6 seguram o centro. Cuidado com a diagonal de e8 a h5: o teu rei perdeu um peão de proteção.\n\nDepois do roque, a dama costuma ir para e8 e h5, e o ataque começa. É uma defesa ambiciosa e com mais risco.",
        example: None, practice: Practice::Line("d4 f5 g3 Nf6 Bg2 e6 Nf3 Be7 O-O O-O", &[2, 6, 10]) },
];

// ---------- how they are played (learn.rs draws it) ----------
use crate::{dest, numbered, App, Class, Drill, Mark, Mode, PuzzleRun, Snapshot};
use shakmaty::{fen::Fen, san::SanPlus, uci::UciMove, CastlingMode, Chess, Color, Move, Position, Square};

fn parse_fen(f: &str) -> Option<Chess> {
    f.parse::<Fen>().ok()?.into_position(CastlingMode::Standard).ok()
}

/// The moves of an opening: position before, move, SAN.
pub(crate) fn line(moves: &str) -> Vec<(Chess, Move, String)> {
    let mut pos = Chess::default();
    moves.split(' ').map_while(|s| {
        let m = s.parse::<SanPlus>().ok()?.san.to_move(&pos).ok()?;
        let after = pos.clone().play(m.clone()).ok()?;
        Some((std::mem::replace(&mut pos, after), m, s.to_string()))
    }).collect()
}

/// How many times a lesson is practised to be done.
pub(crate) fn goal(l: usize) -> u32 { if matches!(LESSONS[l].practice, Practice::Puzzles(..)) { LESSON_PUZZLES } else { 1 } }

fn uci_move(u: &str, pos: &Chess) -> Option<Move> {
    UciMove::from_ascii(u.as_bytes()).ok()?.to_move(pos).ok()
}

/// Themes worth showing as tags (no "short", "advantage", ...).
pub(crate) fn shown_themes(themes: &[String]) -> Vec<&str> {
    const META: [&str; 8] = ["short", "long", "veryLong", "oneMove", "crushing", "advantage", "equality", "mate"];
    themes.iter().map(String::as_str).filter(|t| !META.contains(t) && theme_name(t).is_some()).collect()
}

/// The position a puzzle asks about, after the opponent's move, and that move.
pub(crate) fn puzzle_start(p: &Puzzle) -> (Chess, Option<(Square, Square)>) {
    let start = parse_fen(&p.fen).unwrap_or_default();
    match uci_move(&p.moves[0], &start).filter(|_| p.rating > 0) {
        Some(m) => { let last = m.from().map(|f| (f, dest(&m))); (start.play(m).unwrap(), last) }
        None => (start, None),
    }
}

/// The moves of the solution, numbered.
pub(crate) fn solution(p: &Puzzle) -> String {
    let (start, _) = puzzle_start(p);
    let mut pos = start.clone();
    let sans: Vec<String> = p.moves.iter().skip((p.rating > 0) as usize).map_while(|u| {
        let m = uci_move(u, &pos)?;
        let after = pos.clone().play(m.clone()).ok()?;
        Some(SanPlus::from_move(std::mem::replace(&mut pos, after), m).to_string())
    }).collect();
    numbered(&start, &sans)
}

/// Ratings mapped to 10..90 so the small chart can draw them.
pub(crate) fn rating_series(h: &[f64]) -> Vec<f32> {
    let (lo, hi) = h.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let span = (hi - lo).max(40.0);
    h.iter().map(|&x| (10.0 + 80.0 * (x - lo) / span) as f32).collect()
}

impl App {
    /// Training modes decide when the board takes moves.
    pub(crate) fn can_move(&self, live: bool) -> bool {
        match &self.mode {
            Mode::Free => true,
            Mode::Example => false,
            Mode::Puzzle(r) => live && !r.done && !r.showing && r.next_at.is_none() && r.undo_at.is_none(),
            Mode::Drill(d) => live && d.done.is_none(),
        }
    }

    /// Another game or position took the board: back to normal play, the saved game is dropped.
    pub(crate) fn leave_training(&mut self) {
        if matches!(self.mode, Mode::Free) { return; }
        self.mode = Mode::Free;
        self.snapshot = None;
        self.marks.clear();
        if matches!(self.tab, 3 | 4) { self.tab = 0; }
    }

    /// Keeps the game on the board aside before a puzzle or lesson takes it.
    fn enter_training(&mut self) {
        if let Some((at, _)) = self.main { self.back_to_main(at); }
        if matches!(self.mode, Mode::Free) && self.snapshot.is_none() {
            self.snapshot = Some(Snapshot {
                pos: self.pos.clone(), hist: std::mem::take(&mut self.hist), mvs: std::mem::take(&mut self.mvs),
                quality: std::mem::take(&mut self.quality), view: self.view.take(), review: self.review.take().filter(|_| !self.reviewing), me: self.me,
                flipped: self.flipped, last: self.last, loaded: self.loaded.take(), both: self.both, resigned: self.resigned, reviewing: false, game_idx: self.game_idx.take(),
            });
        }
        self.import = None;
        self.brush = None;
        self.show_picture = false;
        self.playing = false;
    }

    /// Puts a training position on the board (no history, nobody thinking).
    fn set_board(&mut self, pos: Chess, me: Color, mode: Mode) {
        self.enter_training();
        self.pos = pos;
        self.reset_history();
        self.loaded = None;
        self.both = false;
        self.game_idx = None;
        self.me = me;
        self.flipped = me == Color::Black;
        self.last = None;
        self.sel = None;
        self.drag = None;
        self.anim = None;
        self.hints.clear();
        self.waiting_hint = false;
        self.thinking = false;
        self.msg.clear();
        self.mode = mode;
    }

    /// Back to the game that was on the board before (Jogar).
    pub(crate) fn back_to_game(&mut self) {
        if matches!(self.mode, Mode::Free) { return; }
        self.mode = Mode::Free;
        self.empty_hand();
        self.marks.clear();
        self.anim = None;
        self.sel = None;
        match self.snapshot.take() {
            Some(s) => {
                (self.pos, self.hist, self.mvs, self.quality, self.view, self.review) = (s.pos, s.hist, s.mvs, s.quality, s.view, s.review);
                (self.me, self.flipped, self.last, self.loaded, self.both, self.game_idx) = (s.me, s.flipped, s.last, s.loaded, s.both, s.game_idx);
            }
            None => { self.pos = Chess::default(); self.reset_history(); self.me = Color::White; self.flipped = false; self.last = None; }
        }
        self.after_move();
        if self.loaded.is_some() { self.start_review(); }
    }

    fn run_mut(&mut self, f: impl FnOnce(&mut PuzzleRun)) {
        if let Mode::Puzzle(r) = &mut self.mode { f(r) }
    }

    // ---------- puzzles ----------

    pub(crate) fn start_puzzle(&mut self, idx: usize, lesson: Option<usize>, daily: bool) {
        let Some(pos) = parse_fen(&self.puzzles[idx].fen) else { return };
        let line = self.puzzles[idx].rating == 0; // an opening: the last move is the player's
        let me = if line && self.puzzles[idx].moves.len() % 2 == 1 { pos.turn() } else { !pos.turn() }; // the first move of a puzzle is the opponent's
        let id = self.puzzles[idx].id.clone();
        let rated = !line && !self.progress.seen.contains(&id);
        let next_at = (pos.turn() != me).then_some(self.time + 0.8);
        self.set_board(pos, me, Mode::Puzzle(PuzzleRun { idx, step: 0, checked: 0, failed: false, hinted: 0, done: false, delta: None, lesson, daily, rated, showing: false, next_at, undo_at: None }));
        self.thinking = next_at.is_some();
        self.pz_hub = false;
        if rated { self.progress.seen.push(id); self.progress.save(); }
    }

    /// A new puzzle: the lesson's theme, or the filter of the Exercícios screen, near the player's rating.
    pub(crate) fn next_puzzle(&mut self, lesson: Option<usize>) {
        if let Some(l) = lesson.filter(|&l| matches!(LESSONS[l].practice, Practice::Line(..))) { return self.start_practice(l); }
        let (theme, target) = match lesson.map(|l| &LESSONS[l].practice) {
            Some(Practice::Puzzles(t, max)) => (Some(*t), self.progress.rating.min(*max as f64 - 150.0)),
            _ => (self.pz_theme, self.progress.rating),
        };
        match pick(&self.puzzles, &self.progress.seen, theme, target, &mut self.rng) {
            Some(i) => self.start_puzzle(i, lesson, false),
            None => self.msg = tl("Não encontrei puzzles com esse tema.").into(),
        }
    }

    /// Timed parts of a puzzle: the opponent's replies and taking back a wrong move.
    pub(crate) fn tick_training(&mut self) {
        if let Ok(how) = std::env::var("GAMBITO_SOLVE") { self.dev_solve(&how); }
        let Mode::Puzzle(r) = &self.mode else { return };
        let (undo, next, showing) = (r.undo_at, r.next_at, r.showing);
        if undo.is_none() && next.is_none() { return; }
        self.ctx.request_repaint_after(std::time::Duration::from_millis(60));
        let now = self.time;
        if undo.map_or(false, |t| now >= t) {
            self.run_mut(|r| { r.undo_at = None; if showing { r.next_at = Some(now + 0.4); } });
            let n = self.hist.len();
            if n > 0 { self.truncate_to(n - 1); }
            self.run_mut(|r| r.checked = r.checked.min(n.saturating_sub(1)));
            self.thinking = showing;
        }
        if next.map_or(false, |t| now >= t) {
            let Mode::Puzzle(r) = &mut self.mode else { return };
            r.next_at = None;
            let Some(mv) = self.puzzles[r.idx].moves.get(r.step).and_then(|u| uci_move(u, &self.pos)) else { return };
            if self.pos.turn() != self.me { r.step += 1; } // the player's own moves are counted when checked
            self.view = None;
            self.play(mv);
        }
    }

    /// Dev only: GAMBITO_SOLVE=right|wrong|show plays the puzzle like a user would (wrong: one bad move first).
    fn dev_solve(&mut self, how: &str) {
        let Mode::Puzzle(r) = &self.mode else { return };
        let (idx, step, failed) = (r.idx, r.step, r.failed);
        if !self.can_move(self.view.is_none()) || self.pos.turn() != self.me { return; }
        if how == "show" { return self.puzzle_solution(); }
        let Some(exp) = self.puzzles[idx].moves.get(step).and_then(|u| uci_move(u, &self.pos)) else { return };
        let mv = if how == "wrong" && !failed { self.pos.legal_moves().into_iter().find(|m| *m != exp).unwrap_or(exp) } else { exp };
        if let Some(from) = mv.from() { self.try_move(from, dest(&mv)); }
    }

    /// After every move in a puzzle: was the player's move the solution?
    pub(crate) fn puzzle_after_move(&mut self) {
        let Some(k) = self.mvs.len().checked_sub(1) else { return };
        let (idx, step, showing) = match &mut self.mode {
            Mode::Puzzle(r) if r.checked <= k => { r.checked = k + 1; (r.idx, r.step, r.showing) }
            _ => return, // this move was already judged
        };
        let (now, total, mate) = (self.time, self.puzzles[idx].moves.len(), self.pos.is_checkmate());
        if self.pos_at(k).turn() != self.me {
            // the opponent's move: the player's turn (or the next move of the solution being shown)
            if showing && step < total { self.run_mut(|r| r.next_at = Some(now + 0.9)); self.thinking = true; }
            return;
        }
        let expected = self.puzzles[idx].moves.get(step).and_then(|u| uci_move(u, self.pos_at(k)));
        if expected.as_ref() == Some(&self.mvs[k]) || mate { // any mate is as good as the one in the solution
            self.quality[k] = Some((Class::Best, None));
            let fin = step + 1 >= total || mate;
            self.run_mut(|r| { r.step += 1; if !fin { r.next_at = Some(now + 0.45); } });
            if fin { self.finish_puzzle(); } else { self.thinking = true; }
        } else {
            self.quality[k] = Some((Class::Mistake, None));
            self.fail_puzzle();
            self.run_mut(|r| r.undo_at = Some(now + 0.8));
            self.thinking = true;
        }
    }

    /// First wrong move, hint or look at the solution: the puzzle counts as failed (once).
    fn fail_puzzle(&mut self) {
        let Mode::Puzzle(r) = &mut self.mode else { return };
        if r.failed { return; }
        r.failed = true;
        crate::sound::play(crate::sound::Snd::Wrong);
        if r.rated {
            r.delta = Some(self.progress.record(self.puzzles[r.idx].rating, false));
            if r.daily { self.progress.daily = Some((today(), false)); }
            self.progress.save();
        }
    }

    fn finish_puzzle(&mut self) {
        self.thinking = false;
        let Mode::Puzzle(r) = &mut self.mode else { return };
        r.done = true; // `showing` stays set: it tells the result card the solution was shown
        r.next_at = None;
        let mut news: Option<String> = None;
        if !r.failed {
            crate::sound::play(crate::sound::Snd::Right);
            if r.rated {
                let best = self.progress.best_streak;
                r.delta = Some(self.progress.record(self.puzzles[r.idx].rating, true));
                let s = self.progress.streak;
                if s > best && s >= 3 { news = Some(tr!("Nova melhor sequência: {} puzzles certos seguidos!", s)); }
                else if [5, 10, 20, 50, 100].contains(&s) { news = Some(tr!("{} puzzles certos seguidos!", s)); }
            }
            if r.daily { self.progress.daily = Some((today(), true)); news = Some(tl("Puzzle do dia resolvido. Volta amanhã para o próximo!").into()); }
            if let Some(l) = r.lesson {
                let n = self.progress.lessons.entry(LESSONS[l].id.to_string()).or_insert(0);
                *n += 1;
                if *n == goal(l) { news = Some(tr!("Lição concluída: {}", tl(LESSONS[l].title))); }
            }
        }
        self.progress.save();
        if let Some(n) = news { self.notify(3, n); }
    }

    /// First press: the piece to move. Second: the whole move.
    pub(crate) fn puzzle_hint(&mut self) {
        if !self.can_move(self.view.is_none()) { return; }
        let (idx, step, hinted) = match &self.mode { Mode::Puzzle(r) => (r.idx, r.step, r.hinted), _ => return };
        let Some(mv) = self.puzzles[idx].moves.get(step).and_then(|u| uci_move(u, &self.pos)) else { return };
        let Some(from) = mv.from() else { return };
        self.fail_puzzle();
        self.run_mut(|r| r.hinted += 1);
        self.marks = vec![if hinted == 0 { Mark::Square(from, 1) } else { Mark::Arrow(from, dest(&mv), 1) }];
    }

    pub(crate) fn puzzle_solution(&mut self) {
        if !matches!(&self.mode, Mode::Puzzle(r) if !r.done && !r.showing) { return; }
        self.fail_puzzle();
        self.marks.clear();
        let now = self.time;
        self.run_mut(|r| { r.showing = true; if r.next_at.is_none() && r.undo_at.is_none() { r.next_at = Some(now + 0.3); } });
        self.thinking = true;
    }

    // ---------- lessons ----------

    /// Opens a lesson: its text in the panel and its example on the board.
    pub(crate) fn open_lesson(&mut self, l: usize) {
        let Some(lesson) = LESSONS.get(l) else { return };
        self.lesson = Some(l);
        self.tab = 4;
        self.step = 0;
        if let Practice::Line(moves, at) = lesson.practice {
            let all = line(moves);
            let me = if all.len() % 2 == 1 { Color::White } else { Color::Black };
            self.set_board(Chess::default(), me, Mode::Example);
            for (before, m, san) in all {
                self.pos = before.clone().play(m.clone()).unwrap();
                self.hist.push((before, san));
                self.mvs.push(m);
                self.quality.push(None);
            }
            self.last = self.mvs.last().and_then(|m| m.from().map(|f| (f, dest(m))));
            self.view = Some(0);
            return self.play_to(at[0]);
        }
        let (pos, marks) = self.example(l);
        let Some(pos) = pos else { return };
        let me = pos.turn();
        self.set_board(pos, me, Mode::Example);
        if self.example_step(l) == 0 { self.marks = marks; }
    }

    /// The example of a lesson: the position, and what is drawn on it.
    fn example(&self, l: usize) -> (Option<Chess>, Vec<Mark>) {
        let lesson = &LESSONS[l];
        match lesson.example {
            // colour 0: not an arrow, the target square in red (what a knight attacks reads better that way)
            Some((fen, arrows)) => (parse_fen(fen), arrows.iter().filter_map(|(a, b, c)| {
                let (a, b) = (a.parse().ok()?, b.parse().ok()?);
                Some(if *c == 0 { Mark::Square(b, 0) } else { Mark::Arrow(a, b, *c) })
            }).collect()),
            None => {
                // the easiest puzzle of the theme, after the opponent's move, with the answer drawn
                let t = match lesson.practice { Practice::Puzzles(t, _) => t, _ => "" };
                let found = self.puzzles.iter().filter(|p| p.themes.iter().any(|x| x == t)).min_by_key(|p| p.rating).and_then(|p| {
                    let start = parse_fen(&p.fen)?;
                    let pos = start.clone().play(uci_move(&p.moves[0], &start)?).ok()?;
                    let key = uci_move(p.moves.get(1)?, &pos)?;
                    Some((pos, key))
                });
                match found {
                    Some((pos, key)) => (Some(pos), key.from().map(|f| Mark::Arrow(f, dest(&key), 1)).into_iter().collect()),
                    None => (None, vec![]),
                }
            }
        }
    }

    /// Which part of the text talks about the example: its drawings wait for it.
    pub(crate) fn example_step(&self, l: usize) -> usize { LESSONS[l].text.split("\n\n").position(|t| t.contains("exemplo")).unwrap_or(0) }

    /// Another part of the text: the board goes with it.
    pub(crate) fn lesson_step(&mut self, k: usize) {
        let Some(l) = self.lesson else { return };
        self.step = k;
        if let Practice::Line(_, at) = LESSONS[l].practice { return self.play_to(at[k]); }
        self.marks = if k >= self.example_step(l) { self.example(l).1 } else { vec![] };
    }

    /// The small board beside the path: the moves to play on it, or a position and its drawings.
    pub(crate) fn lesson_preview(&self, l: usize) -> (Vec<(Chess, Move, String)>, Chess, Vec<Mark>) {
        if let Practice::Line(moves, _) = LESSONS[l].practice { return (line(moves), Chess::default(), vec![]); }
        let (pos, marks) = self.example(l);
        (vec![], pos.unwrap_or_default(), marks)
    }

    /// Plays the moves on the board one by one, up to position `n`.
    pub(crate) fn play_to(&mut self, n: usize) {
        let cur = self.view.unwrap_or(self.hist.len());
        if !crate::motion::on() || n <= cur { self.playing = false; return self.goto(n); }
        (self.playing, self.play_t, self.play_stop) = (true, self.time, n);
    }

    pub(crate) fn start_practice(&mut self, l: usize) {
        match LESSONS[l].practice {
            Practice::Puzzles(..) => self.next_puzzle(Some(l)),
            Practice::Line(moves, _) => {
                let id = LESSONS[l].id;
                let idx = self.puzzles.iter().position(|p| p.rating == 0 && p.id == id).unwrap_or_else(|| {
                    let moves = line(moves).iter().map(|(_, m, _)| m.to_uci(CastlingMode::Standard).to_string()).collect();
                    self.puzzles.push(Puzzle { id: id.into(), fen: crate::fen_of(&Chess::default()), moves, rating: 0, themes: vec![] });
                    self.puzzles.len() - 1
                });
                self.start_puzzle(idx, Some(l), false);
            }
            Practice::Endgame(fen, goal) => {
                let Some(pos) = parse_fen(fen) else { return };
                let me = pos.turn();
                self.set_board(pos, me, Mode::Drill(Drill { lesson: l, goal, done: None, hints: false }));
                self.after_move();
            }
        }
    }

    /// Endgame lessons: reached the goal (or a draw)? True stops the engine from replying.
    pub(crate) fn drill_after_move(&mut self) -> bool {
        let me = self.me;
        let Mode::Drill(d) = &mut self.mode else { return false };
        if d.done.is_some() { return true; }
        let board = self.pos.board();
        let won = match d.goal {
            Goal::Mate => self.pos.is_checkmate() && self.pos.turn() != me,
            Goal::Promote => !(board.by_color(me) & board.queens()).is_empty(),
        };
        if won {
            d.done = Some(true);
            let l = d.lesson;
            let first = !self.progress.lessons.contains_key(LESSONS[l].id);
            self.progress.lessons.insert(LESSONS[l].id.to_string(), 1);
            self.progress.save();
            if first { self.notify(3, tr!("Lição concluída: {}", tl(LESSONS[l].title))); }
            return true;
        }
        if self.pos.is_game_over() { d.done = Some(false); return true; }
        false
    }

    /// How many times a lesson was practised.
    pub(crate) fn lesson_count(&self, l: usize) -> u32 { self.progress.lessons.get(LESSONS[l].id).copied().unwrap_or(0) }
    pub(crate) fn lesson_done(&self, l: usize) -> bool { self.lesson_count(l) >= goal(l) }

    pub(crate) fn lessons_done(&self) -> usize {
        (0..LESSONS.len()).filter(|&l| self.lesson_done(l)).count()
    }

    // ---------- Início ----------

    /// The game kept on the board (live, or put aside while training): its position, move count and a title.
    pub(crate) fn kept_game(&self) -> Option<(Chess, usize, bool, String, String)> {
        let opp = || tr!("Partida contra {}", self.engines[self.opp].name);
        let describe = |loaded: &Option<crate::GameInfo>, both: bool, n: usize| -> (String, String) {
            match loaded {
                Some(i) if !i.result.is_empty() => (format!("{} vs {}", i.white, i.black), tr!("{} lances · {}", n, i.result)),
                Some(i) => (format!("{} vs {}", i.white, i.black), tr!("{} lances", n)),
                None if both => (tl("Análise livre").into(), tr!("{} lances", n)),
                None => (opp(), tr!("Lance {} · Elo {}", n / 2 + 1, self.elo)),
            }
        };
        match (&self.mode, &self.snapshot) {
            (Mode::Free, _) if !self.hist.is_empty() => {
                let (t, s) = describe(&self.loaded, self.both, self.hist.len());
                Some((self.pos.clone(), self.hist.len(), self.flipped, t, s))
            }
            (Mode::Free, _) => None,
            (_, Some(s)) if !s.hist.is_empty() => {
                let (t, sub) = describe(&s.loaded, s.both, s.hist.len());
                Some((s.pos.clone(), s.hist.len(), s.flipped, t, sub))
            }
            _ => None,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{fen::Fen, CastlingMode, Chess, Position, uci::UciMove};

    #[test]
    fn lesson_examples_are_legal() {
        for l in LESSONS {
            for fen in l.example.iter().map(|e| e.0).chain(match l.practice { Practice::Endgame(f, _) => Some(f), _ => None }) {
                let pos: Chess = fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap_or_else(|e| panic!("{}: {e}", l.id));
                assert!(!pos.is_game_over(), "{}", l.id);
            }
        }
    }

    /// The moves in the lessons are possible: the green arrows of the examples, and every opening.
    #[test]
    fn lesson_moves_are_legal() {
        for l in LESSONS {
            if let Some((fen, arrows)) = l.example.filter(|_| l.id != "opening") { // its arrows are White's plan, not a sequence
                for (a, b, _) in arrows.iter().filter(|x| x.2 == 1) { assert!(uci_move(&format!("{a}{b}"), &parse_fen(fen).unwrap()).is_some(), "{}: {a}{b}", l.id); }
            }
            if let Practice::Line(moves, at) = l.practice {
                let all = line(moves);
                assert_eq!(all.len(), moves.split(' ').count(), "{}: stops at move {}", l.id, all.len() + 1);
                for (before, m, san) in &all { assert_eq!(&SanPlus::from_move(before.clone(), m.clone()).to_string(), san, "{}", l.id); }
                assert!(at.len() == l.text.split("\n\n").count() && at.is_sorted() && at.last() == Some(&all.len()), "{}", l.id);
                let black = l.group == "Defesas" || ["budapestGambit", "englundGambit", "staffordGambit", "benkoGambit", "albinGambit"].contains(&l.id);
                assert_eq!(all.len() % 2 == 0, black, "{}: the last move is the player's", l.id);
            }
        }
    }

    /// What the engine thinks of the last position of every opening: cargo test --release line_evals -- --ignored --nocapture
    #[test]
    #[ignore]
    fn line_evals() {
        let (tx, rx) = std::sync::mpsc::channel();
        let r = crate::engine::Reviewer::new(&crate::engine::path(&crate::engine::known()[0]), 2, tx, crate::egui::Context::default());
        let mut want = HashMap::new();
        for l in LESSONS {
            if let Practice::Line(moves, _) = l.practice {
                let all = line(moves);
                let (p, m, _) = all.last().unwrap();
                want.insert(crate::fen_of(p), (l.id, m.to_uci(CastlingMode::Standard).to_string()));
            }
        }
        r.add(want.keys().cloned().collect(), false);
        let mut left = want.len();
        while left > 0 {
            let Ok(crate::engine::Reply::Eval { fen, ev, last }) = rx.recv() else { panic!() };
            if !last { continue; }
            left -= 1;
            println!("{:?}: before the last move {:?}", want[&fen], ev);
        }
    }

    #[test]
    fn puzzles_load_and_play() {
        let ps = load_puzzles();
        assert!(ps.len() > 5000, "{}", ps.len());
        for p in ps.iter().step_by(97) {
            let mut pos: Chess = p.fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
            for m in &p.moves {
                let mv = UciMove::from_ascii(m.as_bytes()).unwrap().to_move(&pos).unwrap();
                pos = pos.play(mv).unwrap();
            }
        }
        for l in LESSONS {
            if let Practice::Puzzles(t, max) = l.practice {
                let n = ps.iter().filter(|p| p.rating <= max && p.themes.iter().any(|x| x == t)).count();
                assert!(n >= 30, "{t}: {n}");
            }
        }
    }

    #[test]
    fn rating_moves_both_ways() {
        let mut p = Progress { rating: 1200.0, solved: 0, failed: 0, streak: 0, best_streak: 0, seen: vec![], lessons: HashMap::new(), history: vec![], daily: None, games: HashMap::new() };
        assert!(p.record(1200, true) > 0.0);
        assert!(p.record(1200, false) < 0.0);
        assert_eq!((p.solved, p.failed, p.streak, p.best_streak), (1, 1, 0, 1));
    }

    /// Builds assets/puzzles.tsv.gz from the Lichess puzzle database (lichess_db_puzzle.csv.zst):
    ///   PUZZLE_DB=<path to the .zst> cargo test --release build_puzzle_set -- --ignored --nocapture
    /// Keeps well-played puzzles only, a few hundred per 100 rating points, plus enough of every lesson theme.
    #[test]
    #[ignore]
    fn build_puzzle_set() {
        let path = std::env::var("PUZZLE_DB").expect("PUZZLE_DB");
        let mut src = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        // the file is many zstd frames, each after a skippable frame (pzstd): decode them one by one
        let mut text: Vec<u8> = vec![];
        loop {
            let mut hdr = [0u8; 4];
            if src.read_exact(&mut hdr).is_err() { break; }
            if u32::from_le_bytes(hdr) & 0xFFFF_FFF0 == 0x184D_2A50 {
                let mut len = [0u8; 4];
                src.read_exact(&mut len).unwrap();
                std::io::copy(&mut (&mut src).take(u32::from_le_bytes(len) as u64), &mut std::io::sink()).unwrap();
                continue;
            }
            let mut dec = ruzstd::decoding::StreamingDecoder::new((&hdr[..]).chain(&mut src)).unwrap();
            dec.read_to_end(&mut text).unwrap();
        }
        let dec = &text[..];
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let lesson_themes: Vec<&str> = LESSONS.iter().filter_map(|l| match l.practice { Practice::Puzzles(t, _) => Some(t), _ => None }).collect();
        // reservoir per (theme or "", rating band)
        let mut res: HashMap<(String, u32), (u64, Vec<String>)> = HashMap::new();
        let mut take = |key: (String, u32), cap: usize, line: &String, rng: &mut Rng| {
            let e = res.entry(key).or_default();
            e.0 += 1;
            if e.1.len() < cap { e.1.push(line.clone()); } else {
                let j = (rng.next() % e.0) as usize;
                if j < cap { e.1[j] = line.clone(); }
            }
        };
        let (mut total, mut kept) = (0u64, 0u64);
        for line in std::io::BufRead::lines(std::io::BufReader::new(dec)).skip(1) {
            let line = line.unwrap();
            total += 1;
            // PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags
            let f: Vec<&str> = line.split(',').collect();
            if f.len() < 8 { continue; }
            let (rating, dev, pop, plays): (u32, u32, i32, u32) = (f[3].parse().unwrap_or(0), f[4].parse().unwrap_or(999), f[5].parse().unwrap_or(0), f[6].parse().unwrap_or(0));
            if !(500..=2600).contains(&rating) || dev > 100 || pop < 80 || plays < 300 { continue; }
            kept += 1;
            let out = format!("{}\t{}\t{}\t{}\t{}", f[0], f[1], f[2], rating, f[7]);
            take((String::new(), rating / 100), 260, &out, &mut rng);
            let themes: Vec<&str> = f[7].split(' ').collect();
            for t in &lesson_themes {
                if themes.contains(t) { take((t.to_string(), rating / 200), 30, &out, &mut rng); }
            }
        }
        let mut all: Vec<String> = res.into_values().flat_map(|v| v.1).collect();
        all.sort_by_key(|l| (l.split('\t').nth(3).unwrap().parse::<u32>().unwrap(), l.clone()));
        all.dedup();
        let mut gz = flate2::write::GzEncoder::new(std::fs::File::create("assets/puzzles.tsv.gz").unwrap(), flate2::Compression::best());
        std::io::Write::write_all(&mut gz, (all.join("\n") + "\n").as_bytes()).unwrap();
        gz.finish().unwrap();
        println!("read {total} puzzles, {kept} passed the filters, wrote {}", all.len());
    }
}
