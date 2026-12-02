//! Tests against real Quarto output: this book (book/2.5e/_book) and a small
//! fixture book with the things this book doesn't have (tables, tabsets,
//! collapsed callouts, SVG, math). Re-render the fixture with
//! `quarto render tests/fixtures/quarto-book/src` and copy the HTML.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::book::Book;
use crate::layout::{self, Options, TargetKind};
use crate::model::{Block, Page, Target, TermLineKind};
use crate::search::{self, Index, Kind};
use crate::source::DirSource;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn open(path: &Path) -> Book {
    let mut b = Book::open(Arc::new(DirSource::new(path).unwrap())).unwrap();
    b.load_all_now();
    b
}

fn dsatcl() -> Option<Book> {
    let p = root().join("../book/2.5e/_book");
    p.join("index.html").exists().then(|| open(&p))
}

fn fixture() -> Book {
    open(&root().join("tests/fixtures/quarto-book/_book"))
}

fn lay(page: &Page, width: usize) -> layout::Layout {
    let none = HashSet::new();
    let size = |_: &str| Some((400, 200));
    let opts = Options {
        width,
        folded: &none,
        toggled: &none,
        fold_output_after: 30,
        images: true,
        image_size: &size,
        cell_aspect: 2.0,
        max_image_rows: 20,
        buttons: true,
    };
    layout::layout(page, &opts)
}

fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a Block>) {
    for b in blocks {
        out.push(b);
        match b {
            Block::List { items, .. } => items.iter().for_each(|i| walk(i, out)),
            Block::Quote(bs) | Block::Callout { body: bs, .. } => walk(bs, out),
            Block::DefList(items) => items.iter().for_each(|(_, d)| walk(d, out)),
            Block::Tabset { panes, .. } => panes.iter().for_each(|p| walk(p, out)),
            _ => {}
        }
    }
}

#[test]
fn dsatcl_outline_and_pages() {
    let Some(book) = dsatcl() else { return };
    assert!(book.info.title.starts_with("Data Science at the Command Line"));
    assert_eq!(book.order.len(), 16);
    assert_eq!(book.find("5").as_deref(), Some("chapter-5-scrubbing-data.html"));
    assert_eq!(book.find("scrubbing").as_deref(), Some("chapter-5-scrubbing-data.html"));
    assert_eq!(book.info.palettes.len(), 2, "light and dark terminal palettes");
    let mut terms = 0;
    let mut footnotes = 0;
    let mut figures = 0;
    for href in &book.order {
        let p = &book.parsed[href];
        let mut all = Vec::new();
        walk(&p.blocks, &mut all);
        terms += all.iter().filter(|b| matches!(b, Block::Term(_))).count();
        figures += all.iter().filter(|b| matches!(b, Block::Figure { .. })).count();
        footnotes += p.footnotes.len();
    }
    assert!(terms > 400, "{terms} terminal blocks");
    assert_eq!(footnotes, 116);
    assert!(figures >= 37, "{figures} figures");
}

#[test]
fn dsatcl_links_resolve() {
    let Some(book) = dsatcl() else { return };
    let mut missing = Vec::new();
    for href in &book.order {
        let p = &book.parsed[href];
        for l in &p.links {
            match &l.target {
                Target::Internal { page, anchor } => {
                    let Some(target) = book.parsed.get(page) else {
                        if !page.ends_with("404.html") {
                            missing.push(format!("{href}: page {page}"));
                        }
                        continue;
                    };
                    if let Some(a) = anchor {
                        let lay = lay(target, 80);
                        if !lay.anchors.contains_key(a) {
                            missing.push(format!("{href}: {page}#{a}"));
                        }
                    }
                }
                Target::Footnote(id) => {
                    if !p.footnotes.iter().any(|f| &f.id == id) {
                        missing.push(format!("{href}: footnote {id}"));
                    }
                }
                _ => {}
            }
        }
    }
    assert!(missing.is_empty(), "unresolved: {missing:#?}");
}

#[test]
fn dsatcl_commands_are_clean() {
    let Some(book) = dsatcl() else { return };
    let p = &book.parsed["chapter-5-scrubbing-data.html"];
    let lay = lay(p, 80);
    let cmds: Vec<&String> = lay
        .targets
        .iter()
        .filter_map(|t| match &t.kind {
            TargetKind::Term { commands, .. } => Some(commands),
            _ => None,
        })
        .collect();
    assert_eq!(cmds[0], "cd /data/ch05\nl");
    for c in &cmds {
        assert!(!c.contains('➊') && !c.contains("$ "), "{c}");
    }
    // Continuation lines are kept
    assert!(cmds.iter().any(|c| c.starts_with("seq 100 |\n/data/ch04/fizzbuzz.py |\ntee fb.seq")), "{:?}", &cmds[..3]);
}

#[test]
fn dsatcl_layout_every_width() {
    let Some(book) = dsatcl() else { return };
    for href in &book.order {
        let p = &book.parsed[href];
        for w in [20, 45, 80, 120] {
            let l = lay(p, w);
            assert!(!l.lines.is_empty());
            for line in &l.lines {
                if !line.nowrap && line.image.is_none() {
                    assert!(line.width() <= w.max(8) + 1, "{href} at {w}: {:?} is {} wide", line.text(), line.width());
                }
            }
        }
    }
}

