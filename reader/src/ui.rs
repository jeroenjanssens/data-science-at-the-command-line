//! Drawing: the text, the outline, images, the terminal, the status line,
//! and the overlays (popups, pickers, hints, help, dialogs).

use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style as TStyle};
use ratatui::text::{Line as TLine, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Widget};
use ratatui::Frame;
use ratatui_image::sliced::{SignedPosition, SlicedImage};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::{dialog_rect, picker_rect, App, Focus, Mode, PickerKind, ScreenLink};
use crate::keys::Action;
use crate::layout::{Edge, Layout, Line};
use crate::search;
use crate::theme::{ColorMode, Role, Theme};

pub struct LineDraw<'a> {
    pub theme: &'a Theme,
    pub hscroll: usize,
    pub cursor: bool,
    pub selected: bool,
    pub selected_link: Option<usize>,
    pub hits: &'a [(usize, usize)],
}

/// Draw one layout line; returns the links on it as (x0, x1, link)
pub fn draw_line(buf: &mut Buffer, line: &Line, x: u16, y: u16, width: u16, d: &LineDraw) -> Vec<(u16, u16, usize)> {
    let theme = d.theme;
    let mut links: Vec<(u16, u16, usize)> = Vec::new();
    let base = theme.base();
    let fill_style = line.fill.map(|r| theme.style(r, &Default::default(), false));
    let mut line_bg = None;
    if d.selected {
        line_bg = theme.selection().bg.or(Some(theme.cursor_bg()));
    } else if d.cursor {
        line_bg = Some(if line.fill.is_some() { theme.tint(0.16) } else { theme.cursor_bg() });
    }
    // Code blocks are a filled background, or a rounded border
    let border = theme.code_border && line.fill.is_some();
    let border_style = base.patch(theme.border());
    for i in 0..width {
        let Some(cell) = buf.cell_mut((x + i, y)) else { continue };
        let mut st = base;
        if let Some(fs) = fill_style {
            if (i as usize) >= line.prefix_w && !(border && line.edge.is_some()) {
                st = st.patch(fs);
            }
        }
        if let Some(bg) = line_bg {
            if (i as usize) >= line.prefix_w || line.fill.is_none() {
                st = st.bg(bg);
            }
        }
        if d.selected && theme.mode == ColorMode::Terminal {
            st = st.add_modifier(Modifier::REVERSED);
        }
        cell.set_symbol(" ");
        cell.set_style(st);
    }
    // The border sits just outside the text column, so code keeps its
    // padding and 80 columns of output still fit
    if border {
        let left = (x as usize + line.prefix_w).checked_sub(1).map(|l| l as u16);
        let right = x + width;
        let (l, m, r) = match line.edge {
            Some(Edge::Top) => ("╭", "─", "╮"),
            Some(Edge::Bottom) => ("╰", "─", "╯"),
            None => ("│", " ", "│"),
        };
        if let Some(lx) = left {
            if let Some(cell) = buf.cell_mut((lx, y)) {
                cell.set_symbol(l);
                cell.set_style(border_style);
            }
        }
        if let Some(cell) = buf.cell_mut((right, y)) {
            cell.set_symbol(r);
            cell.set_style(border_style);
        }
        if line.edge.is_some() {
            for i in line.prefix_w..width as usize {
                if let Some(cell) = buf.cell_mut((x + i as u16, y)) {
                    cell.set_symbol(m);
                    cell.set_style(border_style);
                }
            }
        }
    }
    let (min_col, max_col) = (0usize, width as usize);
    let shift = if line.nowrap { d.hscroll } else { 0 };
    let mut col = 0usize;
    let mut overflow = false;
    for seg in &line.segs {
        let mut st = theme.style(seg.role, &seg.style, seg.link.is_some());
        if d.selected_link.is_some() && seg.link == d.selected_link {
            st = st.add_modifier(Modifier::REVERSED);
        }
        for g in seg.text.graphemes(true) {
            let w = g.width();
            if w == 0 {
                continue;
            }
            let c = col;
            col += w;
            // Which screen column?
            let sc = if c >= line.prefix_w {
                if c < line.prefix_w + shift {
                    continue;
                }
                c - shift
            } else {
                c
            };
            if sc + w > max_col {
                overflow = true;
                continue;
            }
            if sc < min_col && sc >= line.prefix_w {
                continue;
            }
            // Don't cover the border with the indent before it
            if border && sc + 1 == line.prefix_w && g.trim().is_empty() {
                continue;
            }
            if border && line.edge.is_some() && sc >= line.prefix_w && g.trim().is_empty() && seg.role != Role::Button {
                continue;
            }
            let Some(cell) = buf.cell_mut((x + sc as u16, y)) else { continue };
            let mut cst = cell.style().patch(st);
            if d.hits.iter().any(|(a, b)| c >= *a && c < *b) {
                cst = cst.patch(theme.search_hit());
            }
            let sym = if g == "\u{a0}" { " " } else { g };
            cell.set_symbol(sym);
            cell.set_style(cst);
            if w == 2 {
                if let Some(next) = buf.cell_mut((x + sc as u16 + 1, y)) {
                    next.set_symbol("");
                }
            }
            if let Some(l) = seg.link {
                let sx = x + sc as u16;
                match links.last_mut() {
                    Some(last) if last.2 == l && last.1 == sx => last.1 = sx + w as u16,
                    _ => links.push((sx, sx + w as u16, l)),
                }
            }
        }
    }
    if line.nowrap && line.edge.is_none() {
        let dim = theme.dim();
        if overflow && max_col > 0 {
            if let Some(cell) = buf.cell_mut((x + max_col as u16 - 1, y)) {
                cell.set_symbol("→");
                cell.set_style(cell.style().patch(dim));
            }
        }
        if shift > 0 && col > line.prefix_w {
            if let Some(cell) = buf.cell_mut((x + min_col.max(line.prefix_w) as u16, y)) {
                cell.set_symbol("←");
                cell.set_style(cell.style().patch(dim));
            }
        }
    }
    links
}

