---
name: run-termantula
description: Build, run, and drive Termantula, the terminal web browser. Use when asked to run or start the viewer, open a page in it, take a screenshot of it, press keys in it, check it in a real terminal (kitty, for images), dump a page as text or layout, or run the tests and checks.
---

Termantula is a terminal web browser (a ratatui TUI) with headless
`--dump` modes. Agents drive the viewer with
`.claude/skills/run-termantula/driver.sh`, which runs it in tmux, sends
keys, reads the screen as text and takes PNG screenshots of it. For most
engine changes the headless dumps are enough (see *Direct invocation*).

All paths are relative to the repository root. Run everything from there.

## Prerequisites

`cargo` (stable, plus the `1.90` toolchain for the MSRV check), `tmux`,
`python3`, and `node` with Playwright and its Chromium. All were already in
the cloud container; nothing had to be installed.

For the real-terminal path (*Run in kitty*): `kitty`, Mesa's software
OpenGL, `Xvfb` and ImageMagick's `import`. The cloud environment's setup
script installs the first three when a fresh container starts; if `kitty`
is missing, run
`apt-get update && apt-get install -y kitty libgl1-mesa-dri xvfb`.

## Build

```bash
cargo build
```

The driver runs `./target/debug/termantula`, so build before `start`.

## Run (agent path)

```bash
D=.claude/skills/run-termantula
OUT=${TMPDIR:-/tmp}
$D/driver.sh start 'https://en.wikipedia.org/wiki/Rust_(programming_language)' 100 36
$D/driver.sh page-to "Rust is a"      # Space until the article's first sentence
$D/driver.sh keys Tab                  # select the first link on screen
$D/driver.sh text | tail -1            # the status bar now shows that link's address
$D/driver.sh shot $OUT/article.png     # then look at the PNG with Read
$D/driver.sh stop
```

| command | what it does |
|---|---|
| `start <url-or-file> [columns] [rows] [flags...]` | Opens the viewer in a `columns`×`rows` pane (default 100×36) and waits until the page is on screen (the status bar ends with `Top`, `Bot`, `All` or a percentage). Extra flags go to termantula, e.g. `--light-background`. If termantula exits, prints its error and fails at once. |
| `keys <keys...>` | tmux key names: `j`, `k`, `Space`, `b`, `G`, `Home`, `End`, `Tab`, `BTab` (Shift-Tab), `Enter`, `BSpace` or `H` (back), `L` (forward), `q`. |
| `wait <text> [seconds]` | Waits until `text` is on screen (default 30 s). Use after `Enter` on a link to another page. |
| `page-to <text> [max]` | Presses Space until `text` is on screen (default up to 100 pages). |
| `text` | The screen as plain text. The last row is the status bar: a message, the selected link's address, or the page's, then `Top`/`Bot`/`All`/`NN%`. |
| `shot <out.png> [light]` | The screen with its colours as a PNG (2× scale). Add `light` if you started with `--light-background`. |
| `stop` | Quits and closes the tmux session. |

Viewer keys: `o`/`O` open the URL bar (empty, or with the address), `j`/`k` or arrows scroll, `Space`/`b` page, `Home`/`End`/`G`,
`/` finds text (`keys /`, then `keys -l "text"` and `keys Enter`), `n`/`N` next/previous match, `f`/`F` show link hints (then `keys s` etc. types a label), `Tab`/`Shift-Tab` select links, `Enter` follows, `T` follows in a new tab, `H`/`Backspace` goes back, `L` forward,
`t` opens the URL bar for a new tab, `gt`/`gT` switch tabs (send `keys g t`), `x` closes one,
`q`/`Esc`/`Ctrl-C` quit.

## Run in kitty (a real terminal, for images)

The tmux driver's screenshots are redrawn from text cells, so they can't
show what only a real terminal draws, such as images sent with the kitty
graphics protocol. `kitty.sh` runs the viewer in a real kitty, on a virtual
X display (Xvfb, with software OpenGL; there is no GPU), drives it with
kitty's remote control, and takes real screenshots.

```bash
K=.claude/skills/run-termantula/kitty.sh
OUT=${TMPDIR:-/tmp}
$K start tests/pages/flex.html 1000 600   # window size in pixels
$K keys tab                                 # named keys: tab, shift+tab, enter, escape...
$K type o; $K type "tests/pages/basic.html"; $K keys enter
$K type G                                   # letters, capitals above all, with `type`
$K wait "Termantula test page"
$K text | tail -1                           # the screen as text, as with driver.sh
$K shot $OUT/kitty.png                      # then look at the PNG with Read
$K stop
```

| command | what it does |
|---|---|
| `start <url-or-file> [width] [height] [flags...]` | Starts Xvfb and kitty (default 1000×600 pixels) running the debug build, and waits until the page is on screen. Extra flags go to termantula. Replaces any kitty it started before. |
| `keys <keys...>` | Named keys, in kitty's names: `tab`, `shift+tab`, `enter`, `escape`, `space`, `up`, `page_down`, `ctrl+c`... |
| `type <text>` | Types characters: viewer keys such as `j`, `G` or `gg`, and text for the URL bar. |
| `wait <text> [seconds]` | Waits until `text` is on screen (default 30 s). |
| `text` | The screen as plain text. |
| `shot <out.png>` | A screenshot of the window: what kitty actually drew, images included. |
| `stop` | Closes kitty and the display. |

