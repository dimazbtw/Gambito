# Gambito

**Chess training and analysis for Windows.** Solve puzzles at your level, learn tactics, mates and endgames with short
lessons, play human-like opponents or engines at any strength, and see where your games were won or lost, move by move.

> Gambito is a study tool. Using an engine during a game you are playing (online, rated, tournaments) breaks the
> rules of every chess site. Imported games are finished games only.

## Features

- **Play a human-like opponent** (early access) from 1000 to 2200 (Lichess scale): Gambito's own small network, trained on millions of
  positions from people's games, so it picks the moves, and makes the mistakes, that people of that rating do. It is new and still being tuned.
- **Or play an engine** from Elo 1000 to 2600, or both sides yourself.
- **Suggestions** explained in plain words: the engine's 3 best moves, or the 3 that people of a rating play most, with
  how many play each one and which of them are mistakes.
- **Game review** after every game: accuracy, a chart of the evaluation with the big moments marked, each move rated
  from brilliant to blunder, an estimated rating for the game, accuracy in the opening, middlegame and endgame, and a
  short summary of where the game turned. You choose the engine that reviews and how deep it looks; reviewed games are
  kept and open at once the next time. Try other moves at any point: step back and you are in the game again.
- **Puzzles**: about 10,000 puzzles picked around your rating: one new each day, a random mix, or by type (mates,
  winning material, phases of the game), with hints and the solution explained.
- **Openings**: 41 gambits and defences (Evans, Fried Liver, Stafford, Najdorf, Caro-Kann, King's Indian...), each
  as the lines you will really meet, with the share of games that reach them. Learn a line move by move, then practise
  it from memory; known lines come back for review after 1, 3, 7, 14, 30 and 60 days.
- **Lessons**: 17 short lessons on a path: tactics, mates, endgames and opening principles, each with examples and practice.
- **Games**: 11 short games for board vision and memory: recall the pawns, follow a knight's route, play blindfold,
  spot the check, a mate sprint, spot what changed, legal or illegal, a hanging-piece cash-out, safe squares, colour
  queens and pairs.
- **Import games** from your chess.com or Lichess profile, from any PGN, or from a **screenshot** of a board or of a move list (just press `Ctrl+V`).
- **7 engines** to choose from (Stockfish, Berserk, Obsidian, Koivisto, Alexandria, Caissa, Viridithas), plus any UCI engine.
- **Feels like a real board**: pieces you pick up and put down, three kinds of wooden sounds with a volume, twelve boards
  (walnut, marble, ice and lava among them) and four piece sets to mix as you like, promotion to any piece, drawing arrows and
  squares with the right mouse button, and short, smooth animations you can turn off (they also follow Windows' own
  setting).
- **English and Portuguese**, light on your PC, and it updates itself.

## Install

Download **`Gambito-Setup.exe`** from [Releases](../../releases) and run it. It installs for your user only (no
administrator rights) and lets you pick the language, the engines and the folder. Engines are downloaded from their
official pages and checked before they are installed. Uninstall from Windows "Installed apps".

## Privacy

No account and no tracking. Gambito works offline, except for:
- downloading the engines during installation;
- looking up your chess.com or Lichess games, only when you search (just the username is sent);
- checking GitHub for a new version once a day (can be turned off in Settings).

Your progress stays on your PC.

## Building from source

See [DEVELOPMENT.md](DEVELOPMENT.md).

## License

[GPL-3.0](LICENSE). Credits for the engines, pieces, openings, puzzles and libraries are in [THIRD_PARTY.md](THIRD_PARTY.md).
Not affiliated with chess.com or Lichess.
