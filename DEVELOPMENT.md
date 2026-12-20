# Gambito — development

Technical notes for building Gambito or working on the code. What the app is and does is in the [README](README.md).

## Building

Requirements: 64-bit Windows, [Rust](https://rustup.rs) (with the Visual Studio build tools), PowerShell.

```powershell
# 1. download the engines (pinned versions, SHA-256 checked) into assets/engines/ (to run the app and the tests)
powershell -ExecutionPolicy Bypass -File scripts/fetch-engines.ps1

# 2. build (the exe ends up in target/release/gambito.exe)
cargo build --release

# 3. tests
cargo test --release

# 4. installer: the same exe under another name
Copy-Item target/release/gambito.exe dist/Gambito-Setup.exe
```

With very long paths Windows can fail to link the executable. If that happens, use a short build folder:
`$env:CARGO_TARGET_DIR="C:\xt"`.

There is also a test that talks to the real chess.com API (off by default):
`cargo test live_api -- --ignored --nocapture`.

The puzzles (`assets/puzzles.tsv.gz`) are already in the repository. To build them again, download
`lichess_db_puzzle.csv.zst` from [database.lichess.org](https://database.lichess.org/#puzzles) (about 310 MB) and run
`$env:PUZZLE_DB="path\lichess_db_puzzle.csv.zst"; cargo test --release build_puzzle_set -- --ignored --nocapture`.
It keeps well-played puzzles (popularity ≥ 80, ≥ 300 plays), up to 260 per 100 rating points, plus at least 30 of
each lesson theme per 200 points.

The `.github/workflows/release.yml` workflow does all of this on GitHub: run it by hand (Actions → Release) or push a
tag such as `v1.0.0` to also publish the Release with the installer.

## Technical notes

- Gambito looks for the engines in `engines\` next to the exe (where the installer puts them) and, in a development
  build, in `assets/engines/`.
- **Installer** (`src/setup.rs`): the exe shows the setup screen when its name contains "setup" or with `--install`,
  and the uninstall screen with `--uninstall` (what Windows "Installed apps" runs). `--silent` does everything
  without a window (all engines; `--dir <folder>`, `--desktop`, and `--remove-data` to also delete the user's data
  when uninstalling). Shortcuts and the "Installed apps" entry are made with PowerShell. To test without touching a
  real install: `GAMBITO_SETUP_NAME=GambitoTest` registers under another name; `--auto` starts installing at once;
  `GAMBITO_SETUP_PAGE=0..2` opens on that step (language, engines, folder); `GAMBITO_SHOT=file.png` with
  `GAMBITO_SHOT_AT=seconds` saves a picture of the window.
- **The Human** (`src/human.rs`, `assets/human.net`): a residual network (96 channels, 8 blocks, 1.42 M numbers in
  16-bit floats, 2.8 MB, inside the exe) that gives the odds that a person plays each move, from the position, the last
  move and the ratings. It was trained on 39 M positions of Lichess games (800 to 2800, blitz to classical, at least 30 s on
  the clock). Plain Rust, about 35 ms a position. On 102,801 positions it never saw it picks the person's move 48.7% of
  the time.
  - Playing (`Job::Human`): picking by the odds alone gives away too much, so the first engine (Stockfish) has a quick look
    (depth 6) at the moves people may well play (up to 8) and part of the mistakes is held back (`human::weights`), more
    at high ratings. It answers after 0.5 to 2.7 s, sooner when the move is obvious. On 4200 new positions
    (`like_people`) it gives away per move, in winning chances, against real people: 1000: 5.0 / 5.5, 1400: 4.8 / 5.1,
    1800: 3.9 / 4.6, 2200: 4.0 / 3.2. Above 2200 it is not tuned.
  - Suggestions (`Job::People`): the three likeliest moves with the network's own odds, rated like the moves of a game review
    (`App::classify`) at depth 14.
  - Tests that need the training folder or minutes: `same_as_torch`, `like_people`, `whole_games`.
- The engine opponent's Elo uses the engine's `UCI_Elo` when it has one; otherwise `Skill Level` or the search depth
  (estimates, may need tuning per engine).
- Suggestions: below the top of the strength slider the depth follows it (2 to 12) for short lines that are easy to
  follow. At the top (2600) there is no cap: `go infinite`, with the lines sent again at each finished depth, until
  the position changes, the suggestions are turned off or no board is on screen. Engines that offer them get half the CPU cores (`Threads`) and 64 MB of `Hash`.
- The explanations come from simple rules about the board (checks, captures, threats, discovered attacks, pieces
  saved); they don't detect pins or long-term plans.
- The "brilliant" rating is a heuristic (a good move that sacrifices material), not chess.com's.
- **Lichess** (`chesscom::fetch_lichess`): one request to the public `api/games/user/{name}` (NDJSON, 50 games, the
  PGN and Lichess's accuracy when the game was analysed there); "Load older games" asks again with `until`. Its games
  are mapped to the same list as chess.com's.
- **Games** (`src/games.rs`, side menu "Jogos", tab 6): 11 mini-games, each a state machine (`St`) driven by the clock
  and by clicks; positions come from the puzzle set, "Peça pendurada" has Stockfish play itself at Elo 1320 and ends a
  round when a capture wins a hanging piece (`hung_capture`). Best scores are kept in `progress.json` (`games`). egui can
  draw a frame twice, so a game acts on a frame's clicks and keys once (`Run::input`).
- The chess.com search sends one request at a time, 2 months the first time and 3 more for each "Load older games",
  to respect the API limits. Variants (Chess960, etc.) are skipped.
- Diagnostic mode (to check the interface without touching the screen): `GAMBITO_SHOT=file.png` saves a picture of
  the window and quits; `GAMBITO_PGN=file.pgn`, `GAMBITO_TAB=0..9` (0 Play, 1 Analyse, 2 Game review, 3 Puzzles,
  4 Learn, 5 Home, 6 Games, 7 Openings, 9 Settings), `GAMBITO_VIEW=n` (a state of that screen: a way in of Analyse, a puzzle, a lesson
  on the path, a section of Settings, a menu of the board), `GAMBITO_LESSON=n` (with `GAMBITO_PRACTICE=1` the practice starts) and `GAMBITO_SIZE=1280x820`
  choose what to show; `GAMBITO_PANEL=0..2` (Moves, Suggestions, Review) and `GAMBITO_HINT_ELO=1000..2600` set the
  board panel and the suggestions' strength; `GAMBITO_GAME=0..10` opens a mini-game, and with `GAMBITO_GAMEBOT=1` a
  test player answers right every 0.35 s and prints the score to stderr; `GAMBITO_CC="lichess:name"` (or `chesscom:name`) searches a user's games on start; `GAMBITO_MARKS="e2e4:0 d5:2"` draws
  right-button arrows and squares (the number is the colour: plain, Shift, Ctrl, Alt); `GAMBITO_MOVES="f3 e5 g4 Qh4"` plays those moves on the board (both sides);
  `GAMBITO_SOLVE=right|wrong|show` plays the puzzle by itself (right, with a mistake first, or showing the solution);
  `GAMBITO_OPENING=evans` opens an opening, `evans.a3` learns its line 3 (from 0), `evans.t3` practises it and `evans.j`
  plays it against the Human (with `GAMBITO_SOLVE=right|wrong` the line plays itself).
  To keep your own progress untouched, point `APPDATA` at a test folder.
  Windows opened with `GAMBITO_SHOT` or `GAMBITO_MOUSE` (any value) sit off the screen, don't take the focus and ignore
  the real mouse; use `GAMBITO_MOUSE=none` with `GAMBITO_PERF=1` to measure the idle CPU cleanly (it must be 0%).
- The puzzle rating is a simple Elo (K = 40 for the first 15 puzzles, then 20), not Lichess's Glicko.
- Promotion: a pawn reaching the last rank opens a column of four pieces over the square (`App::promo`); a click
  elsewhere cancels. Underpromotion puzzles are included. The mini-games still promote to a queen.
- **Screenshots** (`src/vision.rs`, `src/moves.rs`; read on a thread, see `App::load_image`): a board is found by its lines
  (seven evenly spaced, both ways) and by squares that take turns, whatever the colours; pieces are told by outline and
  split in two sides by brightness. A list of moves is read without OCR: at each point only the legal moves are laid over
  the words, the best lines are kept (beam search), then the letters of that very picture are learned and it is read
  again. The list must start at move 1. `GAMBITO_IMAGE=file.png` opens a picture on start; the ignored tests
  `boards_folder`, `moves_folder` and `pictures_folder` read whole folders.
- **Engines and performance**: each engine is its own process, started when it has something to do and closed after
  2 minutes idle. A Stockfish costs about 250 MB plus ~28 MB per thread and ~50 MB for a 64 MB hash, so the one that
  plays uses 1 thread and 16 MB (`Engine::new`), and the ones for suggestions and reviews use up to 4 threads and
  64 MB (`Engine::heavy`). All run at BELOW_NORMAL priority, so the interface always comes first. The suggestions'
  engine starts only when a board is on screen (`App::board_on_screen`), and its uncapped search pauses during a
  review.
  Nothing animates forever, so an idle window draws nothing (0% CPU). `GAMBITO_PERF=1` prints, every second, the
  frames, the time of our drawing code and who asked for each repaint (by file:line), plus the startup timings.
- **Screens**: `src/screens.rs` (the side menu, Home, the board with its panel, Analyse), `src/learn.rs` (the path, a
  lesson, the puzzle types and the puzzle panel), `src/openings.rs` (Openings: the list, an opening's lines, learning and reviewing them), `src/games.rs` and `src/settings.rs`. They share `panel_head`,
  `panel_parts`, `over_card` and `list_row`. The design they follow was approved as an HTML prototype first.
- **Openings**: `assets/openings.json` and `assets/i18n/en-openings.tsv` are made by the generator in `../aberturas`
  (`node lines.cjs <id>` finds the lines with Stockfish and the human-moves network; the words, in Portuguese and English,
  are in `words/*.cjs`; `node build.cjs` checks them and writes both files). A line is reviewed after 1, 3, 7, 14, 30
  and 60 days. The old gambit and defence lessons became openings: a finished one counts as a known line (`from_lessons`).
- **Start-up**: the openings and the puzzles are read on two threads while the window is being made; pictures
  (`src/art.rs`) are decoded the first time they are drawn.
- **Motion** (`src/motion.rs`): short (mostly under 300 ms) and ease-out; things that move across the screen glide with
  an ease-in-out (`glide`). On the board only what happened moves: the pieces, the red halo of a check and the king
  falling at mate, with no particles, shakes or flashes. The mascot makes one small gesture when its pose changes
  (`App::mascot`; the horse and the wizard each keep their own, or they would restart each other for ever) and then
  stays still. Confetti only for a win or a record. Settings -> Animations (default: Windows' "Show animations") turns it
  all to instant. Every frame costs a lot of CPU in this app, so nothing animates forever and a game picks its repaint
  rate by what moves (`Run::repaint_gap`).
- **Pieces in the games** slide like on the main board (`Slide`: the same length and curve, with the move's sound; a captured piece fades out underneath):
  Mate Sprint (my move and the reply), Hanging Piece, and Knight Route (the knight glides between hops). Pawn Recall's
  pawns pop in one after another, fade out when the time is up and pop back when found, inside a gold border round
  the lit window that glides to the next level's window. New positions in Who Gives Check? and Legal or Illegal?
  fade in. `GAMBITO_SLOWMO=10` makes pieces ten times slower on every board, to look at them frame by
  frame.
- **Art** (`assets/art/*.webp`): `g-*` the games, `l-*` the chapters, `s-*` the sections of Settings, `m-*` the horse and
  `p-*` the wizard (one picture per pose, with its effects in `*-fx`).
- **Looks** (`src/skin.rs`): boards (`BOARDS`: flat colours, or a 1280 x 1280 WebP of the whole board), piece sets
  (`SETS`) and the themes that bundle a board, a set and a sound pack (`THEMES`). `draw_board`, `draw_piece`,
  `draw_arrow` and the rest are shared by the main board and the mini-games, so a new look works everywhere.
  - The Gambito pieces are one drawing: `assets/pieces/gambito/*.svg` has `{O}`, `{S}`, `{A}`... where the colours go, and
    a material (`Mat`) fills them in. A new material is one line in `SETS`.
  - The piece textures are made at the exact size they are drawn (`fit_pieces`), so edges are sharp at any window size and
    screen scale; they are made again 0.15 s after a resize ends. Mipmaps keep them smooth where they are drawn small.
  - The textures come from `scripts/make-boards.py` and `scripts/make-theme-boards.py` (Python with numpy, scipy and Pillow; only to make them again).
  - `GAMBITO_LOOK="5 1 1"` (board, pieces, sounds) picks a look without touching `settings.json`.
- **The hand** (`App::press`, `App::release`, `Anim`): the board answers on the press, not on the release. The piece grows
  12% and casts a shadow, the square under it gets a ring, and it settles in 0.1 s when let go; where it can't go, it
  slides back. A piece that moves by itself slides for 0.15 to 0.23 s, longer the further it goes; king and rook castle
  together; a pawn becomes the new piece when it lands. At checkmate the king falls, and the result card waits 1.25 s for
  it. `GAMBITO_MOUSE="3.0:d:e2 3.3:m:e4 3.6:u:e4"` moves the mouse over the board by itself (d/u left button down/up, r/t
  right button down/up, m move, n / b right / left arrow key; `3.0:d:950,600` is a point of the window instead of a square), to check all this without touching the screen.
- **Arrows** (`skin::draw_arrow`): they start 0.36 of a square from the centre, so the piece stays clear, and are one mesh
  with its own soft edge (egui only smooths convex shapes), so a see-through colour is even all over. A knight's
  arrow is always L-shaped.
- **Sounds** (`src/sound.rs`): made in code when first played, in three packs (`PACKS`): struck wood as a few damped tones
  plus a short contact noise, and a wooden bar for results and answers. A dry move is heard for about 20 ms. One thread
  plays them through Windows' `waveOut`, up to five at a time, and closes the sound device after 8 quiet seconds (an open
  one can keep the computer awake); picking a piece up opens it, so the move is heard at once. Moves and captures change
  pitch slightly from one to the next.
- **Settings** kept in `settings.json` (`i18n::setting` / `i18n::save_setting`): language, opponent strength,
  suggestion strength, suggestions on/off, the opponent (`human`), whose suggestions (`people`) and of what rating (`people_elo`), sounds on/off, sound pack (`sounds`), `volume`, board (`theme`, an index into
  `BOARDS`), pieces (`pieces`), and the engine (`review_engine`, by name) and depth (`review_depth`) of the reviews.
- Games played against the engine (or both sides) are added to `%APPDATA%\Gambito\games.pgn` when they end or when
  the player resigns, and listed on the Analyse page.
- **Reviews** (`engine::Reviewer`): several engine processes with one thread each share the positions of the game, which
  is several times faster over a whole game than one process with many threads. Each position gets a quick look
  first (depth 14, two lines), so a review shows within seconds, and then a deep one with a single line, with a time
  limit per position; the review on screen gets more exact as those arrive and is only saved at the end. The depths are `engine::LEVELS` (12, 16,
  20, 24). The evaluations are kept in `%APPDATA%\Gambito\reviews\<hash of the game>.txt`, so a game seen before opens
  at once; "Review again" does it with the engine and depth chosen now. A move that isn't the one played opens a line of its
  own (`App::branch`) with the game kept aside, and stepping back to where it began returns to it (`App::back_to_main`).
- The report adds an estimated rating per side
  (`est_elo`, a fixed curve on the accuracy), accuracy per phase (`phase_of`: the first 10 moves, then little
  material = endgame) and the move where the winning chances dropped the most.
- To ship another engine: a line in `engine::known()` (`src/engine.rs`) with its address, SHA-256 and size, and the
  same in `scripts/fetch-engines.ps1`.
- Coming from the old "Xadrez" version, added engines and learned pieces move to Gambito's folder by themselves.
- **Translations**: the text in the code is Portuguese and goes through `tl("…")` (or `tr!("… {} …", value)` when it
  has values, in `src/i18n.rs`). Each other language is a file `assets/i18n/<code>.tsv`, one line per text:
  `portuguese<TAB>translation`, with `\n` for a new line and `{}` for each value. A text without a translation shows
  in Portuguese. To add a language: a new `.tsv`, a line in `LANGS` and another in `table()` in `src/i18n.rs`.
  `cargo test --release i18n` fails if a translation is missing; with `I18N_MISSING=file.tsv` it writes the missing
  texts to that file, ready to translate.

## Automatic updates

- The app looks for new versions in the **GitHub Releases** of the repository set in `repository` in `Cargo.toml`
  (`https://github.com/<user>/<repo>`). With that field empty, it never checks.
- Once a day, in the background (`src/update.rs`): it asks the public `releases/latest` API, compares the tag
  (`v1.0.1`) with the version in `Cargo.toml` and, if it is newer, shows the **Update** button in the menu. It can be
  turned off in Settings → Updates.
- **Update** downloads the release's `Gambito-Setup.exe`, checks it against the same release's `SHA256SUMS.txt` and
  runs it with `--silent --update --dir <folder>`: it waits for the app to close, replaces `Gambito.exe`, keeps the
  engines that were there (only downloading again those whose SHA-256 doesn't match) and opens the app again.
- **To publish a version**: change `version` in `Cargo.toml`, commit, and push a tag `vX.Y.Z`. The `release.yml`
  workflow builds, tests and publishes `Gambito-Setup.exe` + `SHA256SUMS.txt` (without `SHA256SUMS.txt` the app won't
  update).
- Local testing: `GAMBITO_UPDATE_API=<url>` makes the app ask that address instead of GitHub (same JSON as the API)
  and skips the once-a-day limit. The state is kept in `%APPDATA%\Gambito\update.json`.
