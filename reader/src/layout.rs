//! Layout: wraps a page to a width and produces styled lines. Each line knows
//! where it came from (for search, yanking, folding, and links). Layout runs
//! again only when the width, folds, or image settings change.

use std::collections::{HashMap, HashSet};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::model::*;
use crate::theme::{callout_kind, Role};

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub text: String,
    pub style: Style,
    pub role: Role,
    pub link: Option<usize>,
}

impl Seg {
    pub fn new(text: impl Into<String>, role: Role) -> Self {
        Seg { text: text.into(), style: Style::default(), role, link: None }
    }
    pub fn width(&self) -> usize {
        self.text.width()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub segs: Vec<Seg>,
    /// Paint the background from the end of the prefix to the right edge
    pub fill: Option<Role>,
    /// Don't wrap: scroll sideways instead (code, tables)
    pub nowrap: bool,
    /// Width of the prefix (indent, bars) that doesn't scroll sideways
    pub prefix_w: usize,
    /// The block this line belongs to (stable across widths)
    pub unit: u32,
    /// Index into `Layout::targets`
    pub target: Option<usize>,
    /// Index into `Layout::images`
    pub image: Option<usize>,
    /// Index into `Layout::headings` (on the heading's first line)
    pub heading: Option<usize>,
    /// The top or bottom edge of a code block (drawn half height, with
    /// rounded corners)
    pub edge: Option<Edge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

impl Line {
    pub fn text(&self) -> String {
        self.segs.iter().map(|s| s.text.as_str()).collect()
    }
    pub fn width(&self) -> usize {
        self.segs.iter().map(|s| s.width()).sum()
    }
}

#[derive(Clone, Debug)]
pub enum TargetKind {
    Term { commands: String, output: String, transcript: String, foldable: bool },
    Code { text: String },
    Figure { src: String, caption: String },
    Table { tsv: String },
    Callout,
    Heading,
}

#[derive(Clone, Debug)]
pub struct BlockTarget {
    pub kind: TargetKind,
    pub start: usize,
    pub end: usize,
    pub unit: u32,
}

#[derive(Clone, Debug)]
pub struct HeadingInfo {
    pub line: usize,
    pub level: u8,
    pub number: Option<String>,
    pub title: String,
    pub id: Option<String>,
    pub unit: u32,
    pub folded: bool,
}

#[derive(Clone, Debug)]
pub struct ImageSlot {
    pub line: usize,
    pub rows: usize,
    pub cols: usize,
    /// Columns from the left of the text area
    pub col: usize,
    pub src: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Copy,
    Send,
    Toggle,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub line: usize,
    pub col: usize,
    pub width: usize,
    pub target: usize,
    pub action: ButtonAction,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub width: usize,
    pub lines: Vec<Line>,
    pub anchors: HashMap<String, usize>,
    pub headings: Vec<HeadingInfo>,
    pub targets: Vec<BlockTarget>,
    pub images: Vec<ImageSlot>,
    pub buttons: Vec<Button>,
    /// First line of each unit
    pub units: HashMap<u32, usize>,
    /// Where the footnotes start
    pub footnotes_start: Option<usize>,
}

impl Layout {
    pub fn target_at(&self, line: usize) -> Option<usize> {
        self.lines.get(line).and_then(|l| l.target)
    }

    /// The heading whose section contains `line`
    pub fn heading_at(&self, line: usize) -> Option<usize> {
        self.headings.iter().rposition(|h| h.line <= line)
    }
}

pub struct Options<'a> {
    pub width: usize,
    /// Headings (by unit) whose sections are folded
    pub folded: &'a HashSet<u32>,
    /// Blocks (by unit) toggled from their default (long output, callouts)
    pub toggled: &'a HashSet<u32>,
    /// Fold output of terminal blocks longer than this (0: never)
    pub fold_output_after: usize,
    pub images: bool,
    pub image_size: &'a dyn Fn(&str) -> Option<(u32, u32)>,
    /// Height of a cell divided by its width (in pixels)
    pub cell_aspect: f32,
    pub max_image_rows: usize,
    pub buttons: bool,
}

#[derive(Clone)]
struct Ctx {
    first: Option<Vec<Seg>>,
    rest: Vec<Seg>,
    width: usize,
    text_role: Role,
    list_depth: usize,
}

impl Ctx {
    fn prefix(&mut self) -> Vec<Seg> {
        self.first.take().unwrap_or_else(|| self.rest.clone())
    }
    fn prefix_w(&self) -> usize {
        self.rest.iter().map(|s| s.width()).sum()
    }
    fn avail(&self) -> usize {
        self.width.saturating_sub(self.prefix_w()).max(8)
    }
    fn child(&mut self, first_add: Vec<Seg>, rest_add: Vec<Seg>) -> Ctx {
        let mut first = self.prefix();
        first.extend(first_add);
        let mut rest = self.rest.clone();
        rest.extend(rest_add);
        Ctx { first: Some(first), rest, width: self.width, text_role: self.text_role, list_depth: self.list_depth }
    }
}

struct Builder<'a> {
    opts: &'a Options<'a>,
    out: Layout,
    seq: u32,
    pending_anchors: Vec<String>,
    cur_unit: u32,
    cur_target: Option<usize>,
}