It runs the debug build; to time or compare a release build, build it
(`cargo build --release`) and set `TERMANTULA_BIN=./target/release/termantula`
before `start`.

Use it for what text can't check: images, colours and how a page looks.
Positions and text are better checked with `--dump` and the tests, which
are exact and fast. kitty here is Ubuntu's (0.32), older than current
releases, and draws slowly in software, so wait for the screen rather than
sleeping a fixed time. Sixel can be checked the same way in `xterm`, which
is also installed.

## Direct invocation (headless)

These need no terminal and show exactly what the engine produced:

```bash
./target/debug/termantula --dump tests/pages/basic.html --width 60   # text + References
./target/debug/termantula --dump-layout tests/pages/styled.html      # box tree in CSS px
./target/debug/termantula --dump-styles tests/pages/styled.html      # computed styles
./target/debug/termantula --dump-dom tests/pages/styled.html         # parsed DOM
```

## Run (human path)

```bash
cargo run -- https://example.com   # full-screen viewer; q quits
```

## Test

Every push needs all six, each checked on its own:

```bash
cargo build
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo +1.90 check --workspace --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

Page snapshots are in `tests/pages/snapshots`. After an intended change:
`INSTA_UPDATE=always cargo test --test pages`, then review `git diff`.

## Gotchas

- **Piped output is a dump, not the viewer.** termantula opens the viewer
  only when stdout is a terminal, so `termantula <page> | head` prints the
  `--dump` text. To see the viewer you need the tmux driver.
- **Send `Escape` on its own.** `keys Escape H` arrives as one write, which
  the terminal library reads as Alt-H, so Esc seems to do nothing. Use
  `keys Escape`, then `keys H`.
- **Type text with `keys -l`.** In the URL bar (`o`), `keys -l "example.com"`
  sends the text literally; without `-l`, tmux may read words as key names.
- **`--width` only affects dumps.** The viewer lays out at the pane's width:
  choose it with `start`'s `columns`.
- **Screenshots are re-drawn, not photographed.** `shot` captures tmux's
  cells and colour codes and draws them as HTML in Chromium. Characters and
  colours are exact; the font (DejaVu Sans Mono) and terminal background
  (`#181818`, close to the `rgb(24,24,24)` the viewer assumes) are the
  converter's. Without `light`, a `--light-background` screen comes out as
  dark text on dark.
- **Real pages start with their navigation.** Flexbox and `visibility`
  now hide most of it (Wikipedia's menus and language list are closed),
  but there are still a few lines of header before the article. Use
  `page-to` with text from the article, not the title (the title is near
  the top too).
- **The fixtures' links are for https.** `tests/pages/*.html` use links
  like `href="/"`, meant for the `https://example.com/pages/` base the
  snapshot tests use. Opened as a file, following one tries `file:///` and
  the status bar says `could not read /: Is a directory`.
- **Long addresses are cut in the status bar.** The key help on the right
  is drawn over them, so check a selected link's address with a wide pane
  or in the `--dump` References list.

## Troubleshooting

- **A wall of backtrace instead of an error when termantula fails.** The
  container sets `RUST_BACKTRACE=1`, which makes `anyhow` attach one to
  every error. The driver sets `RUST_LIB_BACKTRACE=0` (panics still get
  theirs); do the same when running termantula by hand.
- **`driver: termantula exited` right after `start`.** The page could not
  be loaded; the lines above it are termantula's error, e.g.
  `could not read /no/such/page.html`.
- **`Error: Cannot find module 'playwright'` from `shot`.** Seen in a shell
  without the session's environment, which sets `NODE_PATH` and
  `PLAYWRIGHT_BROWSERS_PATH`. The driver now falls back to `npm root -g`
  and `/opt/pw-browsers`; if it still fails, check that
  `ls "$(npm root -g)"` lists `playwright`.
- **`no server running on /tmp/tmux-0/default` after `stop`.** That is
  what `stop` leaves behind: the session is closed.
- **`kitty.sh keys shift+g` doesn't do what `G` does.** kitty sends a
  key with Shift held, not the character `G` the viewer matches. Send
  letters with `type` (`type G`); keep `keys` for named keys.
- **`kitty.sh: kitty exited` after `start`.** Look in
  `${TMPDIR:-/tmp}/termantula-kitty.log`. kitty needs OpenGL 3.3, which
  Mesa's software renderer provides only with `LIBGL_ALWAYS_SOFTWARE=1`
  (the script sets it) and `libgl1-mesa-dri` installed.
- **`pgrep -f kitty` still finds something after `kitty.sh stop`.** Check
  it isn't your own shell: `pgrep -f` matches a command line that contains
  the pattern, including the one running `pgrep`.
