# tomes: read books made with Quarto in your terminal

```console
$ uvx tomes https://r4ds.hadley.nz/
```

`tomes` reads books and websites made with [Quarto](https://quarto.org) in
your terminal: from the web, or from a directory with Quarto's output. Without
a book, it opens the one you read last, or a list of free books to pick from
(R for Data Science, Python for Data Analysis, R Packages, ggplot2, …).
Install it with `uv tool install tomes` (or `pipx install tomes`).

For readers of *Data Science at the Command Line* there's
[`dsatcl`](dsatcl/): the same reader with that book built in, so
`uvx dsatcl` opens it right away, also offline.

## What it does

- **Colors as on the website.** Code keeps its syntax colors, and the output
  of terminal sessions (made with quarto-term) keeps its colors. By default it
  uses your terminal's palette; `Space c` switches to the book's palette, and
  `Space l` switches between its light and dark colors. Code blocks have a
  background, or also a rounded border (`Space k`).
- **Other books.** `Space o` lists the free books and the ones you've read;
  type a URL or a path to open any other one. Every book remembers where you
  were.
- **Copy code.** `yc` copies the commands of the block at the cursor (without
  prompts and ➊ markers), `Y` shows labels for every block on screen. Click
  `⧉ copy` with the mouse.
- **Follow along.** `s` sends the commands to another tmux pane, or to a
  terminal inside the reader (`Space t`). `S` also runs them.
- **Outline.** `Space e` shows the chapters and the sections of the current
  chapter, and follows you as you read.
- **Search.** `/` searches the page; `Ctrl-p` searches the whole book and
  jumps to the exact line. Prefixes narrow it down: `#` headings, `$` commands,
  `!` figures, `^` footnotes.
- **Links, cross-references, and footnotes.** `Enter` follows a link, `f`
  shows labels for every link on screen, `K` shows a footnote or reference in a
  popup, `Ctrl-o` goes back.
- **Images** with the Kitty, iTerm2, or Sixel protocol, or with colored
  blocks in any other terminal. `Enter` on a figure shows it full screen.
- **Tables** that fit the width, and scroll sideways when they don't.
- **Folding.** `za` folds a section, a callout, or long output.
- **Vim keys**, and the mouse when you want it (`Space m` turns it off).
  Press `?` for all keys.

## On the command line

```console
$ tomes ./_book                     # read a Quarto book on your computer
$ tomes https://r4ds.hadley.nz/     # read one on the web
$ tomes -b ./_book toc              # the outline
$ tomes -b ./_book cat 3 | less -R  # print chapter 3
$ tomes -b ./_book commands 3       # every command of chapter 3
$ tomes -b ./_book search join      # search the book
```

Books made with bookdown (instead of Quarto) aren't supported yet.

## Configuration

`tomes config --init` writes an example to `~/.config/tomes/config.toml`.
Where you were, your bookmarks, and your choices (colors, light or dark, the
mouse) are saved in `~/.local/state/tomes/state.json`. (`dsatcl` uses
`~/.config/dsatcl` and `~/.local/state/dsatcl`.)

## Development

This directory is a Cargo workspace: the `tomes` crate (the reader, as a
library and the `tomes` binary) and the `dsatcl` crate in `dsatcl/`, which
turns on the `book` feature and calls the same code with its own name and
defaults (`Profile::DSATCL` in `src/cli.rs`).

| File | What |
|---|---|
| `quarto.rs` | Quarto's HTML (and quarto-term's) → the document model |
| `model.rs` | The document model |
| `layout.rs` | Wraps a page to a width: lines, links, folds, tables |
| `theme.rs` | Terminal and book colors, light and dark |
| `app.rs` | State, keys, navigation, actions |
| `ui.rs` | Drawing |
| `search.rs` | Searching the whole book |
| `images.rs` | Image protocols (via ratatui-image) |
| `termpane.rs` | The embedded terminal and tmux |
| `book.rs`, `source.rs` | Where a book comes from: built in, a directory, a URL |
| `library.rs` | The list of free books |
| `cli.rs` | The command line, for both `tomes` and `dsatcl` |

```console
$ cargo run --release -p tomes -- https://r4ds.hadley.nz/
$ cargo run --release -p dsatcl -- -c 5
$ cargo test
$ uvx maturin build --release                          # the tomes wheel
$ uvx maturin build --release -m dsatcl/Cargo.toml     # the dsatcl wheel
```

Build the two one at a time (`-p tomes` or `-p dsatcl`, as above): in one
cargo command, cargo merges their features and `tomes` gets the book too.

With the `book` feature, `build.rs` builds `../book/2.5e/_book` into the
binary: the pages (compressed) and the images they show (at most 1200 pixels
wide). Without the book there, for example when built from an sdist, `dsatcl`
reads the book from https://dsatcl.jeroenjanssens.com.

Releases: push a tag `reader-vX.Y.Z` and `.github/workflows/reader-release.yml`
builds both programs for every platform, makes a GitHub release with the
binaries, and publishes both wheels to PyPI.

The code is MIT licensed.