fn fill(buf: &mut Buffer, area: Rect, style: TStyle) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.reset();
                c.set_style(style);
            }
        }
    }
}

fn put(buf: &mut Buffer, x: u16, y: u16, max_w: u16, text: &str, style: TStyle) -> u16 {
    if max_w == 0 {
        return x;
    }
    let (nx, _) = buf.set_stringn(x, y, text, max_w as usize, style);
    nx
}

fn truncate(s: &str, w: usize) -> String {
    if s.width() <= w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut cw = 0;
    for g in s.graphemes(true) {
        let gw = g.width();
        if cw + gw + 1 > w {
            break;
        }
        out.push_str(g);
        cw += gw;
    }
    out.push('…');
    out
}

impl App {
    pub fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        self.compute_geo(area);
        self.ensure_layout();
        if let Some(t) = self.geo.term {
            if let Some(tp) = self.term.as_mut() {
                tp.resize(t.width.saturating_sub(2), t.height.saturating_sub(2));
            }
        }
        let buf = f.buffer_mut();
        fill(buf, area, self.theme.base());
        self.draw_text(buf);
        self.draw_scrollbar(buf);
        if self.geo.sidebar.is_some() {
            self.draw_sidebar(buf);
        }
        if let Some(t) = self.geo.term {
            self.draw_terminal(buf, t);
        }
        self.draw_status(buf);
        // Overlays
        match &self.mode {
            Mode::Hints(_) => self.draw_hints(buf),
            Mode::Popup(_) => self.draw_popup(buf),
            Mode::Picker(_) => self.draw_picker(buf),
            Mode::Help { .. } => self.draw_help(buf),
            Mode::Dialog(_) => self.draw_dialog(buf),
            Mode::Image { .. } => self.draw_image_full(buf),
            _ => {}
        }
    }

    fn draw_text(&mut self, buf: &mut Buffer) {
        let t = self.geo.text;
        let h = t.height as usize;
        self.screen_links.clear();
        let visual = match &self.mode {
            Mode::Visual { anchor } => Some((*anchor.min(&self.cursor), *anchor.max(&self.cursor))),
            _ => None,
        };
        let mut hits_by_line: std::collections::HashMap<usize, Vec<(usize, usize)>> = Default::default();
        if let Some(s) = &self.search {
            for (l, a, b) in &s.hits {
                if *l >= self.top && *l < self.top + h {
                    hits_by_line.entry(*l).or_default().push((*a, *b));
                }
            }
        }
        let show_cursor = self.focus == Focus::Text || matches!(self.mode, Mode::Visual { .. });
        let empty = Vec::new();
        for row in 0..h {
            let i = self.top + row;
            let Some(line) = self.layout.lines.get(i) else { break };
            let y = t.y + row as u16;
            let d = LineDraw {
                theme: &self.theme,
                hscroll: self.hscroll,
                cursor: show_cursor && i == self.cursor && line.image.is_none(),
                selected: visual.is_some_and(|(a, b)| i >= a && i <= b),
                selected_link: self.selected_link.filter(|(l, _)| *l == i).map(|(_, k)| k),
                hits: hits_by_line.get(&i).unwrap_or(&empty),
            };
            for (x0, x1, link) in draw_line(buf, line, t.x, y, t.width, &d) {
                self.screen_links.push(ScreenLink { y, x0, x1, link, line: i });
            }
        }
        if self.layout.lines.is_empty() {
            put(buf, t.x, t.y + 1, t.width, "This page is empty.", self.theme.dim());
        }
        self.draw_images(buf);
    }

    fn draw_images(&mut self, buf: &mut Buffer) {
        if !self.images_on || !self.images.enabled() {
            return;
        }
        let t = self.geo.text;
        let h = t.height as usize;
        let slots: Vec<_> = self
            .layout
            .images
            .iter()
            .filter(|s| s.line + s.rows > self.top && s.line < self.top + h)
            .cloned()
            .collect();
        // Sixel and iTerm2 images stay on screen until something is drawn
        // over them, so redraw everything when they move
        let spots: Vec<(String, i16)> =
            slots.iter().map(|s| (s.src.clone(), s.line as i16 - self.top as i16)).collect();
        if spots != self.image_spots {
            let pixels = self.images.picker.as_ref().is_some_and(|p| {
                matches!(
                    p.protocol_type(),
                    ratatui_image::picker::ProtocolType::Sixel | ratatui_image::picker::ProtocolType::Iterm2
                )
            });
            if pixels && !self.image_spots.is_empty() {
                self.needs_clear = true;
            }
            self.image_spots = spots;
        }
        for s in slots {
            let prefix_w = self.layout.lines.get(s.line).map(|l| l.prefix_w).unwrap_or(0);
            let x_rel = (prefix_w + s.col) as i16;
            let y_rel = s.line as i16 - self.top as i16;
            if x_rel as u16 >= t.width {
                continue;
            }
            if self.images.decoded(&s.src).is_some() {
                if let Some(proto) = self.images.protocol(&s.src, s.cols as u16, s.rows as u16) {
                    SlicedImage::new(proto, SignedPosition::from((x_rel, y_rel))).render(t, buf);
                    continue;
                }
            }
            let msg = if self.images.failed(&s.src) {
                "▣ This image can't be shown here (Enter opens it)"
            } else {
                self.images.request(&s.src, &self.tx, crate::app::Msg::Image);
                "▣ Loading image…"
            };
            // A frame where the image will be
            let dim = self.theme.dim();
            for r in 0..s.rows {
                let line = s.line + r;
                if line < self.top || line >= self.top + h {
                    continue;
                }
                let y = t.y + (line - self.top) as u16;
                let x = t.x + x_rel as u16;
                let w = (s.cols as u16).min(t.width - x_rel as u16);
                let text = if r == 0 {
                    format!("┌{}┐", "─".repeat(w.saturating_sub(2) as usize))
                } else if r + 1 == s.rows {
                    format!("└{}┘", "─".repeat(w.saturating_sub(2) as usize))
                } else if r == s.rows / 2 {
                    let m = truncate(msg, w.saturating_sub(4) as usize);
                    let pad = (w as usize).saturating_sub(2 + m.width());
                    format!("│{}{}{}│", " ".repeat(pad / 2), m, " ".repeat(pad - pad / 2))
                } else {
                    format!("│{}│", " ".repeat(w.saturating_sub(2) as usize))
                };
                put(buf, x, y, w, &text, dim);
            }
        }
    }

    fn draw_scrollbar(&self, buf: &mut Buffer) {
        let Some(sb) = self.geo.scrollbar else { return };
        let n = self.layout.lines.len();
        let h = sb.height as usize;
        if n <= h || h == 0 {
            return;
        }
        let thumb = ((h * h) / n).max(1);
        let pos = ((self.top as f32 / (n - h) as f32) * (h - thumb) as f32).round() as usize;
        let dim = self.theme.dim();
        for i in 0..h {
            let (sym, st) = if i >= pos && i < pos + thumb {
                ("┃", TStyle::default().fg(self.theme.accent()))
            } else {
                ("│", dim)
            };
            if let Some(c) = buf.cell_mut((sb.x, sb.y + i as u16)) {
                c.set_symbol(sym);
                c.set_style(self.theme.base().patch(st));
            }
        }
    }

    fn draw_sidebar(&mut self, buf: &mut Buffer) {
        let Some(s) = self.geo.sidebar else { return };
        let theme = &self.theme;
        let bg = if self.geo.sidebar_overlay { theme.base().bg(theme.tint(0.05)) } else { theme.base() };
        fill(buf, s, bg);
        // Border
        for y in s.y..s.y + s.height {
            if let Some(c) = buf.cell_mut((s.x + s.width - 1, y)) {
                c.set_symbol("│");
                c.set_style(bg.patch(theme.border()));
            }
        }
        let w = s.width.saturating_sub(2);
        let title = truncate(&self.book.info.title, w as usize - 1);
        put(buf, s.x + 1, s.y, w, &title, bg.add_modifier(Modifier::BOLD));
        let current = self.sidebar_current();
        let rows = s.height.saturating_sub(1) as usize;
        let focus = self.focus == Focus::Sidebar;
        let anchor = if focus { self.sidebar_sel } else { current };
        if anchor < self.sidebar_scroll {
            self.sidebar_scroll = anchor;
        }
        if anchor >= self.sidebar_scroll + rows {
            self.sidebar_scroll = anchor + 1 - rows;
        }
        self.sidebar_scroll =
            self.sidebar_scroll.min(self.sidebar_items.len().saturating_sub(rows.min(self.sidebar_items.len())));
        let key = self.book.source.key();
        let visited = self.state.books.get(&key).map(|b| b.visited.clone()).unwrap_or_default();
        for (row, (i, it)) in self.sidebar_items.iter().enumerate().skip(self.sidebar_scroll).take(rows).enumerate() {
            let y = s.y + 1 + row as u16;
            let indent = it.depth as usize * 2;
            let mut st = bg;
            let mut marker = " ";
            if it.is_part {
                st = st.patch(theme.dim()).add_modifier(Modifier::BOLD);
            } else if it.depth == 0 && it.current {
                st = st.fg(theme.accent()).add_modifier(Modifier::BOLD);
            } else if it.depth > 0 {
                st = st.patch(theme.dim());
            }
            let read = it.depth == 0 && !it.current && it.href.as_ref().is_some_and(|h| visited.contains(h));
            if i == current {
                marker = "▸";
                if it.depth > 0 {
                    st = bg.fg(theme.accent());
                }
            }
            if focus && i == self.sidebar_sel {
                st = st.patch(theme.selection());
                if theme.mode == ColorMode::Book {
                    st = st.bg(theme.tint(0.2));
                }
            }
            let room = (w as usize).saturating_sub(indent + if read { 4 } else { 2 });
            let label = truncate(&it.label, room);
            let text = format!("{marker}{}{label}", " ".repeat(indent));
            let text_w = text.width();
            put(buf, s.x, y, w + 1, &text, st);
            if read {
                // Chapters you've opened
                put(buf, s.x + text_w as u16 + 1, y, 1, "✓", st.patch(theme.dim()));
            }
            if focus && i == self.sidebar_sel {
                let pad = (w as usize + 1).saturating_sub(text_w);
                put(buf, s.x + text_w as u16, y, pad as u16, &" ".repeat(pad), st);
            }
        }
    }

    fn draw_terminal(&mut self, buf: &mut Buffer, area: Rect) {
        let focused = self.focus == Focus::Terminal;
        let Some(tp) = self.term.as_ref() else { return };
        let title = format!(
            " {} {}",
            tp.title,
            if focused { "· Ctrl-w w: back to the book " } else { "· Ctrl-w w: type here " }
        );
        let border_style = if focused {
            self.theme.base().fg(self.theme.accent())
        } else {
            self.theme.base().patch(self.theme.border())
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .title(Span::styled(title, border_style))
            .border_style(border_style)
            .style(self.theme.base());
        let inner = block.inner(area);
        block.render(area, buf);
        tp.render(inner, buf, &self.theme, focused);
        if tp.scroll > 0 {
            put(
                buf,
                inner.x + inner.width.saturating_sub(14),
                inner.y,
                14,
                &format!(" ↑ {} lines ", tp.scroll),
                self.theme.status(),
            );
        }
    }

    fn draw_status(&self, buf: &mut Buffer) {
        let s = self.geo.status;
        let st = self.theme.status();
        fill(buf, s, st);
        let w = s.width as usize;
        // Input lines take the whole status line
        match &self.mode {
            Mode::Search { input, .. } => {
                let n = self.search.as_ref().map(|s| s.hits.len()).unwrap_or(0);
                let right = if input.is_empty() { String::new() } else { format!("{n} matches ") };
                put(buf, s.x, s.y, s.width, &format!("/{input}▏"), st);
                put(buf, s.x + (w.saturating_sub(right.width())) as u16, s.y, right.width() as u16, &right, st);
                return;
            }
            Mode::Command { input } => {
                put(buf, s.x, s.y, s.width, &format!(":{input}▏"), st);
                return;
            }
            Mode::Hints(h) => {
                let what = match h.purpose {
                    crate::app::HintPurpose::OpenLink => "open",
                    crate::app::HintPurpose::CopyUrl => "copy its URL",
                    crate::app::HintPurpose::Copy => "copy",
                    crate::app::HintPurpose::Send { run: false } => "send",
                    crate::app::HintPurpose::Send { run: true } => "run",
                };
                put(buf, s.x, s.y, s.width, &format!(" Type a label to {what} · Esc cancels   {}", h.typed), st);
                return;
            }
            Mode::Mark { set } => {
                put(
                    buf,
                    s.x,
                    s.y,
                    s.width,
                    if *set { " Mark: type a letter" } else { " Go to mark: type a letter (' goes back)" },
                    st,
                );
                return;
            }
            _ => {}
        }
        let pct = {
            let n = self.layout.lines.len().max(1);
            let h = self.view_h();
            if n <= h {
                "All".to_string()
            } else if self.top == 0 {
                "Top".to_string()
            } else if self.top + h >= n {
                "Bot".to_string()
            } else {
                format!("{}%", (self.top + h) * 100 / n)
            }
        };
        let mut right = Vec::new();
        if !self.pending.is_empty() || self.count.is_some() {
            let c = self.count.map(|c| c.to_string()).unwrap_or_default();
            right.push(format!("{c}{}", self.pending.join("")));
        }
        if matches!(self.mode, Mode::Visual { .. }) {
            right.push("VISUAL (y copies)".into());
        }
        if let Some(sr) = &self.search {
            right.push(format!("/{} ({})", truncate(&sr.pattern, 16), sr.hits.len()));
        }
        right.push(format!("▶ {}", self.target_label()));
        right.push(match self.theme.mode {
            ColorMode::Terminal => "term".into(),
            ColorMode::Book => {
                if self.theme.dark {
                    "book·dark".into()
                } else {
                    "book·light".into()
                }
            }
        });
        if let Some(i) = self.book.index_of(&self.page.href) {
            right.push(format!("{}/{}", i + 1, self.book.order.len()));
        }
        right.push(pct);
        let right = format!("{} ", right.join("  "));
        let rw = right.width();
        let left = match &self.toast {
            Some((t, at)) if at.elapsed() < Duration::from_millis(3500) => format!(" {t}"),
            _ => {
                let chapter = self.book.label(&self.page.href);
                let section = self.layout.heading_at(self.cursor).and_then(|h| {
                    let h = &self.layout.headings[h];
                    (h.level > 1).then(|| match &h.number {
                        Some(n) => format!("{n} {}", h.title),
                        None => h.title.clone(),
                    })
                });
                match section {
                    Some(sec) => format!(" {chapter} › {sec}"),
                    None => format!(" {chapter}"),
                }
            }
        };
        let lw = w.saturating_sub(rw + 1);
        put(buf, s.x, s.y, lw as u16, &truncate(&left, lw), st);
        put(
            buf,
            s.x + (w.saturating_sub(rw)) as u16,
            s.y,
            rw as u16,
            &right,
            st.patch(self.theme.dim()).bg(self.theme.tint(0.14)),
        );
    }

    fn draw_hints(&self, buf: &mut Buffer) {
        let Mode::Hints(h) = &self.mode else { return };
        let st = self.theme.hint_label();
        for l in &h.labels {
            if !l.label.starts_with(&h.typed) {
                continue;
            }
            let rest = &l.label[h.typed.len()..];
            let x = put(buf, l.x, l.y, h.typed.len() as u16, &h.typed, st.add_modifier(Modifier::DIM));
            put(buf, x, l.y, rest.len() as u16, rest, st);
        }
    }

    fn popup_box(&self, buf: &mut Buffer, area: Rect, title: &str, footer: &str) -> Rect {
        Clear.render(area, buf);
        let base = self.theme.base().bg(match self.theme.mode {
            ColorMode::Terminal => ratatui::style::Color::Reset,
            ColorMode::Book => self.theme.tint(0.04),
        });
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(base.fg(self.theme.accent()))
            .title(Span::styled(title.to_string(), base.fg(self.theme.accent()).add_modifier(Modifier::BOLD)))
            .title_bottom(TLine::from(Span::styled(footer.to_string(), base.patch(self.theme.dim()))).right_aligned())
            .style(base);
        let inner = block.inner(area);
        block.render(area, buf);
        inner
    }

    fn draw_popup(&self, buf: &mut Buffer) {
        let Mode::Popup(p) = &self.mode else { return };
        let f = self.geo.frame;
        let content_w = if p.wide {
            f.width.saturating_sub(4)
        } else {
            (p.layout.lines.iter().map(|l| l.width()).max().unwrap_or(20) as u16 + 2).min(f.width.saturating_sub(4))
        };
        let w = (content_w + 2).max(30).min(f.width);
        let max_h = f.height.saturating_sub(4);
        let h = ((p.layout.lines.len() as u16) + 2).min(max_h).max(3);
        // Below the cursor if there's room, otherwise centered
        let cy = self.geo.text.y + self.cursor.saturating_sub(self.top) as u16;
        let y = if !p.wide && cy + 1 + h <= f.height.saturating_sub(1) {
            cy + 1
        } else {
            f.y + (f.height.saturating_sub(h)) / 3
        };
        let x = if p.wide { f.x + (f.width - w) / 2 } else { self.geo.text.x.min(f.width.saturating_sub(w)) };
        let area = Rect { x, y, width: w, height: h };
        let footer =
            if p.goto.is_some() { " Enter: go there · y: copy · Esc: close " } else { " y: copy · Esc: close " };
        let inner = self.popup_box(buf, area, &p.title, footer);
        let theme = &self.theme;
        for row in 0..inner.height as usize {
            let Some(line) = p.layout.lines.get(p.scroll + row) else { break };
            let d =
                LineDraw { theme, hscroll: p.hscroll, cursor: false, selected: false, selected_link: None, hits: &[] };
            let mut line = line.clone();
            if p.wide {
                line.nowrap = true;
            }
            draw_line(buf, &line, inner.x + 1, inner.y + row as u16, inner.width.saturating_sub(2), &d);
        }
        if p.layout.lines.len() > inner.height as usize {
            let more = p.layout.lines.len() - inner.height as usize - p.scroll.min(p.layout.lines.len());
            if more > 0 && p.scroll + (inner.height as usize) < p.layout.lines.len() {
                put(
                    buf,
                    area.x + 2,
                    area.y + area.height - 1,
                    20,
                    &format!(" ↓ {more} more "),
                    theme.base().patch(theme.dim()),
                );
            }
        }
    }

    fn draw_picker(&mut self, buf: &mut Buffer) {
        let geo = self.geo.clone();
        let theme = self.theme.clone();
        let loaded = self.book.parsed.len();
        let total = self.book.order.len();
        let Mode::Picker(p) = &mut self.mode else { return };
        let area = picker_rect(&geo);
        let footer = " ↑↓ choose · Enter go · Esc close ";
        let inner = {
            Clear.render(area, buf);
            let base = theme.base();
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(base.fg(theme.accent()))
                .title(Span::styled(p.title.clone(), base.fg(theme.accent()).add_modifier(Modifier::BOLD)))
                .title_bottom(TLine::from(Span::styled(footer, base.patch(theme.dim()))).right_aligned())
                .style(base);
            let inner = block.inner(area);
            block.render(area, buf);
            inner
        };
        let base = theme.base();
        let x = put(buf, inner.x + 1, inner.y, inner.width, "› ", base.fg(theme.accent()).add_modifier(Modifier::BOLD));
        let x = put(buf, x, inner.y, inner.width.saturating_sub(x - inner.x), &p.input, base);
        put(buf, x, inner.y, 1, "▏", base.fg(theme.accent()));
        let visible = App::filtered_items(p);
        let info = if p.kind == PickerKind::Find {
            if p.input.trim().is_empty() {
                if loaded < total {
                    format!("indexing {loaded}/{total} ")
                } else {
                    "type to search ".to_string()
                }
            } else {
                format!("{} results ", visible.len())
            }
        } else {
            format!("{} ", visible.len())
        };
        put(
            buf,
            inner.x + inner.width.saturating_sub(info.width() as u16),
            inner.y,
            info.width() as u16,
            &info,
            base.patch(theme.dim()),
        );
        put(buf, inner.x, inner.y + 1, inner.width, &"─".repeat(inner.width as usize), base.patch(theme.border()));
        let rows = inner.height.saturating_sub(2) as usize;
        let per = if matches!(p.kind, PickerKind::Find | PickerKind::Library) { 2 } else { 1 };
        let fits = (rows / per).max(1);
        if p.selected < p.scroll {
            p.scroll = p.selected;
        }
        if p.selected >= p.scroll + fits {
            p.scroll = p.selected + 1 - fits;
        }
        let tw = inner.width.saturating_sub(4) as usize;
        for (row, idx) in visible.iter().skip(p.scroll).take(fits).enumerate() {
            let it = &p.items[*idx];
            let y = inner.y + 2 + (row * per) as u16;
            let sel = p.scroll + row == p.selected;
            let mut st = base;
            if sel {
                st = st.bg(theme.tint(0.18));
                if theme.mode == ColorMode::Terminal {
                    st = st.add_modifier(Modifier::BOLD);
                }
                for k in 0..per {
                    put(buf, inner.x, y + k as u16, inner.width, &" ".repeat(inner.width as usize), st);
                }
            }
            let x = put(buf, inner.x + 1, y, 2, &it.icon, st.fg(theme.accent()));
            let text = if p.kind == PickerKind::Find {
                search::snippet(&it.text, &p.input, tw)
            } else {
                truncate(&it.text, tw)
            };
            // Bold the matching words
            let words: Vec<String> = p
                .input
                .trim_start_matches(['#', '$', '@', '!', '^'])
                .split_whitespace()
                .map(|w| w.to_lowercase())
                .collect();
            let mut cx = x + 1;
            let lower = text.to_lowercase();
            let mut marks = vec![false; text.len()];
            for w in &words {
                let mut start = 0;
                while let Some(pos) = lower.get(start..).and_then(|s| s.find(w.as_str())) {
                    let b = start + pos;
                    for m in marks.iter_mut().skip(b).take(w.len()) {
                        *m = true;
                    }
                    start = b + w.len().max(1);
                }
            }
            if lower.len() != text.len() {
                marks = vec![false; text.len()];
            }
            for (bi, g) in text.grapheme_indices(true) {
                let gst = if marks.get(bi).copied().unwrap_or(false) {
                    st.fg(theme.accent()).add_modifier(Modifier::BOLD)
                } else {
                    st
                };
                cx = put(buf, cx, y, (inner.x + inner.width).saturating_sub(cx), g, gst);
            }
            if per == 2 {
                put(
                    buf,
                    inner.x + 3,
                    y + 1,
                    inner.width.saturating_sub(4),
                    &truncate(&it.detail, tw),
                    st.patch(theme.dim()),
                );
            } else if !it.detail.is_empty() {
                let dw = it.detail.width() as u16;
                put(buf, inner.x + inner.width.saturating_sub(dw + 1), y, dw, &it.detail, st.patch(theme.dim()));
            }
        }
        if visible.is_empty() && !p.input.trim().is_empty() {
            put(buf, inner.x + 2, inner.y + 3, inner.width, "No results", base.patch(theme.dim()));
        }
    }

    pub fn help_lines(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let groups: &[(&str, &[Action])] = &[
            (
                "Moving",
                &[
                    Action::Down,
                    Action::Up,
                    Action::HalfDown,
                    Action::HalfUp,
                    Action::PageDown,
                    Action::PageUp,
                    Action::ScrollDown,
                    Action::ScrollUp,
                    Action::Top,
                    Action::Bottom,
                    Action::Percent,
                    Action::ScreenTop,
                    Action::ScreenMiddle,
                    Action::ScreenBottom,
                    Action::Center,
                    Action::CursorTop,
                    Action::CursorBottom,
                    Action::NextPara,
                    Action::PrevPara,
                    Action::NextSection,
                    Action::PrevSection,
                    Action::NextBlock,
                    Action::PrevBlock,
                    Action::NextFigure,
                    Action::PrevFigure,
                    Action::NextChapter,
                    Action::PrevChapter,
                    Action::ScrollLeft,
                    Action::ScrollRight,
                ],
            ),
            (
                "Searching",
                &[
                    Action::Search,
                    Action::SearchNext,
                    Action::SearchPrev,
                    Action::SearchWord,
                    Action::Find,
                    Action::Chapters,
                    Action::OpenBook,
                ],
            ),
            (
                "Links and references",
                &[
                    Action::Open,
                    Action::LinkHints,
                    Action::CopyUrlHints,
                    Action::NextLink,
                    Action::PrevLink,
                    Action::Peek,
                    Action::Back,
                    Action::Forward,
                    Action::OpenWeb,
                ],
            ),
            (
                "Copying and running commands",
                &[
                    Action::YankCommands,
                    Action::YankOutput,
                    Action::YankBlock,
                    Action::YankLine,
                    Action::CopyHints,
                    Action::Visual,
                    Action::Send,
                    Action::SendRun,
                    Action::ChooseTarget,
                    Action::ToggleTerminal,
                    Action::FocusTerminal,
                ],
            ),
            ("Folding", &[Action::FoldToggle, Action::FoldOpen, Action::FoldClose, Action::FoldAll, Action::UnfoldAll]),
            ("Marks and bookmarks", &[Action::SetMark, Action::GotoMark, Action::Bookmark, Action::Bookmarks]),
            (
                "Looks",
                &[
                    Action::ToggleSidebar,
                    Action::FocusSidebar,
                    Action::ToggleColors,
                    Action::ToggleDark,
                    Action::ToggleImages,
                    Action::ToggleCodeStyle,
                    Action::ToggleMouse,
                    Action::WiderText,
                    Action::NarrowerText,
                ],
            ),
            ("Other", &[Action::Command, Action::Help, Action::Quit]),
        ];
        for (title, actions) in groups {
            out.push((format!("# {title}"), String::new()));
            for a in *actions {
                let keys = self.keymap.keys_for(*a);
                if keys.is_empty() {
                    continue;
                }
                out.push((keys.join(", "), a.help().to_string()));
            }
            out.push((String::new(), String::new()));
        }
        out.push(("# Mouse".into(), String::new()));
        for (k, v) in [
            ("Wheel", "Scroll (the text, the outline, or the terminal)"),
            ("Click", "Follow a link, fold a heading, open a figure, use ⧉ copy and ▶ send"),
            ("Drag", "Select lines and copy them; resize the outline and the terminal"),
            ("Right click", "Copy the commands of a block"),
            ("Shift-drag", "Let the terminal select text (or turn the mouse off)"),
        ] {
            out.push((k.into(), v.into()));
        }
        out.push((String::new(), String::new()));
        out.push(("# Commands (:)".into(), String::new()));
        for (k, v) in [
            (":5  :chapter scrubbing", "Open a chapter by number or name"),
            (":tool jq", "Look up a tool"),
            (":open https://r4ds.hadley.nz/", "Open another book (a URL or a path)"),
            (":find text", "Search the whole book"),
            (":colors book|terminal  :light  :dark", "Colors"),
            (":code border|fill", "Code blocks with a border or a background"),
            (":target tmux|terminal|clipboard", "Where commands go"),
            (":run docker|local", "What the terminal runs"),
            (":width 100  :set fold=20  :set mouse=off", "Settings"),
            (":fold  :unfold  :bookmarks  :web  :q", ""),
        ] {
            out.push((k.into(), v.into()));
        }
        out.push((String::new(), String::new()));
        out.push(("# Terminal".into(), String::new()));
        for (k, v) in [
            ("Ctrl-w w", "Switch between the book and the terminal"),
            ("Ctrl-w .", "Send Ctrl-w to the terminal"),
            ("Ctrl-w c", "Close the terminal"),
            ("Shift-PageUp", "Scroll back"),
        ] {
            out.push((k.into(), v.into()));
        }
        out
    }

    fn draw_help(&mut self, buf: &mut Buffer) {
        let lines = self.help_lines();
        let f = self.geo.frame;
        let w = f.width.saturating_sub(4).min(96);
        let h = f.height.saturating_sub(2);
        let area = Rect { x: f.x + (f.width - w) / 2, y: f.y + 1, width: w, height: h };
        let inner = self.popup_box(buf, area, " Keys ", " j/k scroll · Esc close ");
        let rows = inner.height as usize;
        let max = lines.len().saturating_sub(rows);
        if let Mode::Help { scroll } = &mut self.mode {
            *scroll = (*scroll).min(max);
        }
        let scroll = if let Mode::Help { scroll } = &self.mode { *scroll } else { 0 };
        let kw = 26u16.min(inner.width / 2);
        let base = self.theme.base();
        for (row, (k, v)) in lines.iter().skip(scroll).take(rows).enumerate() {
            let y = inner.y + row as u16;
            if let Some(t) = k.strip_prefix("# ") {
                put(buf, inner.x + 1, y, inner.width, t, base.fg(self.theme.accent()).add_modifier(Modifier::BOLD));
                continue;
            }
            put(buf, inner.x + 2, y, kw, &truncate(k, kw as usize - 1), base.add_modifier(Modifier::BOLD));
            put(buf, inner.x + 2 + kw, y, inner.width.saturating_sub(kw + 3), v, base);
        }
    }

    fn draw_dialog(&self, buf: &mut Buffer) {
        let Mode::Dialog(d) = &self.mode else { return };
        let area = dialog_rect(&self.geo, d);
        let inner = self.popup_box(buf, area, &format!(" {} ", d.title), " ↑↓ choose · Enter ok · Esc cancel ");
        let base = self.theme.base();
        let mut y = inner.y;
        for l in &d.lines {
            put(buf, inner.x + 1, y, inner.width.saturating_sub(2), l, base);
            y += 1;
        }
        y += 1;
        for (i, (label, _)) in d.options.iter().enumerate() {
            let sel = i == d.selected;
            let st = if sel { base.bg(self.theme.tint(0.18)).add_modifier(Modifier::BOLD) } else { base };
            let text = format!(" {} {}. {label}", if sel { "▸" } else { " " }, i + 1);
            put(buf, inner.x, y, inner.width, &format!("{text:<w$}", w = inner.width as usize), st);
            y += 1;
        }
    }

    fn draw_image_full(&mut self, buf: &mut Buffer) {
        let Mode::Image { src } = &self.mode else { return };
        let src = src.clone();
        let f = self.geo.frame;
        fill(buf, f, self.theme.base());
        let footer = " o: open in a viewer · y: copy the path · any other key: close ";
        put(buf, f.x + 1, f.y + f.height - 1, f.width, footer, self.theme.dim());
        let avail =
            Rect { x: f.x + 1, y: f.y + 1, width: f.width.saturating_sub(2), height: f.height.saturating_sub(3) };
        let Some((w, h)) = self.images.dims(&src) else {
            put(buf, avail.x, avail.y, avail.width, "This image can't be shown here.", self.theme.dim());
            return;
        };
        let aspect = self.images.cell_aspect();
        let mut cols = avail.width as f32;
        let mut rows = cols * h as f32 / w as f32 / aspect;
        if rows > avail.height as f32 {
            rows = avail.height as f32;
            cols = rows * aspect * w as f32 / h as f32;
        }
        let (cols, rows) = (cols.floor().max(1.0) as u16, rows.floor().max(1.0) as u16);
        let x = (avail.width - cols) / 2;
        let y = (avail.height - rows) / 2;
        if self.images.decoded(&src).is_none() {
            self.images.request(&src, &self.tx, crate::app::Msg::Image);
            put(buf, avail.x, avail.y, avail.width, "Loading…", self.theme.dim());
            return;
        }
        if let Some(proto) = self.images.protocol(&src, cols, rows) {
            SlicedImage::new(proto, SignedPosition::from((x as i16, y as i16))).render(avail, buf);
        }
    }
}

