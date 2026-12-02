//! The document model: what the Quarto adapter makes out of the HTML, and what
//! the layout turns into lines. It knows nothing about HTML or terminals.

/// A color as the book specifies it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// `var(--term-N)`: entry N of the terminal palette (0–15)
    Ansi(u8),
    /// An xterm-256 color that was written as `#rrggbb`
    Indexed(u8),
    Rgb(u8, u8, u8),
    /// `var(--term-fg)` and `var(--term-bg)` (used for reverse video)
    TermFg,
    TermBg,
}

/// Inline style. `fg`/`bg` are literal colors from terminal output; the other
/// flags are semantic and the theme decides what they look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub dim: bool,
    /// Inline `code`
    pub code: bool,
    /// TeX source of math
    pub math: bool,
    /// A footnote reference marker
    pub note: bool,
}

/// A piece of text with one style, maybe part of a link
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    /// Index into `Page::links`
    pub link: Option<usize>,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Run { text: text.into(), style: Style::default(), link: None }
    }
    pub fn styled(text: impl Into<String>, style: Style) -> Self {
        Run { text: text.into(), style, link: None }
    }
}

pub fn runs_text(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// http(s), mailto, … (or a file that isn't part of the book)
    External(String),
    /// A page of the book (href relative to the book root), maybe with an anchor
    Internal { page: String, anchor: Option<String> },
    /// A footnote on the same page
    Footnote(String),
    /// A file of the book that isn't a page (a PDF, an image, …), relative to
    /// the book root
    File(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// The href as written, resolved against the page (shown in the status line)
    pub href: String,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermLineKind {
    /// A line typed after a prompt (`$ `); `continuation` for `> ` lines
    Command {
        continuation: bool,
    },
    Output,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermLine {
    pub kind: TermLineKind,
    pub prompt: String,
    pub runs: Vec<Run>,
    /// Callout marker (➊) at the end of the line
    pub callout: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermBlock {
    pub lines: Vec<TermLine>,
}

impl TermBlock {
    /// The commands, as you'd type them: no prompts, no callout markers,
    /// continuation lines kept, empty lines dropped
    pub fn commands(&self) -> String {
        let mut out = Vec::new();
        for line in &self.lines {
            if let TermLineKind::Command { .. } = line.kind {
                let text = runs_text(&line.runs);
                let text = text.trim_end();
                if !text.is_empty() || line.callout.is_none() {
                    out.push(text.to_string());
                }
            }
        }
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        out.join("\n")
    }

    pub fn output(&self) -> String {
        self.lines
            .iter()
            .filter(|l| l.kind == TermLineKind::Output)
            .map(|l| runs_text(&l.runs).trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
            .trim_matches('\n')
            .to_string()
    }

    /// The block as it looks, with prompts
    pub fn transcript(&self) -> String {
        self.lines
            .iter()
            .map(|l| format!("{}{}", l.prompt, runs_text(&l.runs).trim_end()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub runs: Vec<Run>,
    pub align: Align,
    pub colspan: usize,
    pub header: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub caption: Vec<Run>,
    /// Number of header rows at the top of `rows`
    pub header_rows: usize,
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    pub fn columns(&self) -> usize {
        self.rows.iter().map(|r| r.iter().map(|c| c.colspan.max(1)).sum::<usize>()).max().unwrap_or(0)
    }

    pub fn to_tsv(&self) -> String {
        self.rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| runs_text(&c.runs).replace(['\t', '\n'], " ").trim().to_string())
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// A target for links (`id="…"`); takes no space
    Anchor(String),
    Heading {
        level: u8,
        number: Option<String>,
        runs: Vec<Run>,
        id: Option<String>,
    },
    Para(Vec<Run>),
    List {
        ordered: bool,
        start: u32,
        markers: Option<Vec<String>>,
        items: Vec<Vec<Block>>,
    },
    DefList(Vec<(Vec<Run>, Vec<Block>)>),
    Quote(Vec<Block>),
    Callout {
        kind: String,
        title: Vec<Run>,
        body: Vec<Block>,
        collapsed: bool,
    },
    Term(TermBlock),
    Code {
        lang: Option<String>,
        lines: Vec<Vec<Run>>,
    },
    Figure {
        src: String,
        alt: String,
        caption: Vec<Run>,
        width: Option<f32>,
    },
    Table(Table),
    Math(String),
    Tabset {
        titles: Vec<String>,
        panes: Vec<Vec<Block>>,
    },
    Rule,
    /// Something we can't show (a widget, video, …)
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Footnote {
    pub id: String,
    pub label: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    /// Path relative to the book root, e.g. `chapter-5-scrubbing-data.html`
    pub href: String,
    pub title: String,
    pub blocks: Vec<Block>,
    pub footnotes: Vec<Footnote>,
    pub links: Vec<Link>,
    /// quarto-term's palettes, if this page has terminal output
    pub palettes: Vec<Palette>,
}

/// The 16 terminal colors plus foreground and background, from the page's CSS
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub colors: [(u8, u8, u8); 16],
    pub fg: (u8, u8, u8),
    pub bg: (u8, u8, u8),
}

impl Palette {
    pub fn is_dark(&self) -> bool {
        luminance(self.bg) < 0.5
    }
}

pub fn luminance((r, g, b): (u8, u8, u8)) -> f32 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

/// An entry of the book's outline (from Quarto's sidebar)
#[derive(Clone, Debug)]
pub struct Chapter {
    pub href: String,
    pub number: Option<String>,
    pub title: String,
    /// Part headings (`Part I`) are entries without a page
    pub is_part: bool,
}
