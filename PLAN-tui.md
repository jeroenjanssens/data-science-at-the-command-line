# Plan: read the book in the terminal (TUI)

Status: **released** (2026-12-02), see §9.

- **The reader:** **tomes** (https://github.com/jeroenjanssens/tomes,
  https://tomes.jeroenjanssens.com) reads any Quarto book.
- **This repository:** keeps **dsatcl** (`dsatcl/`), which is tomes with this
  book built in.
- **The book:** has an appendix, "Reading This Book in the Terminal".

What was done in the first round, and what isn't done:

- **Done**:
  - parsing Quarto and quarto-term HTML (this book plus a fixture book with
    tables, tabsets, collapsed callouts, SVG, and math)
  - layout with tables, folding (sections, callouts, long output), the three
    color modes with light/dark
  - Vim keys with counts, a `less` preset, and your own bindings
  - the mouse: wheel, clicks, ⧉ copy and ▶ send buttons, drag to select and
    to resize
  - the outline with scroll spy and ✓ for chapters you've read
  - search: in the page, and the whole book with prefixes
  - links (OSC 8 and labels), cross-references, footnotes, peek, the jump
    list, marks, bookmarks
  - images: Kitty, iTerm2, and Sixel via ratatui-image, and half blocks in
    tmux without passthrough
  - copying: system clipboard, tmux buffer, OSC 52
  - follow along: tmux panes, and an embedded terminal with Docker or a local
    shell
  - `cat`, `toc`, `search`, `commands`, `tool`, `data`, `docker`, `config`,
    `open`, `--book`, `--online`
  - saved state, `config.toml`
  - a maturin wheel (tested with `uvx`)
  - CI: `reader.yml` for tests, `reader-release.yml` for wheels, binaries, a
    GitHub release, and PyPI
  - the Dockerfile change in `datasciencetoolbox`, which needs the first
    release
- **Not done (yet)**:
  - math beyond showing the TeX source
  - tabsets shown one after another instead of switching tabs
  - footnotes as side notes in the margin
  - exporting bookmarks
  - Homebrew, npm, and other channels
  - Windows: not tried yet (CI builds and tests it once this is pushed)
  - Kitty, iTerm2, and Sixel images have only been tried through the code
    paths, not seen in those terminals

## 0. Decisions (2026-12-02)

1. **Rust + ratatui + crossterm** (option E).
2. **Colors**: the terminal's palette by default. One key switches to the book's
   palette, and the book's palette has a **light/dark toggle** (§4.2).
3. **One binary**, `dsatcl`, which also opens other Quarto books
   (`dsatcl open path/to/_book`). **Tables are required** (Tier 1). Math waits.
4. **Same repository**: `reader/` in this repo (§6).
5. **Follow-along is in scope**, kept simple: a single "send" key with three
   targets (embedded terminal, tmux pane, clipboard), chosen automatically
   (§4.13).
6. **The binary goes in the Docker image** too (§4.13, §6).
7. **Keyboard first, but the mouse works too**: everything can be done without a
   mouse, and the mouse can do the common things (§4.14).
8. Priority: easy to use. Sensible defaults, no setup required. Every feature
   beyond reading is one key away and is explained in the `?` help overlay.

Goal: a fast, keyboard-driven terminal reader for *Data Science at the Command
Line*. It reads the Quarto HTML in `book/2.5e/_book`, so the colors that
quarto-term produces carry over. Install it with `uvx dsatcl` (PyPI) and a few
other channels. If it's cheap, it also reads any Quarto book.

## 1. What the HTML gives us (checked 2026-12-02)

| What | Facts | What it means for the reader |
|---|---|---|
| Size | 17 pages, 1.9 MB HTML; 38 PNGs, 6.4 MB | We can parse it all at startup or embed it in the binary |
| Terminal blocks | ~450 `<pre class="term-output"><code>` blocks. A command line starts with `<span class="term-prompt" data-prompt="$ ">`, a continuation line with `data-prompt="> "`, and output lines are `<span class="term-output">` | Commands and output are marked up separately, so **copy commands** works without guessing |
| Colors | Inline `style="color:var(--term-N)"` (ANSI index 0–15), `#rrggbb` that are all xterm-256 colors (e.g. `#5f87af`), `font-weight:bold`, `text-decoration:underline`, reverse video via `var(--term-bg)`/`var(--term-fg)` | We map these straight to terminal colors. We don't need a syntax highlighter |
| Palettes | Each page sets `--term-0..15`, `--term-fg`, `--term-bg` twice (catppuccin-frappe for light mode, catppuccin-latte for dark mode) | Choice: use the **reader's own terminal palette** (ANSI index N → color N) or the book's palette in truecolor |
| Callouts in code | `<span class="term-callout">➊</span>` plus a `div.term-callout-list` after the block | Strip them when copying; maybe highlight them together with the list item |
| Pandoc code | Just 1 `div.sourceCode` block | Other Quarto books have many (classes `kw`, `st`, `co`, …) and need a theme mapping |
| Footnotes | 116 `a.footnote-ref` → `section.footnotes li#fnN` with back-links. The citations (Chicago full-note) are footnotes too | Popups, and maybe side notes |
| Cross-references | 34 `a.quarto-xref` (`#fig-…`); chapter links `./chapter-2-getting-started.html#…` | One link resolver for within a page and across pages |
| Figures | 37 `figure.quarto-float-fig` with `img` + `figcaption`, `style="width:90%"` | Show images inline, with a fallback |
| Other blocks | 28 callouts (note/tip/warning), 6 blockquotes, 3 `dl`, `ol`/`ul`, `h1`–`h4` with `data-number` | A small set of block types; no tables or math in *this* book |
| Outline | The sidebar `nav#quarto-sidebar` (chapters) + `section.levelN` per page | Build the outline from these |
| Search | `search.json`: 208 entries, one per section (`href`, `title`, `section`, `text`, `crumbs`) | Good enough for a first version; our own index can jump to the exact line |

quarto-term is your own Rust project (`avt`, `portable-pty`, `regex`). Its
`themes/*.css` and color handling can be reused.

## 2. Build or reuse? The options

### A. Existing terminal browsers (w3m, lynx, browsh, Carbonyl)

- w3m/lynx: start fast and have vi-like keys, but drop the inline CSS colors.
  No outline sidebar, no fuzzy search, no copy-command feature. Images in w3m
  only work on some terminals.
- Carbonyl/browsh: run a real browser engine (Chromium or Firefox), so CSS
  colors show. Starting takes seconds, downloads are 100+ MB, they're
  mouse-first and render text as blocks of pixels.
- **Verdict:** a baseline to compare against, not a candidate.

### B. Convert to another format and use an existing reader

- EPUB (Quarto can render it) → `epy`, `bk`, `baca`. Markdown → `glow`, `mdcat`.
- These lose the quarto-term colors (Quarto's EPUB doesn't run the HTML-only
  filter, and Markdown has no colors). Each one lacks several required features
  (copy commands, fuzzy search across the book, images, cross-references).
- **Verdict:** no.

### C. Python + Textual (8.2)

- Pros: the most built-in widgets (Markdown, Tree, a command palette with fuzzy
  search, `textual-image`). PyPI is the natural channel. Can't beat it for
  prototyping speed.
- Cons: starts in about 0.3–1 s, and you said Rust or Go. Scrolling long
  documents is fine, but not as fast as a compiled renderer.
- **Verdict:** only as a 1-day prototype to try the UX, if wanted.

### D. Go + Bubble Tea v2 (2.2.0, Nov 2026) + Lip Gloss + Bubbles

- Pros: mature and polished (Glow, gum, soft-serve). The `viewport` component
  is a scrollable view ready to use. Lip Gloss handles layout and styling. Fast
  startup, simple cross-compilation, static binaries.
- Cons:
  - The Elm architecture re-renders strings, so for long styled documents you
    still write your own line cache.
  - Image support depends on smaller libraries; nothing as complete as
    ratatui-image.
  - PyPI: possible with `go-to-wheel` (it's on PyPI) or a custom
    hatch/setuptools hook, but less proven than maturin.
  - No code shared with quarto-term.
- **Verdict:** a good runner-up.

### E. Rust + ratatui (0.30) + crossterm (0.29): **recommended**

- **Rendering:** immediate-mode UI that diffs a cell buffer and writes only the
  changed cells. With a pre-wrapped line cache, scrolling costs about
  O(screen size) per frame. Startup takes a few ms.
- **Images:** `ratatui-image` (11.1, Oct 2026) detects the protocol (Kitty,
  iTerm2, Sixel) and falls back to Unicode half-blocks. It also resizes and
  crops images.
- **Fuzzy search:** `nucleo` (the matcher used by Helix) is fast and does
  Unicode-aware fuzzy matching.
- **HTML:** `html5ever`/`scraper` (0.29) parse it robustly. `html2text` (0.17)
  is an option for a quick start.
- **Other crates:**
  - `arboard` (clipboard)
  - `open` (browser)
  - `resvg` (SVG)
  - `image` (PNG/JPEG/GIF/WebP)
  - `rust-embed` (embed the book in the binary)
  - `terminal-colorsaurus` (detect a light or dark background)
- **Distribution:** maturin `bindings = "bin"` builds a binary-only wheel per
  platform, like ruff and uv do. You already use maturin (polars-umap). For
  everything else, `dist` (cargo-dist) builds GitHub release binaries, a shell
  and PowerShell installer, a Homebrew formula and an npm package.
- **Reuse:** same language as quarto-term (themes, ANSI handling, and `avt` +
  `portable-pty` for the embedded terminal in §4).
- **Verdict:** best fit for the requirements.

### F. Write the TUI layer from scratch (crossterm only, no ratatui)

- Gives full control over output, e.g. hand-made OSC 8 hyperlinks and
  scroll-region tricks. But you'd rebuild layout, popups, lists, the input box
  and the buffer diffing.
- **Verdict:** no. Use ratatui for the frame, the sidebar, popups, the picker
  and the status line. Write our **own document widget**; that's where the
  value is anyway. Section 5 covers ratatui's one weak spot, OSC 8.

### Rust vs Go at a glance

| | Rust + ratatui | Go + Bubble Tea v2 |
|---|---|---|
| Startup | ~5 ms | ~10 ms |
| Scrolling long styled text | Excellent (cell diffing, own line cache) | Good (needs own line cache) |
| Images (Kitty/iTerm2/Sixel/fallback) | `ratatui-image`, mature | Smaller libraries, more own work |
| Fuzzy matching | `nucleo` | `sahilm/fuzzy` and similar |
| HTML parsing | `html5ever` (Servo) | `x/net/html` (also fine) |
| PyPI wheels | maturin `bin` (well proven) | `go-to-wheel` / custom hook |
| Fits your stack | quarto-term, polars-umap | — |
| Build times | Slower | Fast |

## 3. Architecture (for option E)

```
            ┌──────────── sources ─────────────┐
            │ embedded _book │ dir │ URL(+cache)│
            └───────┬──────────────────────────┘
                    ▼
  html5ever ──► Quarto adapter ──► Document model (blocks/inlines + ids)
  (per page)    (sidebar, sections,     │
                 term-output, xrefs,    ├──► Search index (sections, paragraphs,
                 footnotes, figures)    │     commands, tools, figures)
                                        ▼
                         Layout (width, theme, folds) ──► Line cache
                                        ▼
                         Viewport widget + sidebar + popups + status (ratatui)
```

1. **Sources.** (a) `dsatcl` comes with `_book` embedded via `rust-embed`
   (about 3 MB compressed; leave out `site_libs`). (b) `qread path/to/_book`
   for any Quarto book. (c) `qread https://…` downloads and caches pages, so
   readers can get updates without a new release.
2. **Quarto adapter.** Turns Quarto's HTML into a small, semantic document
   model. Block types:
   - `Heading{level, number, id}`
   - `Para`
   - `List`
   - `DefList`
   - `Quote`
   - `Callout{kind, title, collapsed}`
   - `TermBlock{lines: [Prompt|Continuation|Output], callouts}`
   - `Code{lang, spans}`
   - `Figure{src, caption, id, width}`
   - `Table`
   - `Math`
   - `Footnotes`
   - `Raw` (unsupported, with a link to the browser)

   Inline types: `Text{style}`, `Link{target}`, `FootnoteRef`, `Xref`, `Code`.
   Everything that knows about Quarto lives here. Version quirks can then be
   handled in one place, and a "generic HTML" or Pandoc-JSON adapter can be
   added later.
3. **Layout.** Wraps the model to the current width (with a max reading width,
   e.g. 80 columns, centered). The result is a vector of styled lines. Each line
   points back to the block it came from (for search hits, yanking, folding and
   links). Code blocks don't wrap; they get horizontal scrolling or a `…`
   marker. Layout runs again only on resize, theme change or fold change.
4. **Viewport.** Draws `lines[top..top+h]`. Cost per frame doesn't depend on
   chapter length.
5. **Speed.** All pages take ~2 MB to parse, probably 20–50 ms. Parse the
   current page right away and the rest on a background thread, which also
   builds the search index. If needed, parse the embedded book at build time
   (`build.rs` → `rkyv`/`bincode`) so it loads with no parsing at all.
6. **State.** `$XDG_STATE_HOME/dsatcl/` stores the last position per book,
   bookmarks, the jump list and search history. Configuration goes in
   `$XDG_CONFIG_HOME/dsatcl/config.toml` (keys, theme, width, image protocol).

## 4. Features in detail

### 4.1 Fast startup and smooth scrolling

- Show the first frame after reading only the current page (target: under 30 ms
  on a laptop). Reopen at the last position.
- Smooth scrolling in a cell-based terminal means no flicker, no tearing and no
  input lag:
  - Draw only the cells that changed (ratatui does this).
  - Wrap every frame in synchronized output (DEC mode 2026: Kitty, Ghostty,
    WezTerm, iTerm2, foot, Windows Terminal, tmux 3.4+).
  - Combine repeated key presses: when keys arrive faster than frames, draw only
    the last state.
- Optional animated half-page and page scrolling, like neoscroll.nvim: move a
  few lines per frame for ~100 ms. Off by default. Set
  `scroll.animate = true` to turn it on.
- Mouse wheel scrolling, which can be turned off. Mouse capture blocks the
  terminal's own text selection, so a key toggles it.

### 4.2 Colors (the reason to use HTML)

- There are **three color modes**. `<Space>c` (or `:colors`) cycles through
  them. The choice is saved, and `--colors` or `colors = …` in the config
  overrides it:
  1. `terminal` (the default):
     - `var(--term-N)` → ANSI color N, and the terminal's own background.
       Blocks follow the reader's theme.
     - Prose uses only the default foreground, bold/italic and a few ANSI
       colors. Even a poor palette looks reasonable.
  2. `book-light`: the book's light palette in truecolor (catppuccin-latte for
     terminal blocks, as on the website in dark mode). We paint the whole
     window's background, so it doesn't depend on the terminal.
  3. `book-dark`: the same with catppuccin-frappe on a dark background.

  `<Space>l` switches between light and dark (in `terminal` mode it only
  changes the colors of prose and the interface). Both palettes come from the
  page's own CSS variables, so another quarto-term colorscheme carries over too.
  Fallback palettes are built from quarto-term's `themes/*.css`.
- The **first light/dark choice** comes from detecting the terminal's
  background (below). Without truecolor (`COLORTERM`), book colors fall back to
  the nearest 256 color.
- `#rrggbb` values that are in the xterm-256 palette → 256-color indices
  (exact). Other values → truecolor, or the nearest 256 color when truecolor
  isn't supported (`COLORTERM`).
- Detect a light or dark background (OSC 11 via `terminal-colorsaurus`) to pick
  the colors for prose, headings and callouts. The book shows dark terminal
  blocks in light mode. We can do the same with a subtle background color for
  `TermBlock`, or leave it out. Make it an option.
- Generic Quarto books: parse `site_libs/quarto-html/quarto-syntax-highlighting*.css`
  for the Pandoc classes (`kw`, `st`, …), or map those classes to ANSI colors
  ourselves.

### 4.3 Copying commands

Commands are marked up, so this can be precise.

- **Yank hints** (like Vimium or tmux-fingers): `y` puts a label (`a`, `s`, `d`,
  …) on every visible command block. Press the label to copy that block's
  commands.
- **Code block cursor**: `]c` / `[c` move between code blocks and highlight the
  current one:
  - `yc` copies its commands.
  - `yo` copies its output.
  - `yb` copies the whole block as it looks.
- **What gets copied**:
  - The prompt (`$ `, `> `) is removed.
  - Callout markers (`➊`) and the spaces before them are removed.
  - Continuation lines stay joined as one command.
  - Several commands are separated by newlines, so pasting them runs them in
    order.
- **Visual mode** `v`/`V` + `y` copies any text from the rendered page (e.g. a
  file name in a paragraph). Inline `code` can also be copied through the hints.
- **How it reaches the clipboard**:
  1. OSC 52 (works over SSH and in tmux with `set-clipboard on`).
  2. `arboard`.
  3. `pbcopy` / `wl-copy` / `xclip`.

  A toast confirms it: "Copied 3 lines".
- **Related**: `s` sends the command to a terminal instead of the clipboard
  (§4.13).

### 4.4 Outline sidebar

- Toggle with `<Space>e` / `Ctrl-b` (configurable). Chapters come from Quarto's
  sidebar, sections (h2–h4 with their numbers) from the page.
- Navigate it like a tree: `j`/`k`, `h`/`l` to collapse and expand, `Enter` to
  go there, `zM`/`zR` for everything.
- **Scrollspy**: as you scroll, the current section is highlighted and the
  sidebar follows it.
- Show progress per chapter (a mark next to chapters you've read, or a
  percentage).
- Hidden by default when the terminal is narrow (e.g. below 100 columns).
  Opening it then overlays the text instead of squeezing it.

### 4.5 Search

Two kinds, like in Vim and Telescope:

1. **In-page search** with `/` and `?`. It searches as you type and highlights
   every match. `n`/`N` move between matches, `*` searches for the word under
   the cursor. Smart case, and regex with a prefix.
2. **Search the whole book** with `<Space>/` or `Ctrl-p`. A popup lists results
   right away, with a snippet and the chapter/section path. `Enter` jumps to
   the exact line and highlights the match.
   - The index is built from our own document model (paragraphs, headings,
     commands, captions, footnotes), with each entry pointing to a line. That's
     more precise than `search.json`, which only goes down to sections.
   - Ranking: fuzzy matching (`nucleo`) works well for short items (headings,
     tool names, commands). For prose, plain substring/word matching with
     simple ranking (headings count most) gives better results. Use both:
     words in the query must match, and the order comes from fuzzy scoring.
     1–2 MB of text is small; it fits in memory with no Tantivy needed.
   - Prefixes to narrow the results: `#` headings, `$` commands, `@` tools (from
     the "List of Command-Line Tools" chapter), `!` figures, `^` footnotes.
3. While the popup is open, a preview pane shows the result in context, like
   Telescope.

### 4.6 Links to websites

- Draw links underlined and in color. The status line shows the URL of the
  selected link.
- **Link hints** `f` (Vimium style): put labels on visible links, press a label
  to open the link in the default browser (`open` crate). `F` copies the URL
  instead.
- `Tab`/`Shift-Tab` move between links; `Enter` opens.
- Also write **OSC 8** hyperlinks, so Cmd/Ctrl-click works in Kitty, Ghostty,
  WezTerm, iTerm2, foot and Windows Terminal. See section 5 for how to do this
  with ratatui.
- `gx` opens *the current section* on dsatcl.jeroenjanssens.com (from
  `site-url`).

### 4.7 Cross-references

- Links to `#sec-…`, `#fig-…` and `chapter-x.html#…` jump within the reader.
- A **jump list** like Vim's: `Ctrl-o` / `Ctrl-i` (or `Backspace`) go back and
  forward, so following a reference never loses your place. Marks `m{a-z}` and
  `'{a-z}`.
- **Peek** `K` (like LSP hover): show the target (figure, section start or
  footnote) in a popup without leaving the page.

### 4.8 Footnotes

- Three ways to show them, chosen with a setting:
  1. A popup on `K` or `Enter` (the default).
  2. Side notes in the margin when the terminal is wide enough (Tufte style).
     The citations are short, so this suits this book well.
  3. A list at the end of the chapter with back-links, like the web version.
- Footnote numbers can be reached with the `f` link hints.

### 4.9 Images

- **Protocols**: Kitty graphics (Kitty, Ghostty, WezTerm, Konsole), iTerm2
  inline images (iTerm2, WezTerm), Sixel (foot, Windows Terminal ≥ 1.22, xterm,
  mlterm), with Unicode half-blocks as the fallback everywhere else (Alacritty,
  Terminal.app). `ratatui-image` detects which one to use; it can be forced
  with `image.protocol`.
- **Scrolling with images** is the hard part:
  - An image partly off screen has to be cropped. `ratatui-image` handles this,
    but encoding again on every frame is slow, so cache encodings per (width,
    crop).
  - Kitty's **Unicode placeholders** make an image scroll like text and also
    work in tmux. That's the best choice where it's available.
  - tmux needs `allow-passthrough on` for the other protocols.
  - Fallback: draw images as boxes of the right size while scrolling, and fill
    them in once scrolling stops.
- Figures follow their `width:90%` (relative to the text width) and keep
  their aspect ratio, which needs the cell size in pixels (ratatui-image asks
  the terminal).
- `Enter`/`o` on a figure: show it **full screen**, or open it in the system
  viewer.
- Formats: PNG, JPEG, GIF (first frame) and WebP via `image`; SVG via `resvg`
  (needed for Mermaid/Graphviz in other Quarto books). All of this book's
  images are PNG.
- In dark mode, screenshots with a white background can glare. A setting can
  dim them or draw a frame around them.
- `--no-images` / `image.protocol = "none"` show `[Figure 2.1: caption]`.

### 4.10 Vim key bindings (complete control)

| Group | Keys |
|---|---|
| Scrolling | `j` `k` `Ctrl-e` `Ctrl-y` `Ctrl-d` `Ctrl-u` `Ctrl-f` `Ctrl-b` `gg` `G` `H` `M` `L` `zt` `zz` `zb`, counts (`5j`, `50%`) |
| Structure | `{` `}` paragraph; `[[` `]]` section; `[c` `]c` code block; `[f` `]f` figure; `gt` `gT` or `J` `K`… next/previous chapter (pick one so it doesn't clash with peek) |
| Search | `/` `?` `n` `N` `*`; `<Space>/` whole book; `<Space><Space>` chapter picker |
| Hints | `f` link, `y` copy, `s` send (`S` send and run), `F` copy URL |
| Toggles | `<Space>e` sidebar, `<Space>t` terminal, `<Space>c` color mode, `<Space>l` light/dark, `<Space>m` mouse |
| Jumps | `Ctrl-o` `Ctrl-i` `m` `'` `` ` `` |
| Folding | `za` `zo` `zc` `zM` `zR` |
| Modes | `v` `V` visual + `y`; `:` command line (`:toc`, `:3` chapter 3, `:set width=100`, `:theme dark`, `:q`) |
| Interface | `<Space>e` sidebar, `?` help overlay listing all keys, `q` quit, `Esc` closes popups |

- There is a cursor line (shown faintly) or none at all, like `less`. A cursor
  makes `v`, `K` and `za` predictable. **Use a cursor line.**
- Keys can be changed in `config.toml`. Set `keys.preset = "less"` for people
  who don't use Vim (`space`, `b`, `/`, `q`).

### 4.11 Folding sections and blocks

- Fold headings with `za` and friends; the fold state goes into the layout
  (step 3).
- Fold **long output** automatically: terminal blocks with more than N output
  lines (e.g. 20) fold to the first lines plus `… 34 more lines`. Some outputs
  in this book are long (`csvlook`, `--help`), so this is more useful here than
  folding sections.
- Callouts: Quarto's `collapse="true"` is respected, and `za` works on them too.

### 4.12 Other Quarto books ("qread")

Split the work into an **engine** (a reader for any Quarto book) and the
**dsatcl** package (the engine plus the embedded book, its branding and defaults).
Support comes in tiers:

1. **Tier 1 (this book, plus tables)**: everything in section 1, plus
   **tables**:
   - Pipe, grid and HTML tables; Quarto's `tbl-` cross-references and
     captions.
   - Box-drawing borders. Columns are aligned as in `<td style="text-align">`
     / `<colgroup>` widths.
   - Column widths: natural width if the table fits. Otherwise shrink the
     widest columns and wrap their cells. If it still doesn't fit, show it at
     natural width with sideways scrolling (`zh`/`zl`) and a `→` marker.
   - Multi-line cells and inline styles in cells (code, links, bold); `rowspan`
     and `colspan` best effort.
   - `Enter` on a table opens it full screen. `yt` copies it as TSV.

   Test with pages from other Quarto books (and a fixture with wide tables),
   since this book has none.
2. **Tier 2 (common Quarto)**:
   - Pandoc code highlighting, with Quarto's code annotations
   - all 5 callout types
   - tabsets (switch with `[t` / `]t`)
   - cross-ref tables and listings
   - margin notes and `aside`
   - single documents and websites, not only books
3. **Tier 3 (best effort)**:
   - math: **undecided**, look at it later. For now show the TeX source in
     `span.math` in a different color. Options for later: Unicode conversion
     for simple formulas, or rendering to an image (e.g. with a bundled
     typesetter) on terminals that show images
   - Mermaid/Graphviz as SVG images
   - quarto-term recordings (`term-player`), played in the terminal with `avt`
   - widgets, Plotly and video: a placeholder plus "open in browser"

Risk: Quarto's HTML changes between versions. Keep test fixtures from a few
Quarto versions (1.11.9 is installed) and keep all Quarto-specific code in the
adapter.

### 4.13 Follow along: sending commands

**One action, one key.** `s` sends the selected command block (or opens
hints, like `y`). `S` sends it and runs it right away. Where it goes is the
**target**. There are three targets, and the reader picks one automatically.
`:target` or the status line shows which one and lets you change it.

| Target | What happens | Picked automatically when |
|---|---|---|
| **tmux pane** | `tmux send-keys -t <pane>` types the command in another pane. Without `S`, no Enter is sent, so you can check or edit it first | `$TMUX` is set. The pane is the last active pane (`{last}`) in the window, or one picked with `:target tmux` (shows pane numbers via `display-panes`). If the window has one pane, offer to split it |
| **Embedded terminal** | A terminal pane inside the reader (bottom or right; `<Space>t` toggles it, `Ctrl-w` moves focus as in Vim). `portable-pty` runs the shell, `avt` emulates the terminal (both already used by quarto-term). It runs **a shell on this machine** or **the Docker image** (below) | Not in tmux and you press `s` (it opens on the first `s`) |
| **Clipboard** | The same as `y` | Chosen in the config, or when no shell is possible |

What the embedded terminal runs. **Most people never need to choose**:

1. **Inside the Docker image** (`DSATCL_TOOLBOX=1`, set by the image's
   Dockerfile; that's more reliable than checking `/.dockerenv`): a local shell.
   The tools are right there.
2. **Outside the image, `docker` available** (`docker info` succeeds): the
   first time, ask once with a small dialog:
   - "Run commands in the Data Science Toolbox (Docker)" (the default when the
     book is DSatCL)
   - "Run on this machine"

   Remember the answer; `:target` changes it later. Docker runs
   `docker run --rm -it -v "$PWD":/data datasciencetoolbox/dsatcl2e`, the same
   command as Chapter 2. If the image isn't downloaded yet, show
   `docker pull` progress in the pane.
3. **Otherwise**: a local shell (`$SHELL`). For other Quarto books, always a
   local shell.

Keep it simple: no running commands in the background, no capturing output
into the book. Commands that work with the book's data files are the reader's
responsibility (`dsatcl data` helps, below). Optional later: if the embedded
terminal is your own shell, `Ctrl-w` lets you type there freely, so the reader
works like a small terminal multiplexer for one task.

### 4.14 Mouse (optional, never required)

Everything works from the keyboard; the mouse is a convenience. Mouse
capture is on by default and `<Space>m` toggles it. With capture on, the
terminal's own selection still works with Shift-drag (Option-drag in iTerm2),
and the help screen says so.

- Wheel: scroll the page, the sidebar, popups and the embedded terminal (the
  one under the pointer).
- Click:
  - a link, cross-reference or footnote: open it (footnotes in a popup)
  - a sidebar item: go there; a chevron: fold
  - a heading: fold
  - a figure: full screen
  - outside a popup: close it
- **Copy and send buttons** on code blocks, like the website's copy button: a
  small `⧉` (and `▶` for send) in the top-right corner of the block on hover
  or when selected. Clicking copies or sends.
- Drag in the text: select as in visual mode; release to copy (setting).
- Drag the sidebar or terminal border to resize.
- Scroll bar on the right: click or drag to jump.

### 4.15 Related features worth considering

- **`dsatcl data`** downloads `data.zip`; **`dsatcl docker`** prints or runs the
  `docker run` command from Chapter 2.
- **Commands that don't open the UI**, which suit a book about the command line:
  - `dsatcl cat 5` writes chapter 5 as ANSI text for `less -R`
  - `dsatcl search jq` prints the matches
  - `dsatcl toc`
  - `dsatcl commands 5` prints every command in chapter 5, so you can run the
    whole chapter as a script
- **Tool lookup**: `dsatcl tool jq` opens that tool's entry in the "List of
  Command-Line Tools" chapter, like `man`.
- **Bookmarks and highlights** with your own notes, stored locally. Export them
  as Markdown.
- **Status line**: chapter, section, % of the chapter, % of the book, reading
  time left.
- **Reading comfort**: a maximum text width, a "zen" mode (no sidebar or status
  line), and an option to justify text.
- **Updates**: the embedded book is the snapshot from the release.
  `dsatcl --online` downloads the current site (with ETag caching).
- **Accessibility**: a plain mode with no colors (`NO_COLOR`) that works with
  screen readers. Don't rely on color alone (callouts also get a label).
- **Opening a section from the shell**: inside the image, `.zshrc` prints a hint
  ("Read the book: `dsatcl`") once.

## 5. Known technical risks

| Risk | What to do about it |
|---|---|
| OSC 8 in ratatui: escape codes in cells break the width calculation | Write OSC 8 sequences in a pass after ratatui draws, using the link positions from the layout. Or put them on the link's first cell with a zero-width trick. Prototype early |
| Images while scrolling (flicker, slow Sixel) | Kitty placeholders where possible, cache encodings, placeholders while scrolling |
| tmux / SSH | OSC 52 for copying; passthrough for images; test under tmux from the start |
| Width of `➊` and other Unicode | Use `unicode-width`; test the book's characters (box drawing in `csvlook`, ➊–➒, `↩︎` with a variation selector) |
| Windows | crossterm works there; Windows Terminal has Sixel. Test with lower priority |
| Wheel size | ~3–8 MB per platform with the book embedded; fine for PyPI (100 MB limit) |
| Changes to quarto-term's output format | `dsatcl` reads only HTML made by a known quarto-term version; add a fixture test in the quarto-term repo |

## 6. Distribution

| Channel | How | Notes |
|---|---|---|
| **PyPI** (required) | maturin with `bindings = "bin"`, `maturin-action` in CI. Wheels for macOS (arm64, x86_64), Linux manylinux + musllinux (x86_64, aarch64), Windows (x86_64, arm64) | `uvx dsatcl`, `uv tool install dsatcl`, `pipx install dsatcl`. The name `dsatcl` is free on PyPI (checked 2026-12-02). A `python -m dsatcl` entry point is optional. A PyO3 module (e.g. `dsatcl.commands(5)` from Python) is possible later |
| GitHub Releases | `dist` (cargo-dist) | Also makes `curl … \| sh` / PowerShell installers |
| Homebrew | Your own tap, generated by `dist` | `brew install jeroenjanssens/tap/dsatcl` |
| crates.io | `cargo install` / `cargo binstall` | For the engine, if it becomes a library |
| npm | Optional, generated by `dist` | `npx dsatcl` |
| Docker image | In `datasciencetoolbox/Dockerfile`: download the release binary for the image's architecture (amd64/arm64, musl) with a pinned version and checksum, like the other pinned tools. Also `ENV DSATCL_TOOLBOX=1` | No Rust compile in the image build. `uv tool install dsatcl` also works but needs PyPI first |
| Later | conda-forge, AUR, Nix, winget, Scoop | When people ask |

Where the content lives: **embedded** in the binary (always works offline,
version is fixed), with `--online` for updates. Alternative: a separate data
file in the wheel. That makes no real difference on PyPI, but makes the other
channels harder. Embed it.

Naming (decided): one binary, `dsatcl`.
- `dsatcl` opens the embedded book.
- `dsatcl open <dir|url>` opens any Quarto book or website (a single `.html`
  file works too).

**Where it lives (decided: this repository)**:

```
reader/                 Cargo workspace (crate `dsatcl`), pyproject.toml for maturin
  src/                  quarto adapter, model, layout, ui, targets, images, search
  tests/fixtures/       HTML from this book + other Quarto books (tables, tabsets, …)
.github/workflows/
  reader.yml            Tests on PRs that touch reader/ (path filter)
  reader-release.yml    On tag `reader-v*`: dist + maturin wheels → GitHub Releases, PyPI
```

- `build.rs` (or a `just` recipe) copies `book/2.5e/_book` without
  `site_libs/` into the embedded files. So a release embeds the book as
  committed at that tag.
- Versions: the reader has its own semver (`reader-v0.1.0`), separate from the
  edition. `dsatcl --version` also shows the "last updated" date of the
  embedded book.
- `Justfile`: `just reader` (run on the local `_book`), `just reader-test`.

## 7. Phased plan

1. **Spike (2–3 days)**:
   - parse one chapter
   - render paragraphs and `TermBlock`s with colors in a ratatui viewport, with
     `j`/`k`/`Ctrl-d`/`gg`/`G`
   - measure startup and scrolling
   - try OSC 8 and one image with `ratatui-image` in Ghostty, iTerm2 and tmux

   Decision point: confirm Rust + ratatui.
2. **MVP (v0.1)**:
   - all pages, outline sidebar, internal and external links with the jump
     list, footnote popups
   - the three color modes with the light/dark toggle
   - yank hints with OSC 52, in-page search
   - mouse basics (wheel, click links and sidebar)
   - saved position, embedded book
   - maturin wheels on TestPyPI
3. **v0.2**:
   - search the whole book
   - images with all protocols and the fallback
   - tables (with a fixture from another Quarto book)
   - folding long output, help overlay, configuration file
   - `dsatcl open` for other books
4. **v0.3**:
   - follow along with the tmux target and the embedded terminal (local shell
     and Docker, with the one-time question)
   - copy/send buttons for the mouse
   - in the Docker image (with `DSATCL_TOOLBOX=1`)
   - the `cat`/`search`/`commands`/`data` commands
5. **v0.4**:
   - Tier 2 Quarto support, bookmarks, side notes
   - `--online`, Homebrew/npm
   - a decision on math

## 8. Still open

1. Math (Tier 3; later).
2. Key details that need the spike first:
   - whether `J`/`K` are for chapters or for peek
   - whether drag-to-select copies on release
3. Whether the follow-along terminal, when it isn't the Docker image, should be
   a pane you can type in freely (§4.13, "optional later").

## 9. Next: tomes on its own, its website, and an appendix (planned 2026-12-02)

Three goals:

1. **tomes is an independent tool**, with its own website at
   **https://tomes.jeroenjanssens.com** (Great Docs, with quarto-term for
   live demos).
2. **dsatcl stays close to the book**: same repository as the book, built in
   the Docker image, `uvx dsatcl`.
3. **The book gets an appendix** about reading it in the terminal, with
   screenshots and an asciicast demo.

### 9.1 What we learned (checked 2026-12-02)

| Fact | Consequence |
|---|---|
| GitHub Pages serves **one site per repository**, and this repository's site is dsatcl.jeroenjanssens.com | tomes.jeroenjanssens.com needs **its own repository** |
| `jj-com/scripts/add-subdomain <repo> [sub]` needs Pages enabled on `jeroenjanssens/<repo>`, and checks that `https://jeroenjanssens.github.io/<repo>/` returns 200 and has no links starting with `/<repo>/` | Deploy the site at the default address first, with relative links, and only then run the script |
| Great Docs 0.17 can document a Rust CLI: `rust_cli: {enabled: true}` runs `cargo build` and builds a CLI reference from `--help` | The site gets a CLI reference without writing one by hand |
| Great Docs 0.17 has its own terminal player: `great-docs termshow record/render`, `.termshow` files | quarto-term can record `.termshow` (and `.cast`) files, so demos play natively on the Great Docs site |
| quarto-term can drive a TUI: send keys (`#! literal: false`) and capture the whole screen (`fullscreen: true`, `style.chrome`). The book already does this for `nano` in chapter 4 | The "screenshots" are terminal captures (styled HTML) that render again with the book, so they never go stale |
| quarto-term's `record:` option is per **document** (`record: [demo.cast, demo.termshow]`, with `typing: {speed: …}`) | Each recording is its own small `.qmd`, embedded with `{{< term-player src="…" >}}` |
| The terminal emulator behind quarto-term (avt) shows text, not image protocols, and only answers the cursor-position question (DSR) | Captures show images as half blocks at best. Screenshots with real pixels must be made by hand in a terminal like Ghostty. Without changes, tomes waits for its startup questions to time out under quarto-term (§9.3, step B4) |
| polars-umap (same author, maturin) does releases well: validate the tag, native ARM runners, `--locked`, test the built wheels on 3 OSes before publishing, `uv publish --trusted-publishing always` in a `release` environment, test the published package from PyPI afterwards, GitHub release with notes and SHA256SUMS, `CHANGELOG.md`, `rust-toolchain.toml`, and a docs workflow that fails if the cached outputs (`_freeze/`) are stale | Use the same pattern for tomes and dsatcl (§9.4) |

### 9.2 Decision: where the code lives

Recommended: **split**.

- **`jeroenjanssens/tomes`** (new repository): the reader, the Great Docs
  site, releases tagged `vX.Y.Z`. PyPI `tomes`, crates.io `tomes`, GitHub
  release binaries.
- **This repository** keeps `dsatcl` only: a small crate that depends on
  `tomes` (crates.io, `tomes = "0.x"`) and builds the book in. Releases tagged
  `dsatcl-vX.Y.Z`. PyPI `dsatcl`, GitHub release binaries for the Docker image.

The alternative is everything in this repository, with a second repository
only for the site, built from a checkout of this one. That's possible, but
two repositories for one tool is the worst of both. The split matches "tomes
is an independent tool" and keeps the book close to `dsatcl`.

What the split takes:

- **Embedding moves to dsatcl.** Today `tomes`'s `build.rs` embeds
  `../book/2.5e/_book` behind the `book` feature, which can't work for a
  crate from crates.io.
  - **tomes:** make `Source` (and `Profile`) public, and add
    `tomes::main_with(profile, Option<Arc<dyn Source>>)`.
  - **dsatcl:** gets its own `build.rs` (the current one: copy the pages,
    shrink the images, set `DSATCL_BOOK_DIR`) and its own `EmbeddedSource`
    with rust-embed, and passes it in.
  - **Afterwards:** remove the `book` feature and `DSATCL_LONG_VERSION` from
    tomes.
- **What dsatcl keeps:** `data`, `docker`, `tool`, `--online` and
  `DSATCL_TOOLBOX`. These move from a `profile.dsatcl` flag to dsatcl's own
  code: tomes gets a hook for extra commands, or `Profile` carries an
  `extra_commands` callback.
- **Tests:** the tomes tests that use `book/2.5e/_book` need a copy of a few
  pages as fixtures (chapter 5, the tools list, index), or move to dsatcl.

### 9.3 Steps

**A. Split the repository** (½ day)

1. `gh repo create jeroenjanssens/tomes --public`. Move `reader/` there
   (`git subtree split -P reader` keeps the history), without `dsatcl/`.
   - Add `rust-toolchain.toml`, `CHANGELOG.md`, `.github/workflows/{ci,release,docs}.yml`
     (§9.4) and `README.md`.
   - Add a fixture copy of a few DSatCL pages for the tests.
2. **The embedding refactor from §9.2.** Then `cargo publish --dry-run` for
   tomes.
3. **In this repository:** `reader/` becomes `dsatcl/`, with a crate that
   depends on `tomes` (first by git, then by version).
   - Update `Justfile` (`just reader`), `.github/workflows/reader*.yml` (now
     `dsatcl*.yml`, tags `dsatcl-v*`) and `.gitignore`.
   - `PLAN-tui.md` points to the tomes repository for the reader itself.

**B. First releases** (½ day plus waiting)

1. **Claim the names:**
   - PyPI `tomes` and `dsatcl`: trusted publishers for both workflows, in
     environment `release`.
   - crates.io `tomes`: `cargo publish`, with `CARGO_REGISTRY_TOKEN` as a
     secret.
2. **tomes v0.1.0:** tag `v0.1.0`. The workflow from §9.4 builds the wheels,
   tests them, publishes them, tests them again from PyPI, and makes a GitHub
   release with binaries.
3. **dsatcl v0.1.0:** tag `dsatcl-v0.1.0` in this repository. Same steps,
   plus `dsatcl-<target>.tar.gz` for the Docker image.
4. **Make tomes quiet when asked to be.** With `--images <protocol>` or
   `--no-images` plus `--light`/`--dark`, tomes asks the terminal nothing.
   - Today it still asks about images and the keyboard. This matters for
     quarto-term, which doesn't answer, so every start waits about 2.5
     seconds for timeouts.
   - Also `TOMES_NO_QUERY=1` for the same effect in scripts.
   - Belongs in v0.1.0, or v0.1.1 at the latest, before C and D.

**C. dsatcl in the Docker image** (½ day, `datasciencetoolbox` repository)

1. The Dockerfile change is already there: pinned `DSATCL_VERSION`, the musl
   binary from this repository's releases, checked against `SHA256SUMS`, and
   `ENV DSATCL_TOOLBOX=1`. Fill in the SHA256 values from the release.
2. Build and test:
   - `docker run --rm -it datasciencetoolbox/dsatcl2e dsatcl --version`
   - `dsatcl cat 5 | head`
   - the reader itself, with `s` running commands in the container
3. Push the image. The book's renders pull it (`pull: always`).

**D. tomes.jeroenjanssens.com** (2–3 days)

1. **Spike:** a minimal `great-docs.yml` in the tomes repository, to answer:
   - Does Great Docs work for a Rust-only project? There's no Python module:
     tomes has a `pyproject.toml` with `bindings = "bin"`, plus
     `rust_cli.enabled`.
   - Does the CLI reference come out right? It's built from `--help`, with the
     subcommands.
   - How does a Quarto extension (quarto-term) get into Great Docs' build
     directory? Through `_extensions/` at the root, which Great Docs copies,
     or `quarto add` into `great-docs/`.
   - Can quarto-term run cells in Great Docs pages with `engine: markdown`?
2. **`great-docs.yml`** (modeled on polars-umap):
   - `display_name: tomes`, `repo`, `pypi`,
     `site_url: https://tomes.jeroenjanssens.com`
   - `navbar_style`/`content_style` `mint`, `dark_mode_toggle`, `hero`,
     `authors`, `seo.canonical`
   - `rust_cli: {enabled: true}`, `changelog: {enabled: true}`
   - `skill: {enabled: true}`: an agent skill with gotchas, e.g. images in
     tmux need `allow-passthrough on`, and bookdown books aren't supported
   - a logo and favicon in `assets/`: a small stack of books, or a book with
     a cursor
3. **Pages** (`user_guide:` sections):
   - **Get started:**
     - `installation.qmd`: `uvx tomes`, `uv tool install tomes`, binaries,
       `cargo install tomes`
     - `quickstart.qmd`: open a book, the essential keys, a fullscreen
       capture
   - **Reading:**
     - `navigating.qmd`: keys, the outline, folding, the jump list, marks,
       bookmarks
     - `searching.qmd`
     - `links-and-footnotes.qmd`
     - `colors.qmd`: terminal vs book colors, light/dark, code blocks with a
       background or a border
     - `images.qmd`: a table of protocols and terminals, tmux passthrough,
       `:images`, half blocks
     - `tables.qmd`
   - **Code:**
     - `copying.qmd`
     - `following-along.qmd`: tmux, the embedded terminal, Docker
   - **More:**
     - `other-books.qmd`: the library, URLs, paths, the cache
     - `command-line.qmd`: `cat`, `toc`, `search`, `commands`
     - `configuration.qmd`: `config.toml`, keys, state
     - `for-authors.qmd`: what works well in tomes, which Quarto features are
       supported, quarto-term output, `site-url`
     - `troubleshooting.qmd`
   - **Gallery** (`sections:`): one card per book in the library, each with a
     fullscreen capture of `tomes <url>`.
   - **Reference:** the CLI reference, generated.
   - **Changelog.**
4. **Live demos with quarto-term:**
   - Cells run the real `tomes` binary in a local shell, not Docker. Use
     `--images none --dark` (step B4) and a fixed size, e.g. `cols: 100`,
     `rows: 30`, set at document level.
   - The homepage hero: a `.termshow` recording (Great Docs' player), made by
     `demos/hero.qmd` with `record: hero.termshow` and `typing`. It shows:
     start, `Space e`, `Ctrl-p` "join", `Enter`, `K`, `Space c`, `Space o`,
     `q`.
   - Captures that need the network (the gallery) come from quarto-term's
     cache, which is committed. The docs workflow fails if the cache changes,
     like polars-umap's `_freeze` check.
5. **Workflow:** `docs.yml` builds with
   `uvx --from great-docs==0.17.0 great-docs build` and deploys to Pages
   (`actions/deploy-pages`).
   - Enable Pages once:
     `gh api -X POST repos/jeroenjanssens/tomes/pages -f build_type=workflow`
   - First deploy: check that
     `https://jeroenjanssens.github.io/tomes/` returns 200, and that no link
     starts with `/tomes/`.
6. **The subdomain:** `cd ~/repos/mine/jj-com && scripts/add-subdomain tomes`.
   - The script:
     - creates the Cloudflare CNAME `tomes` → `jeroenjanssens.github.io`
       (DNS only)
     - sets the custom domain on Pages
     - waits for the certificate (up to 30 minutes, re-adding the domain once
       if it gets stuck)
     - enforces HTTPS
     - sets the repository's homepage
   - It needs the sops key or `CLOUDFLARE_API_TOKEN`.
   - This changes DNS, so Jeroen runs it, or OKs it first.
7. **Afterwards:** use https://tomes.jeroenjanssens.com in
   - `pyproject.toml` (`Documentation`)
   - the README
   - `tomes --help`
   - the welcome page ("More at …")
   - dsatcl's README

**E. The appendix in the book** (1–2 days, after C)

1. **New file `book/2.5e/reading-in-the-terminal.qmd`:**
   - Title: "Reading This Book in the Terminal" (unnumbered, like the list of
     tools), `engine: markdown`, the usual setup cell.
   - In `_quarto.yml` it goes after `chapter-11-conclusion.qmd` and before
     `list-of-command-line-tools.qmd`.
   - For a bigger terminal for this page only, set `cols`/`rows` at document
     level, if quarto-term allows that (to check). If it doesn't, use a
     second session or the default 80×16 with a narrow sidebar.
2. **Contents:**
   - **Why:** the book next to the tools, offline, copy and run commands.
   - **Installing:**
     - `uvx dsatcl`, `uv tool install dsatcl`, `pipx install dsatcl`
     - already in the Docker image: just type `dsatcl`
   - **A first look:** a fullscreen capture of `dsatcl -c 5 --images none --dark`.
   - **Getting around:** a key table, and captures of the outline
     (`Space e`) and the help screen (`?`).
   - **Searching:** a capture of `Ctrl-p` with "csvsql".
   - **Copying and running commands:**
     - `yc`, `Y`, `s`/`S`
     - a capture of the embedded terminal (`Space t`) running a command in
       the container
     - tmux in a sentence
   - **Colors and images:**
     - terminal vs book colors, light/dark (two small captures)
     - a table of image protocols
     - one or two **real screenshots** (PNG) made in Ghostty: chapter 7 with
       a figure, and the cover. Kept in `images/` with a note on how they
       were made, because they can't be rendered.
   - **On the command line:** real cells that run in the container:
     - `dsatcl toc | head`
     - `dsatcl search csvsql -n 3`
     - `dsatcl commands 5 | head`
     - `dsatcl cat 5 --color always | head` (renders with colors)
   - **Other books:** `Space o`, and `uvx tomes` with a link to
     tomes.jeroenjanssens.com.
   - **The demo:** `{{< term-player src="dsatcl-demo.cast" >}}`.
3. **The demo:** `book/2.5e/demos/dsatcl-demo.qmd` (not in the book's chapter
   list), rendered on its own with `record: ["dsatcl-demo.cast"]` and
   `typing: {speed: 400}`.
   - Steps: start, scroll, `Space e`, `]c`, `yc`, `Ctrl-p csvsql Enter`,
     `K`, `Space c`, `Space l`, `q`, with `hold` times between them.
   - It writes `book/2.5e/dsatcl-demo.cast`, which is committed and listed
     under `resources:` in `_quarto.yml`.
   - A `make demo` target in `book/2.5e/Makefile`.
4. **Point to it** from the preface ("How to Read This Book") and from Chapter
   2 (a tip after installing the Docker image).
5. **Render and publish:** render with `make render`, check it locally
   (`just preview`), and commit `_book`. It's then published, and the next
   dsatcl release has the appendix built in. The reader then describes itself.

### 9.4 Release workflow (both repositories, modeled on polars-umap)

- **`validate-tag`:** the tag must match the version in `Cargo.toml` (`vX.Y.Z`
  for tomes, `dsatcl-vX.Y.Z` here). Manual runs only build and test.
- **Wheels:**
  - native runners: `ubuntu-latest`, `ubuntu-24.04-arm` (manylinux 2_28 and
    musllinux_1_2 each), `macos-latest`, `macos-15-intel`, `windows-latest`
  - `maturin-action` with `--release --locked --out dist`
  - no cross-compiling: ring and the image libraries build natively
- **`sdist`:** for dsatcl it reads the book from the web (as today), so say so
  in its description.
- **`smoke-test`:** on 3 OSes, install the wheel from the artifacts
  (`uv pip install --no-index --find-links dist`), then run:
  - `tomes --version`
  - `tomes -b tests/fixtures/quarto-book/_book toc`
  - `dsatcl cat 5 | head`
  - `dsatcl search csvsql -n 1`
- **`publish-pypi`:** `uv publish --trusted-publishing always`, environment
  `release` (with the PyPI URL).
- **`smoke-test-pypi`:** wait until `uvx tomes==X.Y.Z --version` works, with a
  retry loop because PyPI's index can lag up to 10 minutes.
- **`github-release`:** `softprops/action-gh-release` with
  `generate_release_notes`, the binary tarballs and `SHA256SUMS`.
- **`crates`** (tomes only): `cargo publish`.
- **Also:** `CHANGELOG.md` (Great Docs shows the GitHub releases), and
  `rust-toolchain.toml` with `stable`, `rustfmt` and `clippy`.

### 9.5 Order and dependencies

```
A split ──► B releases ──► C Docker image ──► E appendix (renders in the image)
              │
              └──► D site (needs B4 for captures; subdomain after the first deploy)
```

D and C can run in parallel. E needs C, because the appendix's cells run
`dsatcl` in the container. The next dsatcl release, after E, has the appendix
built in.

### 9.6 Open questions

1. **The split (§9.2):** move tomes to `jeroenjanssens/tomes`, as
   recommended?
2. **The appendix title and place:** "Reading This Book in the Terminal",
   between Chapter 11 and the list of tools?
3. **A logo for tomes:** draw one (SVG), or start without?
4. **crates.io:** publish tomes there too (`cargo install tomes`)?