/// The layout as text with ANSI colors (for `dsatcl cat`)
pub fn ansi(layout: &Layout, theme: &Theme, color: bool) -> String {
    let mut out = String::new();
    for line in &layout.lines {
        let mut s = String::new();
        let fill = line.fill.map(|r| theme.style(r, &Default::default(), false));
        if theme.code_border && line.fill.is_some() {
            let segs_text: String = line.segs.iter().map(|s| s.text.as_str()).collect();
            // The border replaces the last column of the indent, if any
            let keep = line.prefix_w.saturating_sub(1);
            let prefix: String = segs_text.chars().take(keep).collect();
            let w = layout.width.saturating_sub(line.prefix_w);
            let dim = |t: &str| if color { format!("{}{t}\x1b[0m", sgr(theme.border())) } else { t.to_string() };
            s.push_str(&prefix);
            match line.edge {
                Some(Edge::Top) => s.push_str(&dim(&format!("╭{}╮", "─".repeat(w)))),
                Some(Edge::Bottom) => s.push_str(&dim(&format!("╰{}╯", "─".repeat(w)))),
                None => {
                    s.push_str(&dim("│"));
                    let mut used = 0;
                    let mut col = 0;
                    for seg in &line.segs {
                        if col < line.prefix_w {
                            col += seg.width();
                            continue;
                        }
                        let text = seg.text.replace('\u{a0}', " ");
                        used += text.width();
                        if color {
                            let st = theme.style(seg.role, &seg.style, seg.link.is_some());
                            s.push_str(&sgr(fill.map(|f| f.patch(st)).unwrap_or(st)));
                            s.push_str(&text);
                            s.push_str("\x1b[0m");
                        } else {
                            s.push_str(&text);
                        }
                    }
                    let pad = " ".repeat(w.saturating_sub(used));
                    match (color, fill) {
                        (true, Some(f)) => s.push_str(&format!("{}{pad}\x1b[0m", sgr(f))),
                        _ => s.push_str(&pad),
                    }
                    s.push_str(&dim("│"));
                }
            }
            out.push_str(&s);
            out.push('\n');
            continue;
        }
        for seg in &line.segs {
            let mut st = theme.style(seg.role, &seg.style, seg.link.is_some());
            if let Some(f) = fill {
                st = f.patch(st);
            }
            let text = seg.text.replace('\u{a0}', " ");
            if color {
                s.push_str(&sgr(st));
                s.push_str(&text);
                s.push_str("\x1b[0m");
            } else {
                s.push_str(&text);
            }
        }
        if color && fill.is_some() {
            let w = line.width();
            let pad = layout.width.saturating_sub(w);
            if pad > 0 {
                s.push_str(&sgr(fill.unwrap()));
                s.push_str(&" ".repeat(pad));
                s.push_str("\x1b[0m");
            }
        }
        if line.image.is_some() {
            continue;
        }
        out.push_str(s.trim_end_matches(' '));
        out.push('\n');
    }
    out
}