#[test]
fn dsatcl_search() {
    let Some(book) = dsatcl() else { return };
    let mut idx = Index::default();
    for h in &book.order {
        idx.add(&book.parsed[h], &book.label(h));
    }
    let hits = idx.search("csvsql", 10);
    let first = idx.entry(&hits[0]);
    assert_eq!(first.kind, Kind::Tool);
    assert_eq!(first.text, "csvsql");
    let hits = idx.search("$parallel", 5);
    assert!(hits.iter().all(|h| idx.entry(h).kind == Kind::Command));
    assert!(!idx.search("obtain scrub", 5).is_empty());
    assert!(!idx.search("^GNU", 5).is_empty());
}

#[test]
fn fixture_tables() {
    let book = fixture();
    let p = &book.parsed["tables.html"];
    let tables: Vec<_> = p
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tables.len(), 4);
    assert_eq!(crate::model::runs_text(&tables[0].caption).replace('\u{a0}', " "), "Table 1.1: Some tools");
    assert_eq!(tables[0].header_rows, 1);
    assert_eq!(tables[0].rows[1][2].align, crate::model::Align::Right);
    assert_eq!(tables[2].rows[0][0].colspan, 2);
    assert_eq!(tables[3].columns(), 12);
    // The wide table scrolls instead of wrapping
    let l = lay(p, 60);
    assert!(l.lines.iter().any(|x| x.nowrap && x.width() > 60));
    // Narrow tables fit
    let t0 = l.lines.iter().find(|x| x.text().starts_with("┌")).unwrap();
    assert!(t0.width() <= 60);
    assert!(l.anchors.contains_key("tbl-tools"));
}

#[test]
fn fixture_blocks() {
    let book = fixture();
    let p = &book.parsed["code.html"];
    let mut all = Vec::new();
    walk(&p.blocks, &mut all);
    assert!(all.iter().any(|b| matches!(b, Block::Tabset { titles, .. } if titles == &["R", "Python"])));
    assert!(all.iter().any(|b| matches!(b, Block::Callout { kind, collapsed: true, title, .. } if kind == "warning" && crate::model::runs_text(title) == "Collapsed warning")));
    assert!(all.iter().any(
        |b| matches!(b, Block::Figure { src, width: Some(w), .. } if src == "circle.svg" && (*w - 0.5).abs() < 0.01)
    ));
    assert!(all.iter().any(|b| matches!(b, Block::Code { lang: Some(l), .. } if l == "python")));
    assert!(all.iter().any(|b| matches!(b, Block::DefList(_))));
    let svg = std::fs::read(root().join("tests/fixtures/quarto-book/_book/circle.svg")).unwrap();
    let img = crate::images::decode("circle.svg", &svg).expect("SVG renders");
    assert!(img.width() >= 200);
    let idx = book.parsed["index.html"].clone();
    assert_eq!(idx.footnotes.len(), 1);
    let t = book.parsed["tables.html"].clone();
    let mut all = Vec::new();
    walk(&t.blocks, &mut all);
    assert!(all.iter().any(|b| matches!(b, Block::Math(m) if m.contains("\\sum"))));
    assert_eq!(book.info.chapters.iter().filter(|c| c.is_part).count(), 1);
}

#[test]
fn folding_keeps_units_stable() {
    let Some(book) = dsatcl() else { return };
    let p = &book.parsed["chapter-5-scrubbing-data.html"];
    let full = search::flat_layout(p);
    let h = full.headings.iter().find(|h| h.level == 2).unwrap();
    let mut folded = HashSet::new();
    folded.insert(h.unit);
    let none = HashSet::new();
    let size = |_: &str| None;
    let opts = Options {
        width: 80,
        folded: &folded,
        toggled: &none,
        fold_output_after: 30,
        images: false,
        image_size: &size,
        cell_aspect: 2.0,
        max_image_rows: 20,
        buttons: true,
    };
    let l = layout::layout(p, &opts);
    assert!(l.lines.len() < lay(p, 80).lines.len());
    // A unit after the folded section has the same number
    let later = full.headings.iter().filter(|x| x.level == 2).nth(1).unwrap();
    assert!(l.headings.iter().any(|x| x.unit == later.unit && x.title == later.title));
}

#[test]
fn long_output_folds() {
    let Some(book) = dsatcl() else { return };
    let mut seen = false;
    for href in &book.order {
        let p = &book.parsed[href];
        let mut all = Vec::new();
        walk(&p.blocks, &mut all);
        let longest = all
            .iter()
            .filter_map(|b| match b {
                Block::Term(t) => Some(t.lines.iter().filter(|l| l.kind == TermLineKind::Output).count()),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        if longest > 40 {
            let l = lay(p, 80);
            assert!(l.lines.iter().any(|x| x.text().contains("more lines (za to show)")), "{href}");
            seen = true;
        }
    }
    assert!(seen, "no long output anywhere");
}