pub fn layout(page: &Page, opts: &Options) -> Layout {
    let mut b = Builder {
        opts,
        out: Layout { width: opts.width, ..Default::default() },
        seq: 0,
        pending_anchors: Vec::new(),
        cur_unit: 0,
        cur_target: None,
    };
    let mut ctx = Ctx { first: None, rest: Vec::new(), width: opts.width, text_role: Role::Text, list_depth: 0 };
    b.blank(&ctx);
    b.blocks(&page.blocks, &mut ctx, false, true);
    if !page.footnotes.is_empty() {
        b.blank(&ctx);
        b.cur_unit = b.next_seq();
        b.out.footnotes_start = Some(b.out.lines.len());
        b.emit(&mut ctx, vec![Seg::new("─".repeat(opts.width.min(20)), Role::Rule)], LineOpts::default());
        b.emit(&mut ctx, vec![Seg::new("Footnotes", Role::Heading(3))], LineOpts::default());
        b.blank(&ctx);
        let label_w = page.footnotes.iter().map(|f| f.label.width()).max().unwrap_or(1) + 2;
        for f in &page.footnotes {
            b.cur_unit = b.next_seq();
            b.pending_anchors.push(f.id.clone());
            let marker = format!("{:>w$} ", format!("{}.", f.label), w = label_w - 1);
            let mut child =
                ctx.child(vec![Seg::new(marker, Role::ListMarker)], vec![Seg::new(" ".repeat(label_w), Role::Text)]);
            b.blocks(&f.blocks, &mut child, true, false);
        }
    }
    b.blank(&ctx);
    b.blank(&ctx);
    b.out
}

#[derive(Default, Clone, Copy)]
struct LineOpts {
    fill: Option<Role>,
    nowrap: bool,
    image: Option<usize>,
    heading: Option<usize>,
    edge: Option<Edge>,
}

/// How many units a block (and everything in it) takes, so folded blocks
/// keep the numbering stable
fn count_units(b: &Block) -> u32 {
    if let Block::Anchor(_) = b {
        return 0;
    }
    1 + match b {
        Block::List { items, .. } => items.iter().flatten().map(count_units).sum(),
        Block::DefList(items) => items.iter().flat_map(|(_, d)| d).map(count_units).sum(),
        Block::Quote(bs) => bs.iter().map(count_units).sum(),
        Block::Callout { body, .. } => body.iter().map(count_units).sum(),
        Block::Tabset { panes, .. } => panes.iter().flatten().map(count_units).sum(),
        _ => 0,
    }
}

impl<'a> Builder<'a> {
    fn next_seq(&mut self) -> u32 {
        self.seq += 1;
        self.seq
    }

    fn emit(&mut self, ctx: &mut Ctx, mut segs: Vec<Seg>, o: LineOpts) -> usize {
        let mut prefix = ctx.prefix();
        let prefix_w = prefix.iter().map(|s| s.width()).sum();
        prefix.append(&mut segs);
        let idx = self.out.lines.len();
        for a in self.pending_anchors.drain(..) {
            self.out.anchors.entry(a).or_insert(idx);
        }
        self.out.units.entry(self.cur_unit).or_insert(idx);
        self.out.lines.push(Line {
            segs: prefix,
            fill: o.fill,
            nowrap: o.nowrap,
            prefix_w,
            unit: self.cur_unit,
            target: self.cur_target,
            image: o.image,
            heading: o.heading,
            edge: o.edge,
        });
        idx
    }

    fn blank(&mut self, ctx: &Ctx) {
        let mut segs = ctx.rest.clone();
        // Trim trailing spaces of the prefix
        while let Some(last) = segs.last_mut() {
            let t = last.text.trim_end().to_string();
            if t.is_empty() {
                segs.pop();
            } else {
                last.text = t;
                break;
            }
        }
        if self.out.lines.last().is_some_and(|l| l.text().trim().is_empty() && l.fill.is_none() && l.image.is_none())
            && segs.is_empty()
        {
            // Never two blank lines in a row at the top level
            if self.out.lines.len() > 1 {
                return;
            }
        }
        let idx = self.out.lines.len();
        self.out.lines.push(Line { segs, unit: self.cur_unit, target: None, ..Default::default() });
        let _ = idx;
    }