pub fn sgr(st: TStyle) -> String {
    use ratatui::style::Color as C;
    let mut codes: Vec<String> = Vec::new();
    let m = st.add_modifier;
    if m.contains(Modifier::BOLD) {
        codes.push("1".into());
    }
    if m.contains(Modifier::DIM) {
        codes.push("2".into());
    }
    if m.contains(Modifier::ITALIC) {
        codes.push("3".into());
    }
    if m.contains(Modifier::UNDERLINED) {
        codes.push("4".into());
    }
    if m.contains(Modifier::REVERSED) {
        codes.push("7".into());
    }
    if m.contains(Modifier::CROSSED_OUT) {
        codes.push("9".into());
    }
    let color = |c: C, fg: bool| -> Option<String> {
        let base = if fg { 38 } else { 48 };
        match c {
            C::Reset => None,
            C::Indexed(i) if i < 8 => Some(format!("{}", if fg { 30 } else { 40 } + i as u32)),
            C::Indexed(i) if i < 16 => Some(format!("{}", if fg { 90 } else { 100 } + (i - 8) as u32)),
            C::Indexed(i) => Some(format!("{base};5;{i}")),
            C::Rgb(r, g, b) => Some(format!("{base};2;{r};{g};{b}")),
            C::Black => Some(format!("{}", if fg { 30 } else { 40 })),
            other => {
                let i = match other {
                    C::Red => 1,
                    C::Green => 2,
                    C::Yellow => 3,
                    C::Blue => 4,
                    C::Magenta => 5,
                    C::Cyan => 6,
                    C::Gray => 7,
                    C::DarkGray => 8,
                    C::LightRed => 9,
                    C::LightGreen => 10,
                    C::LightYellow => 11,
                    C::LightBlue => 12,
                    C::LightMagenta => 13,
                    C::LightCyan => 14,
                    C::White => 15,
                    _ => return None,
                };
                Some(format!("{base};5;{i}"))
            }
        }
    };
    if let Some(c) = st.fg.and_then(|c| color(c, true)) {
        codes.push(c);
    }
    if let Some(c) = st.bg.and_then(|c| color(c, false)) {
        codes.push(c);
    }
    if codes.is_empty() {
        String::new()
    } else {
        format!("\x1b[{}m", codes.join(";"))
    }
}

/// Make links clickable: write OSC 8 around the link text after a frame
pub fn hyperlinks(
    out: &mut impl std::io::Write,
    buf: &Buffer,
    links: &[(u16, u16, u16, String)],
) -> std::io::Result<()> {
    for (y, x0, x1, url) in links {
        if url.is_empty() || url.contains('\x1b') {
            continue;
        }
        write!(out, "\x1b[{};{}H\x1b]8;;{}\x1b\\", y + 1, x0 + 1, url)?;
        let mut x = *x0;
        while x < *x1 {
            let Some(cell) = buf.cell((x, *y)) else { break };
            let st = cell.style();
            write!(out, "\x1b[0m{}{}", sgr(st), cell.symbol())?;
            x += cell.symbol().width().max(1) as u16;
        }
        write!(out, "\x1b]8;;\x1b\\\x1b[0m")?;
    }
    Ok(())
}