    fn blocks(&mut self, blocks: &[Block], ctx: &mut Ctx, tight: bool, top: bool) {
        let mut first = true;
        let mut i = 0;
        while i < blocks.len() {
            let b = &blocks[i];
            if let Block::Anchor(id) = b {
                self.pending_anchors.push(id.clone());
                i += 1;
                continue;
            }
            if !first && !tight {
                self.blank(ctx);
            }
            first = false;
            if top {
                if let Block::Heading { level, .. } = b {
                    let unit = self.seq + 1;
                    let folded = self.opts.folded.contains(&unit);
                    self.block(b, ctx, folded);
                    if folded {
                        // Skip the section
                        let mut j = i + 1;
                        while j < blocks.len() {
                            if let Block::Heading { level: l2, .. } = &blocks[j] {
                                if l2 <= level {
                                    break;
                                }
                            }
                            if let Block::Anchor(_) = &blocks[j] {
                                // Anchors in a folded section point at the heading
                                if let Block::Anchor(id) = &blocks[j] {
                                    let line = self.out.lines.len().saturating_sub(1);
                                    self.out.anchors.entry(id.clone()).or_insert(line);
                                }
                            }
                            self.seq += count_units(&blocks[j]);
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                    i += 1;
                    continue;
                }
            }
            self.block(b, ctx, false);
            i += 1;
        }
    }

    fn add_target(&mut self, kind: TargetKind, start: usize) -> usize {
        self.out.targets.push(BlockTarget { kind, start, end: start, unit: self.cur_unit });
        self.out.targets.len() - 1
    }

    fn close_target(&mut self, t: usize) {
        self.out.targets[t].end = self.out.lines.len();
        self.cur_target = None;
    }

    fn para(&mut self, runs: &[Run], ctx: &mut Ctx, role: Role) {
        let width = ctx.avail();
        for mut line in wrap(runs, width) {
            for s in &mut line {
                if s.role == Role::Text {
                    s.role = role;
                }
            }
            self.emit(ctx, line, LineOpts::default());
        }
    }

    fn block(&mut self, b: &Block, ctx: &mut Ctx, folded: bool) {
        self.cur_unit = self.next_seq();
        let unit = self.cur_unit;
        match b {
            Block::Anchor(_) => {}
            Block::Heading { level, number, runs, id } => {
                let level = *level;
                if let Some(id) = id {
                    self.pending_anchors.push(id.clone());
                }
                let mut head_runs = Vec::new();
                if folded {
                    head_runs.push(Run::plain("▸ "));
                }
                if let Some(n) = number {
                    head_runs.push(Run::plain(format!("{n}{}", if level == 1 { "\u{a0} " } else { " " })));
                }
                head_runs.extend(runs.iter().cloned());
                if folded {
                    head_runs.push(Run::styled(" …", Style { dim: true, ..Default::default() }));
                }
                let hidx = self.out.headings.len();
                self.out.headings.push(HeadingInfo {
                    line: self.out.lines.len(),
                    level,
                    number: number.clone(),
                    title: runs_text(runs),
                    id: id.clone(),
                    unit,
                    folded,
                });
                let t = self.add_target(TargetKind::Heading, self.out.lines.len());
                self.cur_target = Some(t);
                let width = ctx.avail();
                let mut first = true;
                let mut max_w = 0;
                for mut line in wrap(&head_runs, width) {
                    for s in &mut line {
                        s.role = Role::Heading(level);
                    }
                    max_w = max_w.max(line.iter().map(|s| s.width()).sum::<usize>());
                    let o = LineOpts { heading: if first { Some(hidx) } else { None }, ..Default::default() };
                    first = false;
                    self.emit(ctx, line, o);
                }
                if level <= 2 && !folded {
                    let ch = if level == 1 { "━" } else { "─" };
                    let w = if level == 1 { width } else { max_w };
                    self.emit(ctx, vec![Seg::new(ch.repeat(w), Role::HeadingRule(level))], LineOpts::default());
                }
                self.close_target(t);
            }
            Block::Para(runs) => {
                let role = ctx.text_role;
                self.para(runs, ctx, role);
            }
            Block::List { ordered, start, markers, items } => {
                let n = items.len();
                let labels: Vec<String> = (0..n)
                    .map(|i| match markers {
                        Some(m) => m.get(i).cloned().unwrap_or_else(|| format!("{}.", i + 1)),
                        None if *ordered => format!("{}.", *start as usize + i),
                        None => ["•", "◦", "▪", "‣"][ctx.list_depth % 4].to_string(),
                    })
                    .collect();
                let mw = labels.iter().map(|l| l.width()).max().unwrap_or(1) + 1;
                let tight = items.iter().all(|it| it.iter().filter(|b| !matches!(b, Block::Anchor(_))).count() <= 1);
                for (i, item) in items.iter().enumerate() {
                    if i > 0 && !tight {
                        self.blank(ctx);
                    }
                    let label = format!("{:>w$} ", labels[i], w = mw - 1);
                    let role = if markers.is_some() { Role::Marker } else { Role::ListMarker };
                    let mut child = ctx.child(vec![Seg::new(label, role)], vec![Seg::new(" ".repeat(mw), Role::Text)]);
                    child.list_depth += 1;
                    if item.iter().all(|b| matches!(b, Block::Anchor(_))) {
                        self.emit(&mut child, Vec::new(), LineOpts::default());
                    }
                    self.blocks(item, &mut child, false, false);
                }
            }
            Block::DefList(items) => {
                for (i, (term, defs)) in items.iter().enumerate() {
                    if i > 0 {
                        self.blank(ctx);
                    }
                    let mut runs = term.clone();
                    for r in &mut runs {
                        r.style.bold = true;
                    }
                    self.para(&runs, ctx, Role::Text);
                    let mut child = ctx.child(vec![Seg::new("    ", Role::Text)], vec![Seg::new("    ", Role::Text)]);
                    self.blocks(defs, &mut child, false, false);
                }
            }
            Block::Quote(blocks) => {
                let mut child = ctx.child(vec![Seg::new("│ ", Role::Quote)], vec![Seg::new("│ ", Role::Quote)]);
                child.text_role = Role::Quote;
                self.blocks(blocks, &mut child, false, false);
            }
            Block::Callout { kind, title, body, collapsed } => {
                let k = callout_kind(kind);
                let collapsed = *collapsed ^ self.opts.toggled.contains(&unit);
                let t = self.add_target(TargetKind::Callout, self.out.lines.len());
                self.cur_target = Some(t);
                let mut head = vec![Seg::new("▌ ", Role::CalloutBar(k))];
                if collapsed {
                    head.push(Seg::new("▸ ", Role::CalloutTitle(k)));
                }
                let width = ctx.avail().saturating_sub(4);
                for (i, mut line) in wrap(title, width).into_iter().enumerate() {
                    for s in &mut line {
                        s.role = Role::CalloutTitle(k);
                    }
                    let mut segs = if i == 0 { head.clone() } else { vec![Seg::new("▌ ", Role::CalloutBar(k))] };
                    segs.extend(line);
                    self.emit(ctx, segs, LineOpts::default());
                }
                let mut child =
                    ctx.child(vec![Seg::new("▌ ", Role::CalloutBar(k))], vec![Seg::new("▌ ", Role::CalloutBar(k))]);
                self.close_target(t);
                if collapsed {
                    self.seq += body.iter().map(count_units).sum::<u32>();
                } else {
                    self.blank(&child);
                    self.blocks(body, &mut child, false, false);
                }
            }
            Block::Term(tb) => self.term(tb, ctx, unit),
            Block::Code { lang, lines } => {
                let text = lines.iter().map(|l| runs_text(l)).collect::<Vec<_>>().join("\n");
                let start = self.out.lines.len();
                let t = self.add_target(TargetKind::Code { text }, start);
                self.cur_target = Some(t);
                let fill = LineOpts { fill: Some(Role::CodeBg), nowrap: true, ..Default::default() };
                let top = self.emit(ctx, Vec::new(), LineOpts { edge: Some(Edge::Top), ..fill });
                self.add_buttons(top, t, ctx, lang.as_deref(), false);
                for l in lines {
                    let mut segs = vec![Seg::new(" ", Role::Text)];
                    segs.extend(l.iter().map(|r| Seg {
                        text: r.text.replace('\t', "    "),
                        style: r.style,
                        role: Role::Text,
                        link: r.link,
                    }));
                    self.emit(ctx, segs, fill);
                }
                self.emit(ctx, Vec::new(), LineOpts { edge: Some(Edge::Bottom), ..fill });
                self.close_target(t);
            }
            Block::Figure { src, alt, caption, width } => {
                let cap = runs_text(caption);
                let t = self.add_target(TargetKind::Figure { src: src.clone(), caption: cap }, self.out.lines.len());
                self.cur_target = Some(t);
                let avail = ctx.avail();
                let size = if self.opts.images { (self.opts.image_size)(src) } else { None };
                match size {
                    Some((w, h)) if w > 0 && h > 0 => {
                        let mut cols = ((avail as f32) * width.unwrap_or(1.0).min(1.0)).round().max(10.0) as usize;
                        cols = cols.min(avail);
                        let mut rows =
                            ((cols as f32) * (h as f32) / (w as f32) / self.opts.cell_aspect).round().max(1.0) as usize;
                        if rows > self.opts.max_image_rows {
                            rows = self.opts.max_image_rows;
                            cols = ((rows as f32) * self.opts.cell_aspect * (w as f32) / (h as f32)).round().max(1.0)
                                as usize;
                            cols = cols.min(avail);
                        }
                        let col = (avail - cols) / 2;
                        let slot = self.out.images.len();
                        let first = self.out.lines.len();
                        self.out.images.push(ImageSlot { line: first, rows, cols, col, src: src.clone() });
                        for _ in 0..rows {
                            self.emit(ctx, Vec::new(), LineOpts { image: Some(slot), ..Default::default() });
                        }
                    }
                    _ => {
                        let label = if !alt.is_empty() {
                            alt.clone()
                        } else {
                            src.rsplit('/').next().unwrap_or(src).to_string()
                        };
                        self.emit(
                            ctx,
                            vec![Seg::new(format!("▣ Image: {label}  (Enter to view)"), Role::Placeholder)],
                            LineOpts::default(),
                        );
                    }
                }
                if !caption.is_empty() {
                    self.para(caption, ctx, Role::Caption);
                }
                self.close_target(t);
            }
            Block::Table(table) => self.table(table, ctx),
            Block::Math(tex) => {
                for l in tex.lines() {
                    self.emit(
                        ctx,
                        vec![Seg::new(format!("    {}", l.trim()), Role::Math)],
                        LineOpts { nowrap: true, ..Default::default() },
                    );
                }
            }
            Block::Tabset { titles, panes } => {
                for (i, pane) in panes.iter().enumerate() {
                    if i > 0 {
                        self.blank(ctx);
                    }
                    let title = titles.get(i).cloned().unwrap_or_default();
                    self.emit(
                        ctx,
                        vec![Seg::new("▍", Role::ListMarker), Seg::new(format!(" {title}"), Role::Heading(4))],
                        LineOpts::default(),
                    );
                    self.blank(ctx);
                    self.blocks(pane, ctx, false, false);
                }
            }
            Block::Rule => {
                let w = ctx.avail();
                self.emit(ctx, vec![Seg::new("─".repeat(w), Role::Rule)], LineOpts::default());
            }
            Block::Unsupported(what) => {
                self.emit(
                    ctx,
                    vec![Seg::new(
                        format!("▣ Not shown here: {what} (gx opens the page in a browser)"),
                        Role::Placeholder,
                    )],
                    LineOpts::default(),
                );
            }
        }
    }

    fn add_buttons(&mut self, line: usize, target: usize, ctx: &Ctx, label: Option<&str>, send: bool) {
        if !self.opts.buttons {
            return;
        }
        let avail = ctx.avail();
        let mut items: Vec<(&str, ButtonAction)> = vec![(" ⧉ copy ", ButtonAction::Copy)];
        if send {
            items.push((" ▶ send ", ButtonAction::Send));
        }
        let total: usize = items.iter().map(|(t, _)| t.width()).sum();
        if avail < total + 5 {
            return;
        }
        let prefix_w = self.out.lines[line].prefix_w;
        let mut segs = Vec::new();
        let mut used = 0;
        if let Some(l) = label {
            let l = format!(" {l}");
            used += l.width();
            segs.push(Seg::new(l, Role::Dim));
        }
        // Leave the last cell for the rounded corner
        let pad = avail - total - used - 1;
        segs.push(Seg::new(" ".repeat(pad), Role::Text));
        let mut col = prefix_w + used + pad;
        for (t, a) in items {
            self.out.buttons.push(Button { line, col, width: t.width(), target, action: a });
            col += t.width();
            segs.push(Seg::new(t, Role::Button));
        }
        self.out.lines[line].segs.extend(segs);
    }

    fn term(&mut self, tb: &TermBlock, ctx: &mut Ctx, unit: u32) {
        let limit = self.opts.fold_output_after;
        let longest_run = {
            let mut best = 0;
            let mut cur = 0;
            for l in &tb.lines {
                if l.kind == TermLineKind::Output {
                    cur += 1;
                    best = best.max(cur);
                } else {
                    cur = 0;
                }
            }
            best
        };
        let foldable = limit > 0 && longest_run > limit;
        let expanded = !foldable || self.opts.toggled.contains(&unit);
        let start = self.out.lines.len();
        let t = self.add_target(
            TargetKind::Term { commands: tb.commands(), output: tb.output(), transcript: tb.transcript(), foldable },
            start,
        );
        self.cur_target = Some(t);
        let fill = LineOpts { fill: Some(Role::CodeBg), nowrap: true, ..Default::default() };
        let has_commands = tb.lines.iter().any(|l| matches!(l.kind, TermLineKind::Command { .. }));
        let top = self.emit(ctx, Vec::new(), LineOpts { edge: Some(Edge::Top), ..fill });
        if has_commands {
            self.add_buttons(top, t, ctx, None, true);
        }
        let keep = (limit * 2 / 3).max(3);
        let mut run = 0;
        let mut i = 0;
        while i < tb.lines.len() {
            let l = &tb.lines[i];
            if l.kind == TermLineKind::Output {
                run += 1;
                if !expanded && run > keep {
                    // Count the rest of this run of output
                    let mut j = i;
                    while j < tb.lines.len() && tb.lines[j].kind == TermLineKind::Output {
                        j += 1;
                    }
                    let hidden = j - i;
                    if run == keep + 1 && hidden > 0 {
                        let line = self.emit(
                            ctx,
                            vec![Seg::new(format!(" … {hidden} more lines (za to show)"), Role::Placeholder)],
                            fill,
                        );
                        self.out.buttons.push(Button {
                            line,
                            col: self.out.lines[line].prefix_w,
                            width: 30,
                            target: t,
                            action: ButtonAction::Toggle,
                        });
                    }
                    i = j;
                    run = 0;
                    continue;
                }
            } else {
                run = 0;
            }
            let mut segs = vec![Seg::new(" ", Role::Text)];
            if !l.prompt.is_empty() {
                segs.push(Seg::new(l.prompt.clone(), Role::Prompt));
            }
            segs.extend(l.runs.iter().map(|r| Seg {
                text: r.text.replace('\t', "    "),
                style: r.style,
                role: Role::Text,
                link: r.link,
            }));
            if let Some(c) = &l.callout {
                segs.push(Seg::new(format!(" {c}"), Role::Marker));
            }
            self.emit(ctx, segs, fill);
            i += 1;
        }
        self.emit(ctx, Vec::new(), LineOpts { edge: Some(Edge::Bottom), ..fill });
        self.close_target(t);
    }

    fn table(&mut self, table: &Table, ctx: &mut Ctx) {
        let start = self.out.lines.len();
        let t = self.add_target(TargetKind::Table { tsv: table.to_tsv() }, start);
        self.cur_target = Some(t);
        if !table.caption.is_empty() {
            self.para(&table.caption, ctx, Role::Caption);
        }
        let n = table.columns();
        if n == 0 {
            self.close_target(t);
            return;
        }
        let avail = ctx.avail();
        // Natural and minimal width per column (cells that span columns
        // are spread over them)
        let mut natural = vec![1usize; n];
        let mut minimal = vec![1usize; n];
        for row in &table.rows {
            let mut c = 0;
            for cell in row {
                let span = cell.colspan.max(1).min(n - c.min(n - 1));
                let text = runs_text(&cell.runs);
                let nat = text.split('\n').map(|l| l.width()).max().unwrap_or(0);
                let min = text.split_whitespace().map(|w| w.width()).max().unwrap_or(0).min(24);
                if span == 1 && c < n {
                    natural[c] = natural[c].max(nat);
                    minimal[c] = minimal[c].max(min);
                }
                c += span;
            }
        }
        let overhead = 3 * n + 1;
        let budget = avail.saturating_sub(overhead);
        let nat_total: usize = natural.iter().sum();
        let min_total: usize = minimal.iter().sum();
        let widths: Vec<usize> = if nat_total <= budget {
            natural.clone()
        } else if min_total <= budget {
            let extra = budget - min_total;
            let want: usize = natural.iter().zip(&minimal).map(|(a, b)| a - b).sum();
            let mut w: Vec<usize> = minimal
                .iter()
                .zip(&natural)
                .map(|(mi, na)| mi + if want > 0 { (na - mi) * extra / want } else { 0 })
                .collect();
            // Hand out what rounding left over
            let mut left = budget - w.iter().sum::<usize>();
            for (i, wi) in w.iter_mut().enumerate() {
                if left == 0 {
                    break;
                }
                if *wi < natural[i] {
                    *wi += 1;
                    left -= 1;
                }
            }
            w
        } else {
            minimal.clone()
        };
        // Make room for cells that span columns
        let mut widths = widths;
        for row in &table.rows {
            let mut c = 0;
            for cell in row {
                let span = cell.colspan.max(1).min(n.saturating_sub(c));
                if span > 1 {
                    let need = runs_text(&cell.runs).split('\n').map(|l| l.width()).max().unwrap_or(0).min(40);
                    let have: usize = widths[c..c + span].iter().sum::<usize>() + 3 * (span - 1);
                    if need > have {
                        widths[c + span - 1] += need - have;
                    }
                }
                c += span;
            }
        }
        let nowrap = widths.iter().sum::<usize>() + overhead > avail;
        let o = LineOpts { nowrap, ..Default::default() };
        // Where each row has cell edges (between column i-1 and i)
        let edges: Vec<Vec<bool>> = table
            .rows
            .iter()
            .map(|row| {
                let mut e = vec![false; n + 1];
                let mut c = 0;
                for cell in row {
                    e[c.min(n)] = true;
                    c += cell.colspan.max(1);
                }
                e[c.min(n)] = true;
                for x in e.iter_mut().skip(c.min(n)) {
                    *x = true;
                }
                e
            })
            .collect();
        let none = vec![false; n + 1];
        let border = |above: &[bool], below: &[bool], double: bool, first: &str, last: &str| -> Vec<Seg> {
            let line = if double { "═" } else { "─" };
            let mut s = String::from(first);
            for (i, w) in widths.iter().enumerate() {
                s.push_str(&line.repeat(w + 2));
                if i + 1 == widths.len() {
                    s.push_str(last);
                } else {
                    let (u, d) = (above[i + 1], below[i + 1]);
                    s.push_str(match (u, d, double) {
                        (true, true, false) => "┼",
                        (true, false, false) => "┴",
                        (false, true, false) => "┬",
                        (true, true, true) => "╪",
                        (true, false, true) => "╧",
                        (false, true, true) => "╤",
                        (false, false, _) => line,
                    });
                }
            }
            vec![Seg::new(s, Role::TableBorder)]
        };
        let first_edges = edges.first().cloned().unwrap_or(none.clone());
        self.emit(ctx, border(&none, &first_edges, false, "┌", "┐"), o);
        let multiline = table.rows.iter().any(|r| {
            let mut c = 0;
            r.iter().any(|cell| {
                if c >= n {
                    return false;
                }
                let span = cell.colspan.max(1).min(n - c);
                let w: usize = widths[c..c + span].iter().sum::<usize>() + 3 * (span - 1);
                c += span;
                wrap(&cell.runs, w.max(1)).len() > 1
            })
        });
        for (ri, row) in table.rows.iter().enumerate() {
            // Wrap every cell
            let mut cells: Vec<(usize, Vec<Vec<Seg>>, Align, bool)> = Vec::new();
            let mut c = 0;
            for cell in row {
                if c >= n {
                    break;
                }
                let span = cell.colspan.max(1).min(n - c);
                let w: usize = widths[c..c + span].iter().sum::<usize>() + 3 * (span - 1);
                let header = cell.header || ri < table.header_rows;
                let mut lines = wrap(&cell.runs, w.max(1));
                if header {
                    for l in &mut lines {
                        for s in l.iter_mut() {
                            s.role = Role::TableHeader;
                        }
                    }
                }
                cells.push((w, lines, cell.align, header));
                c += span;
            }
            while c < n {
                cells.push((widths[c], Vec::new(), Align::Left, false));
                c += 1;
            }
            let height = cells.iter().map(|c| c.1.len()).max().unwrap_or(1).max(1);
            for li in 0..height {
                let mut segs = vec![Seg::new("│", Role::TableBorder)];
                for (w, lines, align, _) in &cells {
                    let content = lines.get(li).cloned().unwrap_or_default();
                    let cw: usize = content.iter().map(|s| s.width()).sum();
                    let pad = w.saturating_sub(cw);
                    let (lp, rp) = match align {
                        Align::Left => (0, pad),
                        Align::Right => (pad, 0),
                        Align::Center => (pad / 2, pad - pad / 2),
                    };
                    segs.push(Seg::new(" ".repeat(lp + 1), Role::Text));
                    segs.extend(content);
                    segs.push(Seg::new(" ".repeat(rp + 1), Role::Text));
                    segs.push(Seg::new("│", Role::TableBorder));
                }
                self.emit(ctx, segs, o);
            }
            let last = ri + 1 == table.rows.len();
            if !last {
                let (a, b) = (&edges[ri], &edges[ri + 1]);
                if table.header_rows > 0 && ri + 1 == table.header_rows {
                    self.emit(ctx, border(a, b, true, "╞", "╡"), o);
                } else if multiline {
                    self.emit(ctx, border(a, b, false, "├", "┤"), o);
                }
            }
        }
        let last_edges = edges.last().cloned().unwrap_or(none.clone());
        self.emit(ctx, border(&last_edges, &none, false, "└", "┘"), o);
        self.close_target(t);
    }
}

enum Tok {
    Word(Vec<Seg>),
    Space(Seg),
    Break,
}

fn push_seg(v: &mut Vec<Seg>, text: &str, style: Style, link: Option<usize>) {
    if let Some(last) = v.last_mut() {
        if last.style == style && last.link == link {
            last.text.push_str(text);
            return;
        }
    }
    v.push(Seg { text: text.to_string(), style, role: Role::Text, link });
}

fn tokens(runs: &[Run]) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut word: Vec<Seg> = Vec::new();
    for r in runs {
        let mut buf = String::new();
        for ch in r.text.chars() {
            if ch == ' ' || ch == '\n' {
                if !buf.is_empty() {
                    push_seg(&mut word, &buf, r.style, r.link);
                    buf.clear();
                }
                if !word.is_empty() {
                    toks.push(Tok::Word(std::mem::take(&mut word)));
                }
                if ch == ' ' {
                    toks.push(Tok::Space(Seg { text: " ".into(), style: r.style, role: Role::Text, link: r.link }));
                } else {
                    toks.push(Tok::Break);
                }
            } else {
                buf.push(if ch == '\u{a0}' { ' ' } else { ch });
            }
        }
        if !buf.is_empty() {
            push_seg(&mut word, &buf, r.style, r.link);
        }
    }
    if !word.is_empty() {
        toks.push(Tok::Word(word));
    }
    toks
}

/// Greedy word wrap. Words longer than the width are split.
pub fn wrap(runs: &[Run], width: usize) -> Vec<Vec<Seg>> {
    let width = width.max(1);
    let mut lines: Vec<Vec<Seg>> = Vec::new();
    let mut cur: Vec<Seg> = Vec::new();
    let mut cur_w = 0usize;
    let mut space: Option<Seg> = None;
    let flush = |cur: &mut Vec<Seg>, lines: &mut Vec<Vec<Seg>>, cur_w: &mut usize| {
        lines.push(std::mem::take(cur));
        *cur_w = 0;
    };
    for tok in tokens(runs) {
        match tok {
            Tok::Break => {
                flush(&mut cur, &mut lines, &mut cur_w);
                space = None;
            }
            Tok::Space(s) => {
                if cur_w > 0 {
                    space = Some(s);
                }
            }
            Tok::Word(segs) => {
                let w: usize = segs.iter().map(|s| s.width()).sum();
                let sp = if space.is_some() { 1 } else { 0 };
                if cur_w > 0 && cur_w + sp + w > width {
                    flush(&mut cur, &mut lines, &mut cur_w);
                    space = None;
                }
                if let Some(s) = space.take() {
                    if cur_w > 0 {
                        push_seg(&mut cur, &s.text, s.style, s.link);
                        cur_w += 1;
                    }
                }
                if w <= width {
                    for s in segs {
                        push_seg(&mut cur, &s.text, s.style, s.link);
                    }
                    cur_w += w;
                } else {
                    // Split a long word over lines
                    for s in segs {
                        for ch in s.text.chars() {
                            let cw = ch.width().unwrap_or(0);
                            if cur_w + cw > width && cur_w > 0 {
                                flush(&mut cur, &mut lines, &mut cur_w);
                            }
                            let mut b = [0u8; 4];
                            push_seg(&mut cur, ch.encode_utf8(&mut b), s.style, s.link);
                            cur_w += cw;
                        }
                    }
                }
            }
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Plain text of blocks (for table cells with block content, and the index)
pub fn plain_text(blocks: &[Block]) -> String {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Heading { runs, .. } | Block::Para(runs) => out.push(runs_text(runs)),
            Block::List { items, .. } => {
                for it in items {
                    out.push(plain_text(it));
                }
            }
            Block::DefList(items) => {
                for (t, d) in items {
                    out.push(runs_text(t));
                    out.push(plain_text(d));
                }
            }
            Block::Quote(bs) => out.push(plain_text(bs)),
            Block::Callout { title, body, .. } => {
                out.push(runs_text(title));
                out.push(plain_text(body));
            }
            Block::Term(t) => out.push(t.transcript()),
            Block::Code { lines, .. } => out.push(lines.iter().map(|l| runs_text(l)).collect::<Vec<_>>().join("\n")),
            Block::Figure { caption, .. } => out.push(runs_text(caption)),
            Block::Table(t) => out.push(t.to_tsv()),
            Block::Math(t) => out.push(t.clone()),
            Block::Tabset { panes, .. } => {
                for p in panes {
                    out.push(plain_text(p));
                }
            }
            _ => {}
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_words() {
        let runs = vec![Run::plain("the quick brown fox jumps over the lazy dog")];
        let lines: Vec<String> = wrap(&runs, 10).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!(lines, vec!["the quick", "brown fox", "jumps over", "the lazy", "dog"]);
    }

    #[test]
    fn splits_long_words() {
        let runs = vec![Run::plain("abcdefghijkl")];
        let lines: Vec<String> = wrap(&runs, 5).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!(lines, vec!["abcde", "fghij", "kl"]);
    }

    #[test]
    fn keeps_styles_across_words() {
        let runs = vec![
            Run::plain("see "),
            Run { text: "Chapter 2".into(), style: Style::default(), link: Some(0) },
            Run::plain("."),
        ];
        let lines = wrap(&runs, 80);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].iter().filter(|s| s.link == Some(0)).map(|s| s.text.as_str()).collect::<String>(),
            "Chapter 2"
        );
    }
}
