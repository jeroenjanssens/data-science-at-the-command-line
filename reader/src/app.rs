//! The application: state, navigation, and actions. Drawing is in `ui.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::book::Book;
use crate::clipboard;
use crate::config::{Bookmark, Config, Location, RunIn, SendTo, State};
use crate::images::{ImageMsg, Images};
use crate::keys::{key_token, Action, Keymap, Lookup};
use crate::layout::{self, ButtonAction, Layout, Options, TargetKind};
use crate::model::{Link, Page, Target};
use crate::search::{self, Index};
use crate::termpane::{tmux, PtyMsg, TermPane};
use crate::theme::{ColorMode, Theme};

pub enum Msg {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    Resize,
    /// (book generation, page)
    Page(u64, Arc<Page>),
    Image(ImageMsg),
    /// Another book, opened on a background thread: (location, book)
    BookOpened(String, Result<Book, String>),
    Pty(PtyMsg),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Text,
    Sidebar,
    Terminal,
}

#[derive(Clone, Debug)]
pub enum PickAction {
    Goto {
        page: String,
        unit: u32,
        query: Option<String>,
    },
    Page(String),
    Location(Location),
    SendTo(SendTo),
    Pane(String),
    RunIn(RunIn),
    /// Open another book (a URL, a path, or `dsatcl`)
    OpenBook(String),
}

#[derive(Clone, Debug)]
pub struct PickItem {
    pub icon: String,
    pub text: String,
    pub detail: String,
    pub action: PickAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    Find,
    Chapters,
    Bookmarks,
    Targets,
    Library,
}

pub struct Picker {
    pub kind: PickerKind,
    pub title: String,
    pub input: String,
    pub items: Vec<PickItem>,
    pub selected: usize,
    pub scroll: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintPurpose {
    OpenLink,
    CopyUrl,
    Copy,
    Send { run: bool },
}

#[derive(Clone, Debug)]
pub enum HintPayload {
    Link(usize),
    Target(usize),
}

#[derive(Clone, Debug)]
pub struct HintLabel {
    pub label: String,
    pub x: u16,
    pub y: u16,
    pub payload: HintPayload,
}

pub struct Hints {
    pub purpose: HintPurpose,
    pub labels: Vec<HintLabel>,
    pub typed: String,
}

pub struct Popup {
    pub title: String,
    pub layout: Layout,
    pub page: Arc<Page>,
    pub scroll: usize,
    pub hscroll: usize,
    /// Where "Enter" goes
    pub goto: Option<(String, Option<String>)>,
    pub wide: bool,
}

pub struct Dialog {
    pub title: String,
    pub lines: Vec<String>,
    pub options: Vec<(String, PickAction)>,
    pub selected: usize,
}

pub enum Mode {
    Normal,
    Search { input: String, saved: (usize, usize) },
    Command { input: String },
    Picker(Picker),
    Hints(Hints),
    Popup(Popup),
    Help { scroll: usize },
    Visual { anchor: usize },
    Dialog(Dialog),
    Image { src: String },
    Mark { set: bool },
}

#[derive(Clone, Debug, Default)]
pub struct Geo {
    pub frame: Rect,
    pub main: Rect,
    pub text: Rect,
    pub sidebar: Option<Rect>,
    pub sidebar_overlay: bool,
    pub term: Option<Rect>,
    pub status: Rect,
    pub scrollbar: Option<Rect>,
}

/// A link on screen (for the mouse, hints, and OSC 8)
#[derive(Clone, Debug)]
pub struct ScreenLink {
    pub y: u16,
    pub x0: u16,
    pub x1: u16,
    pub link: usize,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct SidebarItem {
    pub depth: u8,
    pub label: String,
    pub href: Option<String>,
    pub heading_line: Option<usize>,
    pub is_part: bool,
    pub current: bool,
}

pub struct SearchState {
    pub pattern: String,
    pub hits: Vec<(usize, usize, usize)>,
}

pub struct App {
    pub book: Book,
    pub config: Config,
    pub state: State,
    pub theme: Theme,
    pub keymap: Keymap,
    pub images: Images,
    pub index: Index,
    pub tx: Sender<Msg>,

    pub page: Arc<Page>,
    pub layout: Layout,
    pub layout_dirty: bool,
    pub folded: HashMap<String, HashSet<u32>>,
    pub toggled: HashMap<String, HashSet<u32>>,
    pub top: usize,
    pub cursor: usize,
    pub hscroll: usize,
    pub width: usize,
    pub geo: Geo,

    pub mode: Mode,
    pub focus: Focus,
    pub pending: Vec<String>,
    pub count: Option<usize>,
    pub search: Option<SearchState>,
    pub jumps: Vec<Location>,
    pub jump_idx: usize,
    pub toast: Option<(String, Instant)>,
    pub selected_link: Option<(usize, usize)>,
    pub screen_links: Vec<ScreenLink>,

    pub sidebar_visible: bool,
    pub sidebar_width: u16,
    pub sidebar_sel: usize,
    pub sidebar_scroll: usize,
    pub sidebar_items: Vec<SidebarItem>,

    pub term: Option<TermPane>,
    pub term_visible: bool,
    pub term_ratio: f32,
    pub send_to: Option<SendTo>,
    pub tmux_pane: Option<String>,
    pub pending_send: Option<(String, bool)>,

    pub mouse: bool,
    pub mouse_changed: bool,
    pub images_on: bool,
    pub quit: bool,
    pub last_scroll: Instant,
    pub drag: Option<Drag>,
    pub anim: Option<(usize, usize, Instant)>,
    pub needs_clear: bool,
    pub total_pages_loaded: usize,
    /// Where images were drawn last time (to clear leftovers of Sixel and iTerm2 images)
    pub image_spots: Vec<(String, i16)>,
    /// Goes up when another book is opened, so late messages are ignored
    pub book_gen: u64,
    pub opening: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum Drag {
    Select { anchor: usize },
    SidebarBorder,
    TermBorder,
    Scrollbar,
}

const HINT_CHARS: &str = "asdfghjklqwertyuiopzxcvbnm";

pub fn hint_labels(n: usize) -> Vec<String> {
    let chars: Vec<char> = HINT_CHARS.chars().collect();
    if n <= chars.len() {
        return chars[..n].iter().map(|c| c.to_string()).collect();
    }
    let mut out = Vec::new();
    'outer: for a in &chars {
        for b in &chars {
            out.push(format!("{a}{b}"));
            if out.len() == n {
                break 'outer;
            }
        }
    }
    out
}

pub fn in_toolbox() -> bool {
    std::env::var("DSATCL_TOOLBOX").is_ok_and(|v| v == "1")
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        book: Book,
        config: Config,
        state: State,
        theme: Theme,
        keymap: Keymap,
        images: Images,
        tx: Sender<Msg>,
        start: Option<(String, Option<String>)>,
    ) -> App {
        let key = book.source.key();
        let resume = state.books.get(&key).and_then(|b| b.at.clone());
        let first = book.start();
        let page = book.parsed.get(&first).cloned().unwrap_or_default();
        let mouse = config.mouse.or(state.mouse).unwrap_or(true);
        let sidebar_visible = config.sidebar.or(state.sidebar).unwrap_or(true);
        let sidebar_width = state.sidebar_width.unwrap_or(34);
        let images_on = images.enabled();
        let mut app = App {
            book,
            config,
            state,
            theme,
            keymap,
            images,
            index: Index::default(),
            tx,
            page,
            layout: Layout::default(),
            layout_dirty: true,
            folded: HashMap::new(),
            toggled: HashMap::new(),
            top: 0,
            cursor: 0,
            hscroll: 0,
            width: 80,
            geo: Geo::default(),
            mode: Mode::Normal,
            focus: Focus::Text,
            pending: Vec::new(),
            count: None,
            search: None,
            jumps: Vec::new(),
            jump_idx: 0,
            toast: None,
            selected_link: None,
            screen_links: Vec::new(),
            sidebar_visible,
            sidebar_width,
            sidebar_sel: 0,
            sidebar_scroll: 0,
            sidebar_items: Vec::new(),
            term: None,
            term_visible: false,
            term_ratio: 0.4,
            send_to: None,
            tmux_pane: None,
            pending_send: None,
            mouse,
            mouse_changed: false,
            images_on,
            quit: false,
            last_scroll: Instant::now() - Duration::from_secs(1),
            drag: None,
            anim: None,
            needs_clear: false,
            total_pages_loaded: 0,
            image_spots: Vec::new(),
            book_gen: 0,
            opening: None,
        };
        let chapter = app.book.label(&app.page.href);
        let p = app.page.clone();
        app.index.add(&p, &chapter);
        match start {
            Some((href, anchor)) => app.goto(&href, anchor.as_deref(), false),
            None => {
                if let Some(loc) = resume {
                    app.goto_location(&loc, false);
                }
            }
        }
        app.mark_visited();
        app
    }

    // ---------------------------------------------------------------- geometry

    pub fn compute_geo(&mut self, frame: Rect) {
        let mut g = Geo { frame, ..Default::default() };
        let status = Rect { x: frame.x, y: frame.y + frame.height.saturating_sub(1), width: frame.width, height: 1 };
        g.status = status;
        let mut body = Rect { height: frame.height.saturating_sub(1), ..frame };
        // Sidebar: beside the text if there's room, otherwise on top of it
        if self.sidebar_visible {
            let w = self.sidebar_width.min(frame.width.saturating_sub(20)).max(16);
            if frame.width >= 100 {
                g.sidebar = Some(Rect { x: body.x, y: body.y, width: w, height: body.height });
                body.x += w;
                body.width -= w;
            } else if self.focus == Focus::Sidebar {
                g.sidebar = Some(Rect { x: body.x, y: body.y, width: w.min(body.width), height: body.height });
                g.sidebar_overlay = true;
            }
        }
        if self.term_visible && self.term.is_some() {
            let right = match self.config.terminal_position.as_str() {
                "right" => true,
                "bottom" => false,
                _ => body.width >= 170,
            };
            if right {
                let w = ((body.width as f32) * self.term_ratio).round() as u16;
                let w = w.clamp(20, body.width.saturating_sub(40).max(20));
                g.term = Some(Rect { x: body.x + body.width - w, y: body.y, width: w, height: body.height });
                body.width -= w;
            } else {
                let h = ((body.height as f32) * self.term_ratio).round() as u16;
                let h = h.clamp(5, body.height.saturating_sub(6).max(5));
                g.term = Some(Rect { x: body.x, y: body.y + body.height - h, width: body.width, height: h });
                body.height -= h;
            }
        }
        g.main = body;
        let avail = body.width.saturating_sub(4) as usize;
        let text_w = self.config.width.min(avail).max(20.min(avail)) as u16;
        let x = body.x + (body.width.saturating_sub(text_w + 1)) / 2;
        g.text = Rect { x, y: body.y, width: text_w, height: body.height };
        if body.width > 2 {
            g.scrollbar = Some(Rect { x: body.x + body.width - 1, y: body.y, width: 1, height: body.height });
        }
        if text_w as usize != self.width {
            self.width = text_w as usize;
            self.layout_dirty = true;
        }
        self.geo = g;
    }

    pub fn view_h(&self) -> usize {
        (self.geo.text.height as usize).max(1)
    }

    // ---------------------------------------------------------------- layout

    pub fn ensure_layout(&mut self) {
        if !self.layout_dirty {
            return;
        }
        let keep_top = self.location_of(self.top);
        let keep_cursor = self.location_of(self.cursor);
        let empty = HashSet::new();
        let folded = self.folded.get(&self.page.href).unwrap_or(&empty);
        let toggled = self.toggled.get(&self.page.href).unwrap_or(&empty);
        let images = &self.images;
        let size = |s: &str| images.dims(s);
        let opts = Options {
            width: self.width.max(20),
            folded,
            toggled,
            fold_output_after: self.config.fold_output_after,
            images: self.images_on,
            image_size: &size,
            cell_aspect: images.cell_aspect(),
            max_image_rows: self.config.max_image_rows.min(self.view_h().saturating_sub(2)).max(4),
            buttons: true,
        };
        let had = !self.layout.lines.is_empty() && self.layout.width > 0;
        self.layout = layout::layout(&self.page, &opts);
        self.layout_dirty = false;
        if had {
            self.top = self.line_of(&keep_top);
            self.cursor = self.line_of(&keep_cursor);
        }
        self.refresh_search();
        self.clamp();
        self.build_sidebar();
    }

    pub fn location_of(&self, line: usize) -> Location {
        let l = self.layout.lines.get(line.min(self.layout.lines.len().saturating_sub(1)));
        match l {
            Some(l) => {
                let first = self.layout.units.get(&l.unit).copied().unwrap_or(line);
                Location { page: self.page.href.clone(), unit: l.unit, offset: line.saturating_sub(first) }
            }
            None => Location { page: self.page.href.clone(), unit: 0, offset: 0 },
        }
    }

    pub fn line_of(&self, loc: &Location) -> usize {
        if let Some(first) = self.layout.units.get(&loc.unit) {
            let mut l = *first;
            let mut n = 0;
            while n < loc.offset && l + 1 < self.layout.lines.len() && self.layout.lines[l + 1].unit == loc.unit {
                l += 1;
                n += 1;
            }
            return l;
        }
        // The unit is folded away: find the nearest earlier one
        let mut best = 0;
        for (u, line) in &self.layout.units {
            if *u <= loc.unit && *line >= best {
                best = *line;
            }
        }
        best
    }

    pub fn clamp(&mut self) {
        let n = self.layout.lines.len();
        if n == 0 {
            self.cursor = 0;
            self.top = 0;
            return;
        }
        self.cursor = self.cursor.min(n - 1);
        let h = self.view_h();
        let so = self.config.scrolloff.min(h.saturating_sub(1) / 2);
        if self.cursor < self.top + so {
            self.top = self.cursor.saturating_sub(so);
        }
        if self.cursor + so >= self.top + h {
            self.top = (self.cursor + so + 1).saturating_sub(h);
        }
        self.top = self.top.min(n.saturating_sub(h));
    }

    /// Scroll the view; the cursor stays on screen
    fn scroll_by(&mut self, delta: isize) {
        let n = self.layout.lines.len();
        let h = self.view_h();
        let max_top = n.saturating_sub(h);
        let new_top = (self.top as isize + delta).clamp(0, max_top as isize) as usize;
        self.top = new_top;
        let so = self.config.scrolloff.min(h.saturating_sub(1) / 2);
        if self.cursor < self.top + so {
            self.cursor = (self.top + so).min(n.saturating_sub(1));
        }
        if self.cursor + so >= self.top + h {
            self.cursor = (self.top + h).saturating_sub(so + 1);
        }
        if self.top == 0 && delta < 0 {
            self.cursor = self.cursor.min(self.top + h.saturating_sub(1));
        }
        self.last_scroll = Instant::now();
    }

    fn move_cursor(&mut self, delta: isize) {
        let n = self.layout.lines.len() as isize;
        self.cursor = (self.cursor as isize + delta).clamp(0, (n - 1).max(0)) as usize;
        self.clamp();
        self.last_scroll = Instant::now();
    }

    fn page_move(&mut self, delta: isize) {
        let before = self.top;
        if self.config.smooth_scroll {
            self.scroll_by(delta);
            self.move_cursor(delta);
            let after = self.top;
            self.top = before;
            self.anim = Some((before, after, Instant::now()));
        } else {
            self.scroll_by(delta);
            let h = self.view_h() as isize;
            if delta.abs() < h {
                self.move_cursor(delta);
            }
        }
    }

    pub fn tick_anim(&mut self) -> bool {
        if let Some((from, to, start)) = self.anim {
            let t = start.elapsed().as_secs_f32() / 0.12;
            if t >= 1.0 {
                self.top = to;
                self.anim = None;
            } else {
                let e = 1.0 - (1.0 - t).powi(3);
                self.top = (from as f32 + (to as f32 - from as f32) * e).round() as usize;
            }
            return true;
        }
        false
    }

    // ---------------------------------------------------------------- navigation

    pub fn here(&self) -> Location {
        self.location_of(self.cursor)
    }

    fn push_jump(&mut self) {
        let here = self.here();
        self.jumps.truncate(self.jump_idx);
        if self.jumps.last() != Some(&here) {
            self.jumps.push(here);
        }
        self.jump_idx = self.jumps.len();
    }

    pub fn open_page(&mut self, href: &str) -> bool {
        if self.page.href == href {
            return true;
        }
        let Some(page) = self.book.page(href) else {
            self.toast(format!("Can't open {href}"));
            return false;
        };
        let chapter = self.book.label(href);
        self.index.add(&page, &chapter);
        if !page.palettes.is_empty() && self.theme_needs_palettes() {
            self.theme.set_palettes(&self.book.info.palettes);
        }
        self.page = page;
        self.layout = Layout::default();
        self.layout_dirty = true;
        self.top = 0;
        self.cursor = 0;
        self.hscroll = 0;
        self.selected_link = None;
        self.images.clear();
        self.needs_clear = true;
        self.mark_visited();
        true
    }

    fn mark_visited(&mut self) {
        let key = self.book.source.key();
        let title = self.book.info.title.clone();
        if key == crate::source::WELCOME {
            return;
        }
        let st = self.state.books.entry(key.clone()).or_default();
        st.title = Some(title);
        st.location = Some(key);
        st.opened =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if !st.visited.contains(&self.page.href) {
            st.visited.push(self.page.href.clone());
        }
    }

    pub fn goto(&mut self, href: &str, anchor: Option<&str>, jump: bool) {
        if jump {
            self.push_jump();
        }
        let href = if href.is_empty() { self.page.href.clone() } else { href.to_string() };
        if !self.open_page(&href) {
            return;
        }
        self.ensure_layout();
        let line = match anchor {
            Some(a) => match self.layout.anchors.get(a) {
                Some(l) => Some(*l),
                None => {
                    // Maybe it's in a folded section
                    self.folded.remove(&self.page.href);
                    self.layout_dirty = true;
                    self.ensure_layout();
                    self.layout.anchors.get(a).copied()
                }
            },
            None => Some(0),
        };
        if let Some(l) = line {
            self.cursor = l;
            self.top = l.saturating_sub(self.config.scrolloff.min(2));
            if anchor.is_none() {
                self.top = 0;
            }
            self.clamp();
        }
    }

    pub fn goto_location(&mut self, loc: &Location, jump: bool) {
        if jump {
            self.push_jump();
        }
        if !self.open_page(&loc.page.clone()) {
            return;
        }
        self.ensure_layout();
        let l = self.line_of(loc);
        self.cursor = l;
        self.top = l.saturating_sub(self.view_h() / 3);
        self.clamp();
    }

    fn back(&mut self) {
        if self.jump_idx == 0 {
            self.toast("Nothing to go back to");
            return;
        }
        if self.jump_idx == self.jumps.len() {
            let here = self.here();
            self.jumps.push(here);
        }
        self.jump_idx -= 1;
        let loc = self.jumps[self.jump_idx].clone();
        self.goto_location(&loc, false);
    }

    fn forward(&mut self) {
        if self.jump_idx + 1 >= self.jumps.len() {
            self.toast("Nothing to go forward to");
            return;
        }
        self.jump_idx += 1;
        let loc = self.jumps[self.jump_idx].clone();
        self.goto_location(&loc, false);
    }

    fn chapter_step(&mut self, delta: isize) {
        let idx = self.book.index_of(&self.page.href);
        let next = match idx {
            Some(i) => i as isize + delta,
            None => 0,
        };
        if next < 0 || next as usize >= self.book.order.len() {
            self.toast(if delta > 0 { "This is the last chapter" } else { "This is the first chapter" });
            return;
        }
        let href = self.book.order[next as usize].clone();
        self.goto(&href, None, true);
    }

    pub fn follow(&mut self, link: &Link) {
        match &link.target {
            // Links on the welcome page open a book
            Target::External(url) if url.starts_with("tomes:open:") => {
                let location = url.trim_start_matches("tomes:open:").to_string();
                self.open_book(&location);
            }
            Target::External(url) => match open::that_detached(url) {
                Ok(_) => self.toast(format!("Opened {url}")),
                Err(e) => self.toast(format!("Can't open {url}: {e}")),
            },
            Target::File(path) => match self.book.source.local_path(path) {
                Some(p) => {
                    let _ = open::that_detached(&p);
                    self.toast(format!("Opened {path}"));
                }
                None => match self.book.source.web_url(path) {
                    Some(u) => {
                        let _ = open::that_detached(&u);
                        self.toast(format!("Opened {u}"));
                    }
                    None => self.toast(format!("Can't open {path}")),
                },
            },
            Target::Internal { page, anchor } => {
                let known = page == &self.page.href || self.book.page(page).is_some();
                if known {
                    self.goto(page, anchor.as_deref(), true);
                } else if let Some(u) = self.book.source.web_url(page) {
                    let _ = open::that_detached(&u);
                    self.toast(format!("Opened {u}"));
                }
            }
            Target::Footnote(id) => self.show_footnote(id),
        }
    }

    // ---------------------------------------------------------------- toasts

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    // ---------------------------------------------------------------- folding

    fn toggle_unit(&mut self, unit: u32) {
        let set = self.toggled.entry(self.page.href.clone()).or_default();
        if !set.remove(&unit) {
            set.insert(unit);
        }
        self.layout_dirty = true;
    }

    fn fold_heading(&mut self, h: usize, want: Option<bool>) {
        let info = &self.layout.headings[h];
        if info.level <= 1 {
            return;
        }
        let unit = info.unit;
        let line = info.line;
        let set = self.folded.entry(self.page.href.clone()).or_default();
        let is = set.contains(&unit);
        let fold = want.unwrap_or(!is);
        if fold {
            set.insert(unit);
        } else {
            set.remove(&unit);
        }
        self.layout_dirty = true;
        self.ensure_layout();
        // Keep the cursor on the heading
        if fold {
            if let Some(hh) = self.layout.headings.iter().find(|x| x.unit == unit) {
                self.cursor = hh.line;
            } else {
                self.cursor = line.min(self.layout.lines.len().saturating_sub(1));
            }
            self.clamp();
        }
    }

    fn fold_at_cursor(&mut self, want: Option<bool>) {
        if let Some(t) = self.layout.target_at(self.cursor) {
            let tg = &self.layout.targets[t];
            let unit = tg.unit;
            match &tg.kind {
                TargetKind::Term { foldable: true, .. } | TargetKind::Callout => {
                    self.toggle_unit(unit);
                    self.ensure_layout();
                    if let Some(l) = self.layout.units.get(&unit) {
                        if self.cursor < *l || matches!(want, Some(true)) {
                            self.cursor = *l;
                        }
                    }
                    self.clamp();
                    return;
                }
                TargetKind::Heading => {
                    if let Some(h) = self.layout.headings.iter().position(|h| h.unit == unit) {
                        self.fold_heading(h, want);
                        return;
                    }
                }
                _ => {}
            }
        }
        // The section the cursor is in
        let mut h = self.layout.heading_at(self.cursor);
        while let Some(i) = h {
            if self.layout.headings[i].level >= 2 {
                break;
            }
            h = None;
        }
        match h {
            Some(i) => self.fold_heading(i, want),
            None => self.toast("Nothing to fold here"),
        }
    }

    fn fold_all(&mut self, fold: bool) {
        let set = self.folded.entry(self.page.href.clone()).or_default();
        set.clear();
        if fold {
            for h in &self.layout.headings {
                if h.level == 2 {
                    set.insert(h.unit);
                }
            }
        } else {
            self.toggled.remove(&self.page.href);
        }
        self.layout_dirty = true;
        self.ensure_layout();
    }

    // ---------------------------------------------------------------- search

    pub fn refresh_search(&mut self) {
        let Some(s) = &self.search else { return };
        let pat = s.pattern.clone();
        let hits = self.find_hits(&pat);
        self.search = Some(SearchState { pattern: pat, hits });
    }

    fn find_hits(&self, pattern: &str) -> Vec<(usize, usize, usize)> {
        if pattern.is_empty() {
            return Vec::new();
        }
        let smart = pattern.chars().any(|c| c.is_uppercase());
        let pat = if smart { pattern.to_string() } else { pattern.to_lowercase() };
        let mut hits = Vec::new();
        for (i, line) in self.layout.lines.iter().enumerate() {
            let text = line.text();
            let hay = if smart { text.clone() } else { text.to_lowercase() };
            if hay.len() != text.len() {
                // Lowercasing changed byte offsets; fall back to a char search
                let tl: Vec<char> = text.chars().flat_map(|c| c.to_lowercase().next()).collect();
                let pl: Vec<char> = pat.chars().collect();
                if pl.is_empty() || tl.len() < pl.len() {
                    continue;
                }
                for s in 0..=(tl.len() - pl.len()) {
                    if tl[s..s + pl.len()] == pl[..] {
                        let pre: String = text.chars().take(s).collect();
                        let m: String = text.chars().skip(s).take(pl.len()).collect();
                        let c0 = pre.width();
                        hits.push((i, c0, c0 + m.width()));
                    }
                }
                continue;
            }
            let mut start = 0;
            while let Some(p) = hay[start..].find(&pat) {
                let b = start + p;
                let c0 = text[..b].width();
                let c1 = c0 + text[b..b + pat.len()].width();
                hits.push((i, c0, c1));
                start = b + pat.len().max(1);
            }
        }
        hits
    }

    fn search_jump(&mut self, forward: bool, include_current: bool) {
        let Some(s) = &self.search else {
            self.toast("No search yet (press /)");
            return;
        };
        if s.hits.is_empty() {
            self.toast(format!("Not found: {}", s.pattern));
            return;
        }
        let cur = self.cursor;
        let hit = if forward {
            s.hits.iter().find(|h| if include_current { h.0 >= cur } else { h.0 > cur }).or(s.hits.first())
        } else {
            s.hits.iter().rev().find(|h| h.0 < cur).or(s.hits.last())
        };
        if let Some(h) = hit.copied() {
            let h = &h;
            let wrapped = if forward { h.0 < cur } else { h.0 > cur };
            let line = h.0;
            let n = s.hits.iter().position(|x| x == h).unwrap_or(0) + 1;
            let total = s.hits.len();
            self.cursor = line;
            self.clamp();
            self.ensure_visible_hscroll(h.1, h.2);
            self.toast(format!("{}{n}/{total}", if wrapped { "Wrapped · " } else { "" }));
        }
    }

    fn ensure_visible_hscroll(&mut self, c0: usize, c1: usize) {
        if let Some(l) = self.layout.lines.get(self.cursor) {
            if l.nowrap {
                let w = self.width;
                if c1 > self.hscroll + w {
                    self.hscroll = c1.saturating_sub(w) + 4;
                } else if c0 < self.hscroll + l.prefix_w {
                    self.hscroll = c0.saturating_sub(l.prefix_w + 4);
                }
            }
        }
    }

    fn word_at_cursor(&self) -> Option<String> {
        let text = self.layout.lines.get(self.cursor)?.text();
        text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|w| w.chars().count() > 2)
            .max_by_key(|w| w.len())
            .map(String::from)
    }

    // ---------------------------------------------------------------- copying and sending

    fn target_at_cursor(&self) -> Option<usize> {
        self.layout.target_at(self.cursor)
    }

    pub fn copy(&mut self, text: &str, what: &str) {
        if text.is_empty() {
            self.toast(format!("No {what} here"));
            return;
        }
        let how = clipboard::copy(text, self.config.clipboard);
        let n = text.lines().count();
        self.toast(format!("Copied {what} ({n} line{}) to the {how}", if n == 1 { "" } else { "s" }));
    }

    fn target_text(&self, t: usize, which: char) -> (String, &'static str) {
        match &self.layout.targets[t].kind {
            TargetKind::Term { commands, output, transcript, .. } => match which {
                'o' => (output.clone(), "output"),
                'b' => (transcript.clone(), "block"),
                _ => (commands.clone(), "commands"),
            },
            TargetKind::Code { text } => (text.clone(), "code"),
            TargetKind::Table { tsv } => (tsv.clone(), "table"),
            TargetKind::Figure { src, caption } => {
                if which == 'b' {
                    (caption.clone(), "caption")
                } else {
                    (src.clone(), "image path")
                }
            }
            _ => {
                let tg = &self.layout.targets[t];
                (self.lines_text(tg.start, tg.end.saturating_sub(1)), "text")
            }
        }
    }

    pub fn lines_text(&self, a: usize, b: usize) -> String {
        let (a, b) = (a.min(b), a.max(b));
        let mut out = Vec::new();
        for l in self.layout.lines.get(a..=b.min(self.layout.lines.len().saturating_sub(1))).unwrap_or(&[]) {
            let t: String =
                l.segs.iter().filter(|s| s.role != crate::theme::Role::Button).map(|s| s.text.as_str()).collect();
            // Drop the prefix (bars, list indent)
            let mut w = 0;
            let mut skip = 0;
            for (i, ch) in t.char_indices() {
                if w >= l.prefix_w {
                    skip = i;
                    break;
                }
                w += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                skip = i + ch.len_utf8();
            }
            let rest = &t[skip.min(t.len())..];
            // Code blocks have one column of padding
            let rest = if l.fill.is_some() { rest.strip_prefix(' ').unwrap_or(rest) } else { rest };
            out.push(rest.trim_end().to_string());
        }
        out.join("\n").trim_matches('\n').to_string()
    }

    fn yank_cursor(&mut self, which: char) {
        if which == 'y' {
            let t = self.lines_text(self.cursor, self.cursor);
            self.copy(t.trim(), "line");
            return;
        }
        match self.target_at_cursor() {
            Some(t) if !matches!(self.layout.targets[t].kind, TargetKind::Heading | TargetKind::Callout) => {
                let (text, what) = self.target_text(t, which);
                self.copy(&text, what);
            }
            _ => self.toast("The cursor isn't on a code block (Y shows labels)"),
        }
    }

    fn command_text(&self, t: usize) -> Option<String> {
        match &self.layout.targets[t].kind {
            TargetKind::Term { commands, .. } if !commands.is_empty() => Some(commands.clone()),
            TargetKind::Code { text } => Some(text.clone()),
            _ => None,
        }
    }

    pub fn send_target(&mut self, t: usize, run: bool) {
        match self.command_text(t) {
            Some(text) => self.send(text, run),
            None => self.toast("That block has no commands"),
        }
    }

    pub fn resolved_send_to(&self) -> SendTo {
        match self.send_to.unwrap_or(self.config.send) {
            SendTo::Auto => {
                if tmux::inside() {
                    SendTo::Tmux
                } else {
                    SendTo::Terminal
                }
            }
            s => s,
        }
    }

    pub fn send(&mut self, text: String, run: bool) {
        match self.resolved_send_to() {
            SendTo::Clipboard | SendTo::Auto => self.copy(&text, "commands"),
            SendTo::Tmux => {
                let pane = match &self.tmux_pane {
                    Some(p) if tmux::exists(p) => Some(p.clone()),
                    _ => tmux::default_pane(),
                };
                let pane = match pane {
                    Some(p) => Some(p),
                    None => {
                        let p = tmux::split();
                        if p.is_some() {
                            self.toast("Opened a tmux pane for the commands");
                        }
                        p
                    }
                };
                match pane {
                    Some(p) => {
                        if tmux::send(&p, &text, run) {
                            self.toast(format!("{} to tmux pane {p}", if run { "Ran" } else { "Sent" }));
                        } else {
                            self.toast("Couldn't send to tmux");
                        }
                        self.tmux_pane = Some(p);
                    }
                    None => self.toast("No tmux pane to send to"),
                }
            }
            SendTo::Terminal => {
                if self.term.as_ref().is_none_or(|t| t.exited) {
                    self.pending_send = Some((text, run));
                    self.start_terminal();
                    return;
                }
                self.term_visible = true;
                if let Some(t) = self.term.as_mut() {
                    t.send_text(&text, run);
                }
                self.toast(if run {
                    "Ran it in the terminal"
                } else {
                    "Typed it in the terminal (press Enter there to run it)"
                });
            }
        }
    }

    fn is_dsatcl(&self) -> bool {
        self.book.info.title.contains("Data Science at the Command Line")
    }

    fn docker_available() -> bool {
        std::process::Command::new("docker")
            .args(["info", "--format", "{{.ServerVersion}}"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    pub fn start_terminal(&mut self) {
        let run_in = if in_toolbox() || !self.is_dsatcl() {
            Some(RunIn::Local)
        } else {
            self.config.run_in.or(self.state.run_in)
        };
        let run_in = match run_in {
            Some(r) => r,
            None => {
                if Self::docker_available() {
                    self.mode = Mode::Dialog(Dialog {
                        title: "Where should commands run?".into(),
                        lines: vec![
                            "The book's commands expect the tools in the Data Science Toolbox.".into(),
                            "Your choice is saved; change it later with :run docker or :run local.".into(),
                        ],
                        options: vec![
                            (
                                format!("In the Data Science Toolbox (Docker: {})", self.config.docker_image),
                                PickAction::RunIn(RunIn::Docker),
                            ),
                            ("On this machine".into(), PickAction::RunIn(RunIn::Local)),
                        ],
                        selected: 0,
                    });
                    return;
                }
                RunIn::Local
            }
        };
        self.spawn_terminal(run_in);
    }

    pub fn spawn_terminal(&mut self, run_in: RunIn) {
        let shell =
            self.config.shell.clone().or_else(|| std::env::var("SHELL").ok()).unwrap_or_else(|| "/bin/sh".into());
        let (argv, title) = match run_in {
            RunIn::Docker => {
                let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_else(|_| ".".into());
                (
                    vec![
                        "docker".into(),
                        "run".into(),
                        "--rm".into(),
                        "-it".into(),
                        "-v".into(),
                        format!("{cwd}:/data"),
                        self.config.docker_image.clone(),
                    ],
                    format!("Docker: {}", self.config.docker_image),
                )
            }
            RunIn::Local => (vec![shell.clone()], shell),
        };
        self.term_visible = true;
        self.compute_geo(self.geo.frame);
        let area = self.geo.term.unwrap_or(Rect { x: 0, y: 0, width: 80, height: 12 });
        let (cols, rows) = (area.width.saturating_sub(2).max(10), area.height.saturating_sub(2).max(3));
        match TermPane::spawn(&argv, title, cols, rows, self.tx.clone(), Msg::Pty) {
            Ok(t) => {
                self.term = Some(t);
                self.focus = Focus::Text;
                if let Some((text, run)) = self.pending_send.take() {
                    // Give the shell a moment to start
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(if run_in == RunIn::Docker { 1500 } else { 400 }));
                        let _ = tx.send(Msg::Paste(format!("\u{0}send:{}:{}", if run { 1 } else { 0 }, text)));
                    });
                }
                self.toast("Terminal opened (Ctrl-w w switches to it)");
            }
            Err(e) => {
                self.term_visible = false;
                self.toast(format!("Can't start {}: {e}", argv[0]));
            }
        }
    }

    fn toggle_terminal(&mut self) {
        if self.term.as_ref().is_some_and(|t| !t.exited) {
            self.term_visible = !self.term_visible;
            if !self.term_visible && self.focus == Focus::Terminal {
                self.focus = Focus::Text;
            }
        } else {
            self.start_terminal();
        }
    }

    // ---------------------------------------------------------------- hints

    fn start_hints(&mut self, purpose: HintPurpose) {
        let mut labels = Vec::new();
        match purpose {
            HintPurpose::OpenLink | HintPurpose::CopyUrl => {
                let mut seen = HashSet::new();
                let links: Vec<ScreenLink> = self.screen_links.clone();
                let names = hint_labels(links.len());
                for (sl, name) in links.iter().zip(names) {
                    if purpose == HintPurpose::CopyUrl && !seen.insert(sl.link) {
                        continue;
                    }
                    labels.push(HintLabel { label: name, x: sl.x0, y: sl.y, payload: HintPayload::Link(sl.link) });
                }
            }
            HintPurpose::Copy | HintPurpose::Send { .. } => {
                let h = self.view_h();
                let mut vis = Vec::new();
                for (i, t) in self.layout.targets.iter().enumerate() {
                    let wanted = match &t.kind {
                        TargetKind::Term { commands, .. } => !commands.is_empty(),
                        TargetKind::Code { .. } => true,
                        TargetKind::Table { .. } => purpose == HintPurpose::Copy,
                        _ => false,
                    };
                    if wanted && t.end > self.top && t.start < self.top + h {
                        vis.push(i);
                    }
                }
                let names = hint_labels(vis.len());
                for (t, name) in vis.into_iter().zip(names) {
                    let tg = &self.layout.targets[t];
                    let line = tg.start.max(self.top);
                    let y = self.geo.text.y + (line - self.top) as u16;
                    labels.push(HintLabel { label: name, x: self.geo.text.x, y, payload: HintPayload::Target(t) });
                }
            }
        }
        if labels.is_empty() {
            self.toast(match purpose {
                HintPurpose::OpenLink | HintPurpose::CopyUrl => "No links on screen",
                _ => "No code blocks on screen",
            });
            return;
        }
        if labels.len() == 1 {
            let p = labels[0].payload.clone();
            self.do_hint(purpose, p);
            return;
        }
        self.mode = Mode::Hints(Hints { purpose, labels, typed: String::new() });
    }

    fn do_hint(&mut self, purpose: HintPurpose, payload: HintPayload) {
        match (purpose, payload) {
            (HintPurpose::OpenLink, HintPayload::Link(l)) => {
                let link = self.page.links[l].clone();
                self.follow(&link);
            }
            (HintPurpose::CopyUrl, HintPayload::Link(l)) => {
                let link = self.page.links[l].clone();
                let url = match &link.target {
                    Target::External(u) => u.clone(),
                    Target::Internal { .. } | Target::File(_) | Target::Footnote(_) => {
                        self.book.source.web_url(&link.href).unwrap_or(link.href.clone())
                    }
                };
                self.copy(&url, "URL");
            }
            (HintPurpose::Copy, HintPayload::Target(t)) => {
                let (text, what) = self.target_text(t, 'c');
                self.copy(&text, what);
            }
            (HintPurpose::Send { run }, HintPayload::Target(t)) => self.send_target(t, run),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- popups

    fn popup_width(&self) -> usize {
        (self.geo.main.width as usize).saturating_sub(8).clamp(30, 76)
    }

    fn popup_layout(&self, page: &Page, width: usize) -> Layout {
        let none = HashSet::new();
        let size = |_: &str| None;
        let opts = Options {
            width,
            folded: &none,
            toggled: &none,
            fold_output_after: 0,
            images: false,
            image_size: &size,
            cell_aspect: 2.0,
            max_image_rows: 1,
            buttons: false,
        };
        layout::layout(page, &opts)
    }

    pub fn show_footnote(&mut self, id: &str) {
        let Some(f) = self.page.footnotes.iter().find(|f| f.id == id).cloned() else {
            self.toast(format!("Footnote {id} not found"));
            return;
        };
        let page = Page {
            href: self.page.href.clone(),
            title: String::new(),
            blocks: f.blocks.clone(),
            footnotes: Vec::new(),
            links: self.page.links.clone(),
            palettes: Vec::new(),
        };
        let w = self.popup_width();
        let mut lay = self.popup_layout(&page, w);
        trim_layout(&mut lay);
        self.mode = Mode::Popup(Popup {
            title: format!(" Footnote {} ", f.label),
            layout: lay,
            page: Arc::new(page),
            scroll: 0,
            hscroll: 0,
            goto: Some((self.page.href.clone(), Some(f.id.clone()))),
            wide: false,
        });
    }

    fn peek_link(&mut self, link: &Link) {
        match &link.target {
            Target::Footnote(id) => self.show_footnote(&id.clone()),
            Target::Internal { page, anchor } => {
                let Some(p) = self.book.page(page) else { return };
                let w = self.popup_width();
                let lay = self.popup_layout(&p, w);
                let start = anchor.as_ref().and_then(|a| lay.anchors.get(a).copied()).unwrap_or(0);
                let end = (start + 14).min(lay.lines.len());
                let mut sub = Layout { width: lay.width, ..Default::default() };
                sub.lines = lay.lines[start..end].to_vec();
                for l in &mut sub.lines {
                    l.target = None;
                    l.image = None;
                    l.heading = None;
                }
                trim_layout(&mut sub);
                let title = format!(" {} ", self.book.label(page));
                self.mode = Mode::Popup(Popup {
                    title,
                    layout: sub,
                    page: p,
                    scroll: 0,
                    hscroll: 0,
                    goto: Some((page.clone(), anchor.clone())),
                    wide: false,
                });
            }
            Target::External(u) | Target::File(u) => self.toast(u.clone()),
        }
    }

    fn links_on_line(&self, line: usize) -> Vec<usize> {
        let mut v = Vec::new();
        if let Some(l) = self.layout.lines.get(line) {
            for s in &l.segs {
                if let Some(k) = s.link {
                    if !v.contains(&k) {
                        v.push(k);
                    }
                }
            }
        }
        v
    }

    fn peek(&mut self) {
        let link = match self.selected_link {
            Some((line, l)) if line >= self.top && line < self.top + self.view_h() => Some(l),
            _ => {
                let ls = self.links_on_line(self.cursor);
                ls.iter()
                    .copied()
                    .find(|l| matches!(self.page.links[*l].target, Target::Footnote(_)))
                    .or_else(|| {
                        ls.iter().copied().find(|l| matches!(self.page.links[*l].target, Target::Internal { .. }))
                    })
                    .or(ls.first().copied())
            }
        };
        match link {
            Some(l) => {
                let link = self.page.links[l].clone();
                self.peek_link(&link);
            }
            None => self.toast("No footnote or reference on this line"),
        }
    }

    fn open_at_cursor(&mut self) {
        if let Some((line, l)) = self.selected_link {
            if line >= self.top && line < self.top + self.view_h() {
                let link = self.page.links[l].clone();
                self.follow(&link);
                return;
            }
        }
        if let Some(t) = self.target_at_cursor() {
            match self.layout.targets[t].kind.clone() {
                TargetKind::Figure { src, .. } => {
                    if self.images.enabled() {
                        self.images.request(&src, &self.tx, Msg::Image);
                        self.mode = Mode::Image { src };
                    } else {
                        self.open_file(&src);
                    }
                    return;
                }
                TargetKind::Table { .. } => {
                    self.show_table(t);
                    return;
                }
                TargetKind::Callout | TargetKind::Heading | TargetKind::Term { foldable: true, .. } => {
                    let links = self.links_on_line(self.cursor);
                    if links.is_empty() {
                        self.fold_at_cursor(None);
                        return;
                    }
                }
                _ => {}
            }
        }
        let links = self.links_on_line(self.cursor);
        match links.len() {
            0 => self.toast("Nothing to open here (f shows labels for links)"),
            1 => {
                let link = self.page.links[links[0]].clone();
                self.follow(&link);
            }
            _ => {
                self.start_hints(HintPurpose::OpenLink);
                if let Mode::Hints(h) = &mut self.mode {
                    let y = self.geo.text.y + (self.cursor.saturating_sub(self.top)) as u16;
                    h.labels.retain(|l| l.y == y);
                    let names = hint_labels(h.labels.len());
                    for (l, n) in h.labels.iter_mut().zip(names) {
                        l.label = n;
                    }
                }
            }
        }
    }

    fn open_file(&mut self, path: &str) {
        match self.book.source.local_path(path) {
            Some(p) => {
                let _ = open::that_detached(&p);
                self.toast(format!("Opened {path}"));
            }
            None => self.toast(format!("Can't open {path}")),
        }
    }

    fn show_table(&mut self, t: usize) {
        let tg = &self.layout.targets[t];
        let unit = tg.unit;
        // Lay the page out wide, and take the table from it
        let lay = search::flat_layout(&self.page);
        let Some(tt) = lay.targets.iter().find(|x| x.unit == unit) else { return };
        let mut sub = Layout { width: lay.width, ..Default::default() };
        sub.lines = lay.lines[tt.start..tt.end].to_vec();
        for l in &mut sub.lines {
            l.target = None;
            l.prefix_w = 0;
            l.nowrap = true;
        }
        self.mode = Mode::Popup(Popup {
            title: " Table (h/l scroll, yt copies) ".into(),
            layout: sub,
            page: self.page.clone(),
            scroll: 0,
            hscroll: 0,
            goto: None,
            wide: true,
        });
    }

    // ---------------------------------------------------------------- pickers

    pub fn open_find(&mut self) {
        // Make sure everything is indexed
        let hrefs = self.book.order.clone();
        for h in hrefs {
            if !self.index.has(&h) {
                if let Some(p) = self.book.parsed.get(&h).cloned() {
                    let label = self.book.label(&h);
                    self.index.add(&p, &label);
                }
            }
        }
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Find,
            title: " Search the book (#headings $commands @tools !figures ^footnotes) ".into(),
            input: String::new(),
            items: Vec::new(),
            selected: 0,
            scroll: 0,
        });
    }

    pub fn update_find(&mut self) {
        let Mode::Picker(p) = &mut self.mode else { return };
        if p.kind != PickerKind::Find {
            return;
        }
        let hits = self.index.search(&p.input, 200);
        p.items = hits
            .iter()
            .map(|h| {
                let e = self.index.entry(h);
                PickItem {
                    icon: e.kind.icon().to_string(),
                    text: e.text.clone(),
                    detail: e.section.clone(),
                    action: PickAction::Goto { page: e.page.clone(), unit: e.unit, query: Some(p.input.clone()) },
                }
            })
            .collect();
        p.selected = 0;
        p.scroll = 0;
    }

    fn open_chapters(&mut self) {
        let items = self
            .book
            .info
            .chapters
            .iter()
            .filter(|c| !c.is_part)
            .map(|c| PickItem {
                icon: if c.href == self.page.href { "▸".into() } else { " ".into() },
                text: match &c.number {
                    Some(n) => format!("{n}  {}", c.title),
                    None => c.title.clone(),
                },
                detail: String::new(),
                action: PickAction::Page(c.href.clone()),
            })
            .collect::<Vec<_>>();
        let selected = items.iter().position(|i| i.icon == "▸").unwrap_or(0);
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Chapters,
            title: " Chapters ".into(),
            input: String::new(),
            items,
            selected,
            scroll: 0,
        });
    }

    fn open_bookmarks(&mut self) {
        let key = self.book.source.key();
        let bms = self.state.books.get(&key).map(|b| b.bookmarks.clone()).unwrap_or_default();
        if bms.is_empty() {
            self.toast("No bookmarks yet (B adds one)");
            return;
        }
        let items = bms
            .iter()
            .rev()
            .map(|b| PickItem {
                icon: "★".into(),
                text: b.label.clone(),
                detail: self.book.label(&b.at.page),
                action: PickAction::Location(b.at.clone()),
            })
            .collect();
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Bookmarks,
            title: " Bookmarks (d deletes) ".into(),
            input: String::new(),
            items,
            selected: 0,
            scroll: 0,
        });
    }

    fn open_targets(&mut self) {
        let mut items = Vec::new();
        if tmux::inside() {
            items.push(PickItem {
                icon: "⧉".into(),
                text: "tmux: the last active pane in this window".into(),
                detail: String::new(),
                action: PickAction::SendTo(SendTo::Tmux),
            });
            for (id, label) in tmux::other_panes() {
                items.push(PickItem {
                    icon: " ".into(),
                    text: format!("tmux pane {label}"),
                    detail: id.clone(),
                    action: PickAction::Pane(id),
                });
            }
        }
        items.push(PickItem {
            icon: "▣".into(),
            text: "The terminal in the reader".into(),
            detail: String::new(),
            action: PickAction::SendTo(SendTo::Terminal),
        });
        if self.is_dsatcl() && !in_toolbox() {
            items.push(PickItem {
                icon: " ".into(),
                text: "  … running the Data Science Toolbox (Docker)".into(),
                detail: String::new(),
                action: PickAction::RunIn(RunIn::Docker),
            });
            items.push(PickItem {
                icon: " ".into(),
                text: "  … running a shell on this machine".into(),
                detail: String::new(),
                action: PickAction::RunIn(RunIn::Local),
            });
        }
        items.push(PickItem {
            icon: "⎘".into(),
            text: "The clipboard".into(),
            detail: String::new(),
            action: PickAction::SendTo(SendTo::Clipboard),
        });
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Targets,
            title: " Send commands to ".into(),
            input: String::new(),
            items,
            selected: 0,
            scroll: 0,
        });
    }

    pub fn filtered_items(p: &Picker) -> Vec<usize> {
        if p.kind == PickerKind::Find || p.input.is_empty() {
            return (0..p.items.len()).collect();
        }
        let q = p.input.to_lowercase();
        (0..p.items.len())
            .filter(|i| {
                let it = &p.items[*i];
                it.text.to_lowercase().contains(&q)
                    || p.kind == PickerKind::Library && it.detail.to_lowercase().contains(&q)
            })
            .collect()
    }

    fn pick(&mut self, action: PickAction) {
        self.mode = Mode::Normal;
        match action {
            PickAction::Goto { page, unit, query } => {
                self.push_jump();
                self.folded.remove(&page);
                self.goto_location(&Location { page: page.clone(), unit, offset: 0 }, false);
                // Put the cursor on the line with the match, and highlight it
                if let Some(q) = query {
                    let q = q.trim_start_matches(['#', '$', '@', '!', '^']).trim().to_string();
                    let first = q.split_whitespace().next().unwrap_or("").to_lowercase();
                    let start = self.cursor;
                    let mut l = start;
                    while l < self.layout.lines.len() && self.layout.lines[l].unit == unit {
                        if !first.is_empty() && self.layout.lines[l].text().to_lowercase().contains(&first) {
                            self.cursor = l;
                            break;
                        }
                        l += 1;
                    }
                    if !first.is_empty() {
                        self.search = Some(SearchState { pattern: first, hits: Vec::new() });
                        self.refresh_search();
                    }
                    self.top = self.cursor.saturating_sub(self.view_h() / 3);
                    self.clamp();
                }
            }
            PickAction::Page(href) => self.goto(&href, None, true),
            PickAction::Location(loc) => self.goto_location(&loc, true),
            PickAction::SendTo(s) => {
                self.send_to = Some(s);
                if s == SendTo::Tmux {
                    self.tmux_pane = None;
                }
                self.toast(format!("Commands go to: {}", self.target_label()));
            }
            PickAction::Pane(id) => {
                self.send_to = Some(SendTo::Tmux);
                self.tmux_pane = Some(id.clone());
                self.toast(format!("Commands go to tmux pane {id}"));
            }
            PickAction::OpenBook(location) => self.open_book(&location),
            PickAction::RunIn(r) => {
                self.state.run_in = Some(r);
                self.state.save();
                self.send_to = Some(SendTo::Terminal);
                if let Some(t) = self.term.as_mut() {
                    t.kill();
                }
                self.term = None;
                self.spawn_terminal(r);
            }
        }
    }

    pub fn target_label(&self) -> String {
        match self.resolved_send_to() {
            SendTo::Tmux => match &self.tmux_pane {
                Some(p) => format!("tmux {p}"),
                None => "tmux".into(),
            },
            SendTo::Terminal => "terminal".into(),
            _ => "clipboard".into(),
        }
    }

    // ---------------------------------------------------------------- other books

    fn theme_needs_palettes(&self) -> bool {
        !self.book.info.palettes.is_empty()
    }

    /// Open another book (on a background thread; a website can be slow)
    pub fn open_book(&mut self, location: &str) {
        let location = location.trim().to_string();
        if location.is_empty() {
            self.open_library();
            return;
        }
        let source = match crate::source::open_location(&location) {
            Ok(s) => s,
            Err(e) => {
                self.toast(format!("{e}"));
                return;
            }
        };
        if source.key() == self.book.source.key() {
            self.toast("That's the book you're reading");
            return;
        }
        self.toast(format!("Opening {location} …"));
        self.opening = Some(location.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = Book::open(source).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::BookOpened(location, result));
        });
    }

    fn switch_book(&mut self, book: Book, location: &str) {
        // Remember where we were in this book
        self.save_state();
        self.book_gen += 1;
        let gen = self.book_gen;
        let key = book.source.key();
        {
            let st = self.state.books.entry(key.clone()).or_default();
            st.title = Some(book.info.title.clone());
            st.location = Some(location.to_string());
        }
        self.images.reset(book.source.clone(), gen);
        self.theme.set_palettes(&book.info.palettes);
        let resume = self.state.books.get(&key).and_then(|b| b.at.clone());
        let start = book.start();
        self.page = book.parsed.get(&start).cloned().unwrap_or_default();
        self.book = book;
        self.index = Index::default();
        let chapter = self.book.label(&self.page.href);
        let p = self.page.clone();
        self.index.add(&p, &chapter);
        self.layout = Layout::default();
        self.layout_dirty = true;
        self.folded.clear();
        self.toggled.clear();
        self.jumps.clear();
        self.jump_idx = 0;
        self.search = None;
        self.selected_link = None;
        self.top = 0;
        self.cursor = 0;
        self.hscroll = 0;
        self.total_pages_loaded = 0;
        self.needs_clear = true;
        self.book.load_all(self.tx.clone(), move |p| Msg::Page(gen, p));
        if let Some(loc) = resume {
            self.goto_location(&loc, false);
        }
        self.mark_visited();
        self.build_sidebar();
        self.state.save();
        self.toast(format!("{} · Space o opens another book", self.book.info.title));
    }

    pub fn open_library(&mut self) {
        let here = self.book.source.key();
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(here.clone());
        // Books you've read, most recent first
        let mut recent: Vec<(&String, &crate::config::BookState)> =
            self.state.books.iter().filter(|(k, b)| !seen.contains(*k) && b.location.is_some()).collect();
        recent.sort_by(|a, b| b.1.opened.cmp(&a.1.opened));
        for (key, b) in recent {
            seen.insert(key.clone());
            let location = b.location.clone().unwrap_or_default();
            items.push(PickItem {
                icon: "↺".into(),
                text: b.title.clone().unwrap_or_else(|| location.clone()),
                detail: if location == crate::source::EMBEDDED { "in this program".into() } else { location.clone() },
                action: PickAction::OpenBook(location),
            });
        }
        for e in crate::library::BOOKS {
            let embedded = e.url == crate::SITE_URL && crate::source::has_embedded();
            let key = if embedded { crate::source::EMBEDDED.to_string() } else { e.url.to_string() };
            if seen.contains(&key) {
                continue;
            }
            let location = if embedded { crate::source::EMBEDDED.to_string() } else { e.url.to_string() };
            let by = if e.publisher.is_empty() {
                e.authors.to_string()
            } else {
                format!("{} · {}", e.authors, e.publisher)
            };
            items.push(PickItem {
                icon: "◇".into(),
                text: e.title.into(),
                detail: by,
                action: PickAction::OpenBook(location),
            });
        }
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Library,
            title: " Open a book (or type a URL or a path) ".into(),
            input: String::new(),
            items,
            selected: 0,
            scroll: 0,
        });
    }

    // ---------------------------------------------------------------- sidebar

    pub fn build_sidebar(&mut self) {
        let mut items = Vec::new();
        for c in &self.book.info.chapters {
            if c.is_part {
                items.push(SidebarItem {
                    depth: 0,
                    label: c.title.clone(),
                    href: None,
                    heading_line: None,
                    is_part: true,
                    current: false,
                });
                continue;
            }
            let current = c.href == self.page.href;
            let label = match &c.number {
                Some(n) => format!("{n}  {}", c.title),
                None => c.title.clone(),
            };
            items.push(SidebarItem {
                depth: 0,
                label,
                href: Some(c.href.clone()),
                heading_line: None,
                is_part: false,
                current,
            });
            if current {
                for h in &self.layout.headings {
                    if h.level < 2 || h.level > 3 {
                        continue;
                    }
                    let label = match &h.number {
                        Some(n) => format!("{n} {}", h.title),
                        None => h.title.clone(),
                    };
                    items.push(SidebarItem {
                        depth: h.level - 1,
                        label: if h.folded { format!("{label} ▸") } else { label },
                        href: Some(c.href.clone()),
                        heading_line: Some(h.line),
                        is_part: false,
                        current: false,
                    });
                }
            }
        }
        if !items.iter().any(|i| i.current) {
            items.push(SidebarItem {
                depth: 0,
                label: self.page.title.clone(),
                href: Some(self.page.href.clone()),
                heading_line: None,
                is_part: false,
                current: true,
            });
        }
        self.sidebar_items = items;
        if self.focus != Focus::Sidebar {
            self.sidebar_sel = self.sidebar_current();
        }
    }

    /// The sidebar item for where the cursor is (scrollspy)
    pub fn sidebar_current(&self) -> usize {
        let mut best = None;
        for (i, it) in self.sidebar_items.iter().enumerate() {
            if it.current {
                best = Some(i);
            }
            if let (Some(l), Some(href)) = (it.heading_line, &it.href) {
                if href == &self.page.href && l <= self.cursor.max(self.top) {
                    best = Some(i);
                }
            }
        }
        best.unwrap_or(0)
    }

    fn sidebar_open(&mut self, i: usize) {
        let Some(it) = self.sidebar_items.get(i).cloned() else { return };
        let Some(href) = it.href else { return };
        if let Some(l) = it.heading_line {
            self.push_jump();
            self.cursor = l;
            self.top = l.saturating_sub(1);
            self.clamp();
        } else {
            self.goto(&href, None, true);
        }
    }

    // ---------------------------------------------------------------- messages

    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Key(k) => self.on_key(k),
            Msg::Mouse(m) => self.on_mouse(m),
            Msg::Paste(s) => {
                if let Some(rest) = s.strip_prefix("\u{0}send:") {
                    let run = rest.starts_with('1');
                    let text = &rest[2..];
                    if let Some(t) = self.term.as_mut() {
                        t.send_text(text, run);
                    }
                    return;
                }
                match &mut self.mode {
                    Mode::Search { input, .. } | Mode::Command { input } => input.push_str(&s.replace('\n', " ")),
                    Mode::Picker(p) => {
                        p.input.push_str(&s.replace('\n', " "));
                        self.update_find();
                    }
                    _ => {
                        if self.focus == Focus::Terminal {
                            if let Some(t) = self.term.as_mut() {
                                t.paste(&s);
                            }
                        }
                    }
                }
            }
            Msg::Resize => {}
            Msg::Page(gen, p) => {
                if gen != self.book_gen {
                    return;
                }
                self.total_pages_loaded += 1;
                if self.book.add_palettes(&p) {
                    self.theme.set_palettes(&self.book.info.palettes);
                }
                let label = self.book.label(&p.href);
                self.index.add(&p, &label);
                self.book.parsed.entry(p.href.clone()).or_insert(p);
                if matches!(&self.mode, Mode::Picker(pk) if pk.kind == PickerKind::Find) {
                    self.update_find();
                }
            }
            Msg::Image(ImageMsg::Decoded(gen, src, img)) => {
                self.images.on_decoded(gen, src, img);
            }
            Msg::BookOpened(location, result) => {
                self.opening = None;
                match result {
                    Ok(book) => self.switch_book(book, &location),
                    Err(e) => self.toast(format!("Can't open {location}: {e}")),
                }
            }
            Msg::Pty(PtyMsg::Output(b)) => {
                if let Some(t) = self.term.as_mut() {
                    t.feed(&b);
                }
            }
            Msg::Pty(PtyMsg::Exited) => {
                if let Some(t) = self.term.as_mut() {
                    t.exited = true;
                    t.check_exit();
                }
                if self.focus == Focus::Terminal {
                    self.focus = Focus::Text;
                }
                self.term_visible = false;
                self.toast("The terminal exited");
            }
        }
    }

    fn on_key(&mut self, k: KeyEvent) {
        if k.kind == crossterm::event::KeyEventKind::Release {
            return;
        }
        // Ctrl-c quits from anywhere but the terminal
        if self.focus == Focus::Terminal && matches!(self.mode, Mode::Normal) {
            self.terminal_key(k);
            return;
        }
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => self.normal_key(k),
            Mode::Search { mut input, saved } => match k.code {
                KeyCode::Esc => {
                    self.cursor = saved.0;
                    self.top = saved.1;
                    self.clamp();
                }
                KeyCode::Enter => {
                    self.push_jump_from(saved.0);
                    if input.is_empty() {
                        return;
                    }
                    self.search = Some(SearchState { pattern: input, hits: Vec::new() });
                    self.refresh_search();
                    self.search_jump(true, true);
                }
                KeyCode::Backspace => {
                    if input.pop().is_none() {
                        self.cursor = saved.0;
                        self.top = saved.1;
                        self.clamp();
                        return;
                    }
                    self.incremental(&input, saved);
                    self.mode = Mode::Search { input, saved };
                }
                KeyCode::Char(c) => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) {
                        if c == 'u' {
                            input.clear();
                        } else if c == 'c' {
                            self.cursor = saved.0;
                            return;
                        }
                    } else {
                        input.push(c);
                    }
                    self.incremental(&input, saved);
                    self.mode = Mode::Search { input, saved };
                }
                _ => self.mode = Mode::Search { input, saved },
            },
            Mode::Command { mut input } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => self.run_command(&input),
                KeyCode::Backspace => {
                    if input.pop().is_some() {
                        self.mode = Mode::Command { input };
                    }
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    input.push(c);
                    self.mode = Mode::Command { input };
                }
                KeyCode::Tab => {
                    if let Some(c) = complete_command(&input) {
                        input = c;
                    }
                    self.mode = Mode::Command { input };
                }
                _ => self.mode = Mode::Command { input },
            },
            Mode::Picker(mut p) => self.picker_key(k, &mut p),
            Mode::Hints(mut h) => match k.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    h.typed.pop();
                    self.mode = Mode::Hints(h);
                }
                KeyCode::Char(c) => {
                    h.typed.push(c);
                    let matches: Vec<&HintLabel> = h.labels.iter().filter(|l| l.label.starts_with(&h.typed)).collect();
                    match matches.len() {
                        0 => {}
                        1 if matches[0].label == h.typed => {
                            let p = matches[0].payload.clone();
                            self.do_hint(h.purpose, p);
                        }
                        _ => self.mode = Mode::Hints(h),
                    }
                }
                _ => self.mode = Mode::Hints(h),
            },
            Mode::Popup(mut p) => self.popup_key(k, &mut p),
            Mode::Help { mut scroll } => match k.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    scroll += 1;
                    self.mode = Mode::Help { scroll };
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    scroll = scroll.saturating_sub(1);
                    self.mode = Mode::Help { scroll };
                }
                KeyCode::Char('d') | KeyCode::PageDown | KeyCode::Char(' ') => {
                    scroll += 10;
                    self.mode = Mode::Help { scroll };
                }
                KeyCode::Char('u') | KeyCode::PageUp => {
                    scroll = scroll.saturating_sub(10);
                    self.mode = Mode::Help { scroll };
                }
                KeyCode::Char('g') => self.mode = Mode::Help { scroll: 0 },
                KeyCode::Char('G') => self.mode = Mode::Help { scroll: usize::MAX / 2 },
                _ => {}
            },
            Mode::Visual { anchor } => match k.code {
                KeyCode::Esc | KeyCode::Char('v') | KeyCode::Char('V') => {}
                KeyCode::Char('y') | KeyCode::Enter => {
                    let t = self.lines_text(anchor, self.cursor);
                    self.copy(&t, "selection");
                }
                _ => {
                    self.mode = Mode::Visual { anchor };
                    self.normal_key(k);
                    if !matches!(self.mode, Mode::Normal) && !matches!(self.mode, Mode::Visual { .. }) {
                        return;
                    }
                    self.mode = Mode::Visual { anchor };
                }
            },
            Mode::Dialog(mut d) => match k.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    self.pending_send = None;
                }
                KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => {
                    d.selected = (d.selected + 1) % d.options.len();
                    self.mode = Mode::Dialog(d);
                }
                KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => {
                    d.selected = (d.selected + d.options.len() - 1) % d.options.len();
                    self.mode = Mode::Dialog(d);
                }
                KeyCode::Char(c @ '1'..='9') => {
                    let i = c as usize - '1' as usize;
                    if let Some((_, a)) = d.options.get(i).cloned() {
                        self.pick(a);
                    } else {
                        self.mode = Mode::Dialog(d);
                    }
                }
                KeyCode::Enter => {
                    let a = d.options[d.selected].1.clone();
                    self.pick(a);
                }
                _ => self.mode = Mode::Dialog(d),
            },
            Mode::Image { src } => match k.code {
                KeyCode::Char('o') => {
                    self.open_file(&src);
                    self.needs_clear = true;
                }
                KeyCode::Char('y') => {
                    self.copy(&src, "image path");
                    self.mode = Mode::Image { src };
                }
                _ => self.needs_clear = true,
            },
            Mode::Mark { set } => {
                if let KeyCode::Char(c) = k.code {
                    let key = self.book.source.key();
                    if set {
                        let here = self.here();
                        self.state.books.entry(key).or_default().marks.insert(c, here);
                        self.toast(format!("Mark {c} set"));
                    } else if c == '\'' || c == '`' {
                        self.back();
                    } else {
                        let loc = self.state.books.get(&key).and_then(|b| b.marks.get(&c)).cloned();
                        match loc {
                            Some(l) => self.goto_location(&l, true),
                            None => self.toast(format!("No mark {c}")),
                        }
                    }
                }
            }
        }
    }

    fn push_jump_from(&mut self, line: usize) {
        let loc = self.location_of(line);
        self.jumps.truncate(self.jump_idx);
        if self.jumps.last() != Some(&loc) {
            self.jumps.push(loc);
        }
        self.jump_idx = self.jumps.len();
    }

    fn incremental(&mut self, input: &str, saved: (usize, usize)) {
        self.cursor = saved.0;
        self.top = saved.1;
        if input.is_empty() {
            self.search = None;
            return;
        }
        self.search = Some(SearchState { pattern: input.to_string(), hits: Vec::new() });
        self.refresh_search();
        if let Some(s) = &self.search {
            if let Some(h) = s.hits.iter().find(|h| h.0 >= saved.0).or(s.hits.first()) {
                self.cursor = h.0;
                self.clamp();
            }
        }
    }

    fn terminal_key(&mut self, k: KeyEvent) {
        let tok = key_token(&k);
        if self.pending.first().is_some_and(|p| p == "ctrl-w") {
            self.pending.clear();
            match tok.as_str() {
                "." => {
                    if let Some(t) = self.term.as_mut() {
                        t.write(&[23]);
                    }
                }
                "c" | "q" => {
                    if let Some(t) = self.term.as_mut() {
                        t.kill();
                    }
                    self.term_visible = false;
                    self.focus = Focus::Text;
                }
                "h" | "left" => {
                    self.focus = if self.sidebar_visible { Focus::Sidebar } else { Focus::Text };
                }
                _ => self.focus = Focus::Text,
            }
            return;
        }
        if tok == "ctrl-w" {
            self.pending = vec![tok];
            return;
        }
        if let Some(t) = self.term.as_mut() {
            if t.scroll > 0
                && k.modifiers.contains(KeyModifiers::SHIFT)
                && matches!(k.code, KeyCode::PageUp | KeyCode::PageDown)
            {
                if k.code == KeyCode::PageUp {
                    t.scroll += t.rows as usize / 2;
                } else {
                    t.scroll = t.scroll.saturating_sub(t.rows as usize / 2);
                }
                return;
            }
            if k.modifiers.contains(KeyModifiers::SHIFT) && k.code == KeyCode::PageUp {
                t.scroll += t.rows as usize / 2;
                return;
            }
            t.key(k);
        }
    }

    fn sidebar_key(&mut self, tok: &str) -> bool {
        let n = self.sidebar_items.len();
        match tok {
            "j" | "down" => self.sidebar_sel = (self.sidebar_sel + 1).min(n.saturating_sub(1)),
            "k" | "up" => self.sidebar_sel = self.sidebar_sel.saturating_sub(1),
            "g" | "home" => self.sidebar_sel = 0,
            "G" | "end" => self.sidebar_sel = n.saturating_sub(1),
            "ctrl-d" => self.sidebar_sel = (self.sidebar_sel + 10).min(n.saturating_sub(1)),
            "ctrl-u" => self.sidebar_sel = self.sidebar_sel.saturating_sub(10),
            "enter" | "l" | "right" | "o" => {
                self.sidebar_open(self.sidebar_sel);
                if tok == "enter" || tok == "o" {
                    self.focus = Focus::Text;
                    if self.geo.sidebar_overlay {
                        self.sidebar_visible = true;
                    }
                }
            }
            "h" | "left" => {
                // Go to the chapter of this item
                let i = self.sidebar_sel;
                if let Some(it) = self.sidebar_items.get(i) {
                    if it.depth > 0 {
                        if let Some(p) = self.sidebar_items[..i].iter().rposition(|x| x.depth == 0) {
                            self.sidebar_sel = p;
                        }
                    }
                }
            }
            "za" | "space" => {
                if let Some(it) = self.sidebar_items.get(self.sidebar_sel).cloned() {
                    if let Some(l) = it.heading_line {
                        if let Some(h) = self.layout.headings.iter().position(|h| h.line == l) {
                            self.fold_heading(h, None);
                        }
                    }
                }
            }
            "esc" | "tab" | "q" => self.focus = Focus::Text,
            _ => return false,
        }
        true
    }

    fn normal_key(&mut self, k: KeyEvent) {
        let tok = key_token(&k);
        if self.focus == Focus::Sidebar && self.pending.is_empty() && self.sidebar_key(&tok) {
            return;
        }
        if self.focus == Focus::Sidebar && tok == "ctrl-w" {
            self.pending = vec![tok];
            return;
        }
        if self.focus == Focus::Sidebar && self.pending.first().is_some_and(|p| p == "ctrl-w") {
            self.pending.clear();
            match tok.as_str() {
                "j" | "l" | "w" | "ctrl-w" | "right" | "down" => {
                    self.focus =
                        if self.term_visible && tok != "l" && tok != "right" { Focus::Terminal } else { Focus::Text }
                }
                _ => self.focus = Focus::Text,
            }
            return;
        }
        if tok == "esc" {
            self.pending.clear();
            self.count = None;
            self.selected_link = None;
            if self.search.is_some() {
                self.search = None;
            }
            return;
        }
        if self.pending.is_empty() {
            if let KeyCode::Char(c @ '0'..='9') = k.code {
                if !k.modifiers.contains(KeyModifiers::CONTROL) && (c != '0' || self.count.is_some()) {
                    let d = c as usize - '0' as usize;
                    self.count = Some(self.count.unwrap_or(0).saturating_mul(10).saturating_add(d).min(100_000));
                    return;
                }
            }
        }
        self.pending.push(tok);
        match self.keymap.lookup(&self.pending) {
            Lookup::Action(a) => {
                self.pending.clear();
                let count = self.count.take();
                self.action(a, count);
            }
            Lookup::Pending => {}
            Lookup::None => {
                let last = self.pending.pop();
                let had = !self.pending.is_empty();
                self.pending.clear();
                // Try the last key on its own ("gq" → "q")
                if had {
                    if let Some(l) = last {
                        if let Lookup::Action(a) = self.keymap.lookup(&[l]) {
                            let count = self.count.take();
                            self.action(a, count);
                            return;
                        }
                    }
                }
                self.count = None;
            }
        }
    }

    pub fn action(&mut self, a: Action, count: Option<usize>) {
        let n = count.unwrap_or(1) as isize;
        let h = self.view_h() as isize;
        if !matches!(a, Action::NextLink | Action::PrevLink | Action::Open | Action::Peek)
            && !matches!(a, Action::LinkHints | Action::CopyUrlHints)
        {
            self.selected_link = None;
        }
        match a {
            Action::Down => self.move_cursor(n),
            Action::Up => self.move_cursor(-n),
            Action::HalfDown => self.page_move(h / 2 * n),
            Action::HalfUp => self.page_move(-(h / 2) * n),
            Action::PageDown => self.page_move((h - 2).max(1) * n),
            Action::PageUp => self.page_move(-(h - 2).max(1) * n),
            Action::ScrollDown => self.scroll_by(n),
            Action::ScrollUp => self.scroll_by(-n),
            Action::Top => {
                self.push_jump();
                self.cursor = count.map(|c| c.saturating_sub(1)).unwrap_or(0);
                if count.is_none() {
                    self.top = 0;
                }
                self.clamp();
            }
            Action::Bottom => {
                self.push_jump();
                self.cursor = match count {
                    Some(c) => c.saturating_sub(1),
                    None => self.layout.lines.len().saturating_sub(1),
                };
                self.clamp();
            }
            Action::ScreenTop => {
                self.cursor = self.top + self.config.scrolloff.min(self.top);
                self.clamp();
            }
            Action::ScreenMiddle => {
                let n = self.layout.lines.len();
                self.cursor = (self.top + (h as usize).min(n.saturating_sub(self.top)) / 2).min(n.saturating_sub(1));
                self.clamp();
            }
            Action::ScreenBottom => {
                self.cursor = (self.top + h as usize).saturating_sub(1 + self.config.scrolloff);
                self.clamp();
            }
            Action::Center => {
                self.top = self.cursor.saturating_sub(h as usize / 2);
                self.clamp();
            }
            Action::CursorTop => {
                self.top = self.cursor.saturating_sub(self.config.scrolloff);
                self.clamp();
            }
            Action::CursorBottom => {
                self.top = (self.cursor + self.config.scrolloff + 1).saturating_sub(h as usize);
                self.clamp();
            }
            Action::Percent => {
                let p = count.unwrap_or(50).min(100);
                self.push_jump();
                self.cursor = self.layout.lines.len().saturating_sub(1) * p / 100;
                self.clamp();
            }
            Action::NextPara | Action::PrevPara => {
                let fwd = a == Action::NextPara;
                for _ in 0..n {
                    self.cursor = self.find_line(fwd, |l, _| l.text().trim().is_empty() && l.fill.is_none());
                }
                self.clamp();
            }
            Action::NextSection | Action::PrevSection => {
                let fwd = a == Action::NextSection;
                for _ in 0..n {
                    self.cursor = self.find_line(fwd, |l, _| l.heading.is_some());
                }
                self.top = self.cursor.saturating_sub(1);
                self.clamp();
            }
            Action::NextBlock | Action::PrevBlock => {
                let fwd = a == Action::NextBlock;
                for _ in 0..n {
                    self.jump_target(fwd, |k| matches!(k, TargetKind::Term { .. } | TargetKind::Code { .. }));
                }
            }
            Action::NextFigure | Action::PrevFigure => {
                let fwd = a == Action::NextFigure;
                for _ in 0..n {
                    self.jump_target(fwd, |k| matches!(k, TargetKind::Figure { .. } | TargetKind::Table { .. }));
                }
            }
            Action::NextChapter => self.chapter_step(n),
            Action::PrevChapter => self.chapter_step(-n),
            Action::ScrollLeft => self.hscroll = self.hscroll.saturating_sub(8 * n as usize),
            Action::ScrollRight => {
                let max = self
                    .layout
                    .lines
                    .iter()
                    .skip(self.top)
                    .take(h as usize)
                    .filter(|l| l.nowrap)
                    .map(|l| l.width())
                    .max()
                    .unwrap_or(0);
                self.hscroll = (self.hscroll + 8 * n as usize).min(max.saturating_sub(self.width / 2));
            }
            Action::Search => self.mode = Mode::Search { input: String::new(), saved: (self.cursor, self.top) },
            Action::SearchNext => {
                self.push_jump();
                for _ in 0..n {
                    self.search_jump(true, false);
                }
            }
            Action::SearchPrev => {
                self.push_jump();
                for _ in 0..n {
                    self.search_jump(false, false);
                }
            }
            Action::SearchWord => {
                if let Some(w) = self.word_at_cursor() {
                    self.search = Some(SearchState { pattern: w.to_lowercase(), hits: Vec::new() });
                    self.refresh_search();
                    self.search_jump(true, false);
                }
            }
            Action::Find => self.open_find(),
            Action::Chapters => self.open_chapters(),
            Action::LinkHints => self.start_hints(HintPurpose::OpenLink),
            Action::CopyUrlHints => self.start_hints(HintPurpose::CopyUrl),
            Action::CopyHints => self.start_hints(HintPurpose::Copy),
            Action::YankCommands => self.yank_cursor('c'),
            Action::YankOutput => self.yank_cursor('o'),
            Action::YankBlock => self.yank_cursor('b'),
            Action::YankLine => self.yank_cursor('y'),
            Action::Send | Action::SendRun => {
                let run = a == Action::SendRun;
                match self.target_at_cursor().filter(|t| self.command_text(*t).is_some()) {
                    Some(t) => self.send_target(t, run),
                    None => self.start_hints(HintPurpose::Send { run }),
                }
            }
            Action::Open => self.open_at_cursor(),
            Action::Peek => self.peek(),
            Action::NextLink | Action::PrevLink => self.cycle_link(a == Action::NextLink),
            Action::FoldToggle => self.fold_at_cursor(None),
            Action::FoldOpen => self.fold_at_cursor(Some(false)),
            Action::FoldClose => self.fold_at_cursor(Some(true)),
            Action::FoldAll => self.fold_all(true),
            Action::UnfoldAll => self.fold_all(false),
            Action::Back => self.back(),
            Action::Forward => self.forward(),
            Action::SetMark => self.mode = Mode::Mark { set: true },
            Action::GotoMark => self.mode = Mode::Mark { set: false },
            Action::Bookmark => self.add_bookmark(),
            Action::Bookmarks => self.open_bookmarks(),
            Action::Visual => self.mode = Mode::Visual { anchor: self.cursor },
            Action::Command => self.mode = Mode::Command { input: String::new() },
            Action::Help => self.mode = Mode::Help { scroll: 0 },
            Action::Quit => self.quit = true,
            Action::ToggleSidebar => {
                if self.geo.frame.width < 100 {
                    // Narrow: the sidebar is an overlay that has the focus
                    if self.focus == Focus::Sidebar {
                        self.focus = Focus::Text;
                    } else {
                        self.sidebar_visible = true;
                        self.focus = Focus::Sidebar;
                        self.sidebar_sel = self.sidebar_current();
                    }
                } else {
                    self.sidebar_visible = !self.sidebar_visible;
                    if !self.sidebar_visible && self.focus == Focus::Sidebar {
                        self.focus = Focus::Text;
                    }
                }
                self.state.sidebar = Some(self.sidebar_visible);
                self.needs_clear = true;
            }
            Action::FocusSidebar => {
                self.sidebar_visible = true;
                self.focus = Focus::Sidebar;
                self.sidebar_sel = self.sidebar_current();
            }
            Action::ToggleTerminal => self.toggle_terminal(),
            Action::FocusTerminal => {
                if self.term.as_ref().is_some_and(|t| !t.exited) {
                    self.term_visible = true;
                    self.focus = Focus::Terminal;
                } else {
                    self.start_terminal();
                    if self.term.is_some() {
                        self.focus = Focus::Terminal;
                    }
                }
            }
            Action::ToggleColors => {
                self.theme.mode = match self.theme.mode {
                    ColorMode::Terminal => ColorMode::Book,
                    ColorMode::Book => ColorMode::Terminal,
                };
                self.state.colors = Some(self.theme.mode);
                self.needs_clear = true;
                self.toast(match self.theme.mode {
                    ColorMode::Terminal => "Colors: your terminal's palette",
                    ColorMode::Book => "Colors: the book's palette",
                });
            }
            Action::ToggleDark => {
                // In terminal colors the terminal decides the background, so
                // light and dark switch to the book's colors
                if self.theme.mode == ColorMode::Terminal {
                    self.theme.mode = ColorMode::Book;
                    self.state.colors = Some(ColorMode::Book);
                }
                self.theme.dark = !self.theme.dark;
                self.state.dark = Some(self.theme.dark);
                self.needs_clear = true;
                self.toast(if self.theme.dark {
                    "The book's dark colors (Space c: your terminal's colors)"
                } else {
                    "The book's light colors (Space c: your terminal's colors)"
                });
            }
            Action::ToggleMouse => {
                self.mouse = !self.mouse;
                self.mouse_changed = true;
                self.state.mouse = Some(self.mouse);
                self.toast(if self.mouse {
                    "Mouse on (Shift-drag selects text)"
                } else {
                    "Mouse off (the terminal selects text)"
                });
            }
            Action::ToggleImages => {
                if self.images.picker.is_none() {
                    self.toast("Images aren't available in this terminal");
                } else {
                    self.images_on = !self.images_on;
                    self.layout_dirty = true;
                    self.needs_clear = true;
                    self.toast(if self.images_on { "Images on" } else { "Images off" });
                }
            }
            Action::ToggleCodeStyle => self.set_code_border(!self.theme.code_border),
            Action::ChooseTarget => self.open_targets(),
            Action::OpenBook => self.open_library(),
            Action::OpenWeb => self.open_web(),
            Action::WiderText => {
                self.config.width = (self.config.width + 10).min(400);
                self.layout_dirty = true;
                self.compute_geo(self.geo.frame);
                self.toast(format!("Width {}", self.config.width));
            }
            Action::NarrowerText => {
                self.config.width = self.config.width.saturating_sub(10).max(40);
                self.layout_dirty = true;
                self.compute_geo(self.geo.frame);
                self.toast(format!("Width {}", self.config.width));
            }
        }
    }

    pub fn set_code_border(&mut self, border: bool) {
        self.theme.code_border = border;
        self.state.code_blocks = Some(if border { "border" } else { "fill" }.into());
        self.needs_clear = true;
        self.toast(if border { "Code blocks with a border" } else { "Code blocks with a background" });
    }

    fn add_bookmark(&mut self) {
        let here = self.here();
        let section = self
            .layout
            .heading_at(self.cursor)
            .map(|h| {
                let h = &self.layout.headings[h];
                match &h.number {
                    Some(n) => format!("{n} {}", h.title),
                    None => h.title.clone(),
                }
            })
            .unwrap_or_else(|| self.page.title.clone());
        let line = self.lines_text(self.cursor, self.cursor);
        let line = line.trim();
        let label = if line.is_empty() || section.ends_with(line) || line.ends_with(&section) {
            section.clone()
        } else {
            format!("{section}: {line}")
        };
        let label: String = label.chars().take(90).collect();
        let key = self.book.source.key();
        self.state.books.entry(key).or_default().bookmarks.push(Bookmark { at: here, label });
        self.state.save();
        self.toast(format!("Bookmarked: {section}"));
    }

    fn open_web(&mut self) {
        let anchor =
            self.layout.heading_at(self.cursor).and_then(|h| self.layout.headings[h].id.clone()).or_else(|| {
                // The nearest anchor above the cursor
                self.layout
                    .anchors
                    .iter()
                    .filter(|(_, l)| **l <= self.cursor)
                    .max_by_key(|(_, l)| **l)
                    .map(|(a, _)| a.clone())
            });
        let path = match &anchor {
            Some(a) => format!("{}#{a}", self.page.href),
            None => self.page.href.clone(),
        };
        let url = self
            .book
            .source
            .web_url(&path)
            .or_else(|| self.book.info.site_url.as_ref().map(|s| format!("{s}{path}")))
            .or_else(|| self.book.source.local_path(&self.page.href).map(|p| format!("file://{}", p.display())));
        match url {
            Some(u) => {
                let _ = open::that_detached(&u);
                self.toast(format!("Opened {u}"));
            }
            None => self.toast("This book has no web address"),
        }
    }

    fn find_line(&self, fwd: bool, pred: impl Fn(&crate::layout::Line, usize) -> bool) -> usize {
        let n = self.layout.lines.len();
        if fwd {
            let mut i = self.cursor + 1;
            while i < n {
                if pred(&self.layout.lines[i], i) && !pred(&self.layout.lines[i - 1], i - 1) {
                    return i;
                }
                i += 1;
            }
            n.saturating_sub(1)
        } else {
            let mut i = self.cursor;
            while i > 0 {
                i -= 1;
                if pred(&self.layout.lines[i], i) && (i == 0 || !pred(&self.layout.lines[i - 1], i - 1)) {
                    return i;
                }
            }
            0
        }
    }

    fn jump_target(&mut self, fwd: bool, pred: impl Fn(&TargetKind) -> bool) {
        let cur = self.target_at_cursor();
        let t = if fwd {
            self.layout
                .targets
                .iter()
                .enumerate()
                .find(|(i, t)| pred(&t.kind) && t.start > self.cursor && Some(*i) != cur)
        } else {
            self.layout
                .targets
                .iter()
                .enumerate()
                .rev()
                .find(|(i, t)| pred(&t.kind) && t.start < self.cursor && Some(*i) != cur)
        };
        match t {
            Some((_, t)) => {
                let (s, e) = (t.start, t.end);
                self.cursor = (s + 1).min(e.saturating_sub(1)).max(s);
                // Show the whole block if it fits
                let h = self.view_h();
                if e > self.top + h || s < self.top {
                    self.top = s.saturating_sub(2);
                }
                self.clamp();
            }
            None => self.toast(if fwd { "No more blocks below" } else { "No more blocks above" }),
        }
    }

    fn cycle_link(&mut self, fwd: bool) {
        let links = &self.screen_links;
        if links.is_empty() {
            self.toast("No links on screen");
            return;
        }
        let cur = self.selected_link.and_then(|(line, l)| links.iter().position(|s| s.line == line && s.link == l));
        let next = match cur {
            Some(i) => {
                if fwd {
                    (i + 1) % links.len()
                } else {
                    (i + links.len() - 1) % links.len()
                }
            }
            None => {
                if fwd {
                    links.iter().position(|s| s.line >= self.cursor).unwrap_or(0)
                } else {
                    links.iter().rposition(|s| s.line <= self.cursor).unwrap_or(links.len() - 1)
                }
            }
        };
        let s = links[next].clone();
        self.selected_link = Some((s.line, s.link));
        self.cursor = s.line;
        self.clamp();
        let href = self.page.links[s.link].href.clone();
        self.toast(href);
    }

    fn picker_key(&mut self, k: KeyEvent, p: &mut Picker) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let visible = Self::filtered_items(p);
        let n = visible.len();
        let mv = |p: &mut Picker, d: isize| {
            if n > 0 {
                p.selected = (p.selected as isize + d).clamp(0, n as isize - 1) as usize;
            }
        };
        match k.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                if let Some(i) = visible.get(p.selected) {
                    let a = p.items[*i].action.clone();
                    self.pick(a);
                } else if p.kind == PickerKind::Library && !p.input.trim().is_empty() {
                    // A URL or a path
                    let loc = p.input.trim().to_string();
                    self.mode = Mode::Normal;
                    self.open_book(&loc);
                }
                return;
            }
            KeyCode::Down | KeyCode::Tab => mv(p, 1),
            KeyCode::Up | KeyCode::BackTab => mv(p, -1),
            KeyCode::PageDown => mv(p, 10),
            KeyCode::PageUp => mv(p, -10),
            KeyCode::Char('n') | KeyCode::Char('j') if ctrl => mv(p, 1),
            KeyCode::Char('p') | KeyCode::Char('k') if ctrl => mv(p, -1),
            KeyCode::Char('d') if ctrl => mv(p, 10),
            KeyCode::Char('u') if ctrl => {
                p.input.clear();
                p.selected = 0;
            }
            KeyCode::Char('c') if ctrl => return,
            KeyCode::Char('d') if p.kind == PickerKind::Bookmarks && p.input.is_empty() => {
                if let Some(i) = visible.get(p.selected).copied() {
                    if let PickAction::Location(loc) = &p.items[i].action {
                        let key = self.book.source.key();
                        if let Some(b) = self.state.books.get_mut(&key) {
                            b.bookmarks.retain(|x| &x.at != loc);
                        }
                        self.state.save();
                        p.items.remove(i);
                        p.selected = p.selected.min(p.items.len().saturating_sub(1));
                        if p.items.is_empty() {
                            return;
                        }
                    }
                }
            }
            KeyCode::Char(c) if !ctrl => {
                p.input.push(c);
                p.selected = 0;
            }
            KeyCode::Backspace => {
                p.input.pop();
                p.selected = 0;
            }
            _ => {}
        }
        let kind = p.kind;
        self.mode = Mode::Picker(std::mem::replace(
            p,
            Picker { kind, title: String::new(), input: String::new(), items: Vec::new(), selected: 0, scroll: 0 },
        ));
        if kind == PickerKind::Find && matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace) && !ctrl
            || kind == PickerKind::Find && ctrl && k.code == KeyCode::Char('u')
        {
            self.update_find();
        }
    }

    fn popup_key(&mut self, k: KeyEvent, p: &mut Popup) {
        let n = p.layout.lines.len();
        let tok = key_token(&k);
        match tok.as_str() {
            "esc" | "q" | "K" => return,
            "j" | "down" | "ctrl-e" => p.scroll = (p.scroll + 1).min(n.saturating_sub(1)),
            "k" | "up" | "ctrl-y" => p.scroll = p.scroll.saturating_sub(1),
            "ctrl-d" | "space" | "pagedown" => p.scroll = (p.scroll + 10).min(n.saturating_sub(1)),
            "ctrl-u" | "pageup" => p.scroll = p.scroll.saturating_sub(10),
            "h" | "left" => p.hscroll = p.hscroll.saturating_sub(8),
            "l" | "right" => p.hscroll += 8,
            "g" => p.scroll = 0,
            "G" => p.scroll = n.saturating_sub(1),
            "y" => {
                let t: Vec<String> = p.layout.lines.iter().map(|l| l.text().trim_end().to_string()).collect();
                let t = t.join("\n");
                self.copy(t.trim_matches('\n'), "text");
            }
            "enter" => {
                if let Some((href, anchor)) = p.goto.clone() {
                    self.goto(&href, anchor.as_deref(), true);
                    return;
                }
            }
            "f" => {
                // Open the first external link in the popup
                let link = p.layout.lines.iter().flat_map(|l| l.segs.iter()).find_map(|s| s.link);
                if let Some(l) = link {
                    let link = p.page.links[l].clone();
                    self.follow(&link);
                    return;
                }
            }
            _ => {}
        }
        let taken = std::mem::replace(
            p,
            Popup {
                title: String::new(),
                layout: Layout::default(),
                page: Arc::new(Page::default()),
                scroll: 0,
                hscroll: 0,
                goto: None,
                wide: false,
            },
        );
        self.mode = Mode::Popup(taken);
    }

    pub fn run_command(&mut self, input: &str) {
        let input = input.trim();
        let (cmd, arg) = match input.split_once(' ') {
            Some((c, a)) => (c, a.trim()),
            None => (input, ""),
        };
        if let Ok(n) = cmd.parse::<usize>() {
            // :5 opens chapter 5
            match self.book.find(&n.to_string()) {
                Some(h) => self.goto(&h, None, true),
                None => self.toast(format!("No chapter {n}")),
            }
            return;
        }
        match cmd {
            "q" | "quit" | "q!" | "wq" | "x" => self.quit = true,
            "toc" | "chapters" => self.open_chapters(),
            "open" | "o" | "e" | "book" | "library" if !arg.is_empty() || cmd != "e" => self.open_book(arg),
            "ch" | "chapter" | "c" => match self.book.find(arg) {
                Some(h) => self.goto(&h, None, true),
                None => self.toast(format!("No chapter {arg:?}")),
            },
            "tool" => match self.book.tool(arg) {
                Some((href, anchor)) => self.goto(&href, Some(&anchor), true),
                None => self.toast(format!("No tool {arg:?} in this book")),
            },
            "find" | "search" | "s" => {
                self.open_find();
                if let Mode::Picker(p) = &mut self.mode {
                    p.input = arg.to_string();
                }
                self.update_find();
            }
            "colors" | "colours" => {
                self.theme.mode = match arg {
                    "book" => ColorMode::Book,
                    "terminal" => ColorMode::Terminal,
                    _ => match self.theme.mode {
                        ColorMode::Terminal => ColorMode::Book,
                        ColorMode::Book => ColorMode::Terminal,
                    },
                };
                self.state.colors = Some(self.theme.mode);
                self.needs_clear = true;
            }
            "code" => match arg {
                "border" => self.set_code_border(true),
                "fill" | "background" => self.set_code_border(false),
                _ => self.set_code_border(!self.theme.code_border),
            },
            "light" => {
                self.theme.mode = ColorMode::Book;
                self.state.colors = Some(ColorMode::Book);
                self.theme.dark = false;
                self.state.dark = Some(false);
                self.needs_clear = true;
            }
            "dark" => {
                self.theme.mode = ColorMode::Book;
                self.state.colors = Some(ColorMode::Book);
                self.theme.dark = true;
                self.state.dark = Some(true);
                self.needs_clear = true;
            }
            "width" => match arg.parse::<usize>() {
                Ok(w) if w >= 30 => {
                    self.config.width = w;
                    self.layout_dirty = true;
                    self.compute_geo(self.geo.frame);
                }
                _ => self.toast("Usage: :width 80"),
            },
            "set" => {
                let (k, v) = arg.split_once('=').unwrap_or((arg, ""));
                match k.trim() {
                    "width" => self.run_command(&format!("width {v}")),
                    "mouse" | "nomouse" => {
                        self.mouse = k == "mouse" && v != "off" && v != "false";
                        self.mouse_changed = true;
                    }
                    "images" | "noimages" => {
                        self.images_on = k == "images" && v != "off" && v != "false" && self.images.enabled();
                        self.layout_dirty = true;
                        self.needs_clear = true;
                    }
                    "fold" => {
                        if let Ok(n) = v.trim().parse() {
                            self.config.fold_output_after = n;
                            self.layout_dirty = true;
                        }
                    }
                    "scrolloff" | "so" => {
                        if let Ok(n) = v.trim().parse() {
                            self.config.scrolloff = n;
                        }
                    }
                    "smooth" => self.config.smooth_scroll = v != "off" && v != "false",
                    other => self.toast(format!("Unknown setting {other}")),
                }
            }
            "mouse" => {
                self.mouse = arg != "off";
                self.mouse_changed = true;
            }
            "images" if arg.is_empty() => {
                let state = if self.images_on { "on" } else { "off" };
                self.toast(format!("Images {state}: {}", self.images.describe()));
            }
            "images" => {
                self.images_on = arg != "off" && self.images.enabled();
                self.layout_dirty = true;
                self.needs_clear = true;
            }
            "target" | "send" => match arg {
                "tmux" => self.pick(PickAction::SendTo(SendTo::Tmux)),
                "terminal" | "term" => self.pick(PickAction::SendTo(SendTo::Terminal)),
                "clipboard" | "copy" => self.pick(PickAction::SendTo(SendTo::Clipboard)),
                "auto" => {
                    self.send_to = None;
                    self.toast(format!("Commands go to: {}", self.target_label()));
                }
                "" => self.open_targets(),
                other => self.toast(format!("Unknown target {other} (tmux, terminal, clipboard)")),
            },
            "run" => match arg {
                "docker" => self.pick(PickAction::RunIn(RunIn::Docker)),
                "local" => self.pick(PickAction::RunIn(RunIn::Local)),
                _ => self.toast("Usage: :run docker or :run local"),
            },
            "terminal" | "term" => self.toggle_terminal(),
            "sidebar" | "outline" => self.action(Action::ToggleSidebar, None),
            "help" | "h" | "keys" => self.mode = Mode::Help { scroll: 0 },
            "fold" => self.fold_all(true),
            "unfold" => self.fold_all(false),
            "bookmark" | "mark" => self.add_bookmark(),
            "bookmarks" | "marks" => self.open_bookmarks(),
            "web" | "browser" => self.open_web(),
            "next" | "n" => self.chapter_step(1),
            "prev" | "previous" | "p" => self.chapter_step(-1),
            "copy" | "yank" | "y" => match arg {
                "output" => self.yank_cursor('o'),
                "block" => self.yank_cursor('b'),
                _ => self.yank_cursor('c'),
            },
            "" => {}
            other => {
                if let Some(h) = self.book.find(input) {
                    self.goto(&h, None, true);
                } else {
                    self.toast(format!("Unknown command :{other} (try :help)"));
                }
            }
        }
    }

    // ---------------------------------------------------------------- mouse

    fn on_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        let inside =
            |r: Option<Rect>| r.is_some_and(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height);
        // Popups and pickers first
        match &mut self.mode {
            Mode::Popup(p) => {
                match m.kind {
                    MouseEventKind::ScrollDown => p.scroll = (p.scroll + 3).min(p.layout.lines.len().saturating_sub(1)),
                    MouseEventKind::ScrollUp => p.scroll = p.scroll.saturating_sub(3),
                    MouseEventKind::Down(MouseButton::Left) => self.mode = Mode::Normal,
                    _ => {}
                }
                return;
            }
            Mode::Help { scroll } => {
                match m.kind {
                    MouseEventKind::ScrollDown => *scroll += 3,
                    MouseEventKind::ScrollUp => *scroll = scroll.saturating_sub(3),
                    MouseEventKind::Down(_) => self.mode = Mode::Normal,
                    _ => {}
                }
                return;
            }
            Mode::Picker(p) => {
                match m.kind {
                    MouseEventKind::ScrollDown => p.selected = (p.selected + 1).min(p.items.len().saturating_sub(1)),
                    MouseEventKind::ScrollUp => p.selected = p.selected.saturating_sub(1),
                    MouseEventKind::Down(MouseButton::Left) => {
                        if let Some(row) = picker_row_at(&self.geo, p, y) {
                            let vis = Self::filtered_items(p);
                            if let Some(i) = vis.get(row) {
                                let a = p.items[*i].action.clone();
                                self.pick(a);
                            }
                        } else {
                            self.mode = Mode::Normal;
                        }
                    }
                    _ => {}
                }
                return;
            }
            Mode::Dialog(d) => {
                if let MouseEventKind::Down(MouseButton::Left) = m.kind {
                    if let Some(i) = dialog_option_at(&self.geo, d, y) {
                        let a = d.options[i].1.clone();
                        self.pick(a);
                    }
                }
                return;
            }
            Mode::Image { .. } | Mode::Hints(_) => {
                if let MouseEventKind::Down(_) = m.kind {
                    self.mode = Mode::Normal;
                    self.needs_clear = true;
                }
                return;
            }
            _ => {}
        }
        // Dragging borders
        if let Some(d) = self.drag {
            match m.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    match d {
                        Drag::SidebarBorder => {
                            self.sidebar_width = x.saturating_sub(self.geo.frame.x).clamp(16, self.geo.frame.width / 2);
                            self.state.sidebar_width = Some(self.sidebar_width);
                        }
                        Drag::TermBorder => {
                            if let Some(t) = self.geo.term {
                                let right = t.height == self.geo.main.height;
                                let frame = self.geo.frame;
                                self.term_ratio = if right {
                                    1.0 - (x.saturating_sub(self.geo.main.x) as f32
                                        / (self.geo.main.width + t.width) as f32)
                                } else {
                                    1.0 - (y.saturating_sub(frame.y) as f32 / (frame.height.saturating_sub(1)) as f32)
                                }
                                .clamp(0.15, 0.85);
                            }
                        }
                        Drag::Scrollbar => self.scrollbar_jump(y),
                        Drag::Select { anchor } => {
                            if y < self.geo.text.y {
                                self.scroll_by(-1);
                            } else if y >= self.geo.text.y + self.geo.text.height {
                                self.scroll_by(1);
                            }
                            let line = self.line_at_y(y);
                            self.cursor = line;
                            self.clamp();
                            if line != anchor {
                                self.mode = Mode::Visual { anchor };
                            }
                        }
                    }
                    self.layout_dirty |= matches!(d, Drag::SidebarBorder | Drag::TermBorder);
                    return;
                }
                MouseEventKind::Up(_) => {
                    self.drag = None;
                    if let (Drag::Select { anchor }, Mode::Visual { .. }) = (d, &self.mode) {
                        let t = self.lines_text(anchor, self.cursor);
                        self.copy(&t, "selection");
                        self.mode = Mode::Normal;
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(t) = self.geo.term {
            let border =
                if t.height == self.geo.main.height { x + 1 == t.x || x == t.x } else { y + 1 == t.y || y == t.y };
            if border
                && matches!(m.kind, MouseEventKind::Down(MouseButton::Left))
                && !inside(Some(Rect {
                    x: t.x + 1,
                    y: t.y + 1,
                    width: t.width.saturating_sub(2),
                    height: t.height.saturating_sub(2),
                }))
            {
                self.drag = Some(Drag::TermBorder);
                return;
            }
            if inside(Some(t)) {
                match m.kind {
                    MouseEventKind::Down(_) => self.focus = Focus::Terminal,
                    k @ (MouseEventKind::ScrollUp | MouseEventKind::ScrollDown) => {
                        if let Some(tp) = self.term.as_mut() {
                            tp.mouse(k);
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        if let Some(s) = self.geo.sidebar {
            if x == s.x + s.width - 1
                && matches!(m.kind, MouseEventKind::Down(MouseButton::Left))
                && !self.geo.sidebar_overlay
            {
                self.drag = Some(Drag::SidebarBorder);
                return;
            }
            if inside(Some(s)) {
                match m.kind {
                    MouseEventKind::ScrollDown => self.sidebar_scroll += 3,
                    MouseEventKind::ScrollUp => self.sidebar_scroll = self.sidebar_scroll.saturating_sub(3),
                    MouseEventKind::Down(MouseButton::Left) => {
                        let row = (y - s.y) as usize + self.sidebar_scroll;
                        if row >= 1 {
                            let i = row - 1;
                            if i < self.sidebar_items.len() {
                                self.sidebar_sel = i;
                                self.sidebar_open(i);
                                if self.geo.sidebar_overlay {
                                    self.focus = Focus::Text;
                                }
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        if let Some(sb) = self.geo.scrollbar {
            if x == sb.x && y >= sb.y && y < sb.y + sb.height {
                if let MouseEventKind::Down(MouseButton::Left) = m.kind {
                    self.drag = Some(Drag::Scrollbar);
                    self.scrollbar_jump(y);
                    return;
                }
            }
        }
        match m.kind {
            MouseEventKind::ScrollDown => {
                self.scroll_by(3);
                if self.focus == Focus::Terminal {
                    self.focus = Focus::Text;
                }
            }
            MouseEventKind::ScrollUp => self.scroll_by(-3),
            MouseEventKind::ScrollRight => self.hscroll += 4,
            MouseEventKind::ScrollLeft => self.hscroll = self.hscroll.saturating_sub(4),
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = Focus::Text;
                if matches!(self.mode, Mode::Visual { .. }) {
                    self.mode = Mode::Normal;
                }
                if y < self.geo.text.y || y >= self.geo.text.y + self.geo.text.height {
                    return;
                }
                let line = self.line_at_y(y);
                // A link?
                if let Some(sl) = self.screen_links.iter().find(|s| s.y == y && x >= s.x0 && x < s.x1).cloned() {
                    self.cursor = line;
                    self.clamp();
                    let link = self.page.links[sl.link].clone();
                    self.follow(&link);
                    return;
                }
                // A button?
                let col = self.col_at(line, x);
                if let Some(b) = self
                    .layout
                    .buttons
                    .iter()
                    .find(|b| b.line == line && col >= b.col && col < b.col + b.width)
                    .cloned()
                {
                    self.cursor = line;
                    match b.action {
                        ButtonAction::Copy => {
                            let (text, what) = self.target_text(b.target, 'c');
                            self.copy(&text, what);
                        }
                        ButtonAction::Send => self.send_target(b.target, false),
                        ButtonAction::Toggle => {
                            let unit = self.layout.targets[b.target].unit;
                            self.toggle_unit(unit);
                        }
                    }
                    return;
                }
                self.cursor = line;
                self.clamp();
                if let Some(t) = self.layout.target_at(line) {
                    match self.layout.targets[t].kind {
                        TargetKind::Heading | TargetKind::Callout => {
                            if self.layout.targets[t].start == line {
                                self.fold_at_cursor(None);
                                return;
                            }
                        }
                        TargetKind::Figure { .. } if self.layout.lines[line].image.is_some() => {
                            self.open_at_cursor();
                            return;
                        }
                        _ => {}
                    }
                }
                self.drag = Some(Drag::Select { anchor: line });
            }
            MouseEventKind::Down(MouseButton::Right) => {
                // Right click: copy the block under the mouse
                let line = self.line_at_y(y);
                if let Some(t) = self.layout.target_at(line) {
                    let (text, what) = self.target_text(t, 'c');
                    self.copy(&text, what);
                }
            }
            MouseEventKind::Down(MouseButton::Middle) => {
                let line = self.line_at_y(y);
                self.cursor = line;
                self.peek();
            }
            _ => {}
        }
    }

    fn scrollbar_jump(&mut self, y: u16) {
        let Some(sb) = self.geo.scrollbar else { return };
        let frac = (y.saturating_sub(sb.y)) as f32 / (sb.height.max(1) as f32);
        let n = self.layout.lines.len();
        let h = self.view_h();
        self.top = ((n.saturating_sub(h)) as f32 * frac).round() as usize;
        self.cursor = self.cursor.clamp(self.top, (self.top + h).saturating_sub(1));
        self.clamp();
    }

    fn line_at_y(&self, y: u16) -> usize {
        let y = y.clamp(self.geo.text.y, self.geo.text.y + self.geo.text.height.saturating_sub(1));
        (self.top + (y - self.geo.text.y) as usize).min(self.layout.lines.len().saturating_sub(1))
    }

    /// The column within a line's logical text for a screen x
    fn col_at(&self, line: usize, x: u16) -> usize {
        let rel = x.saturating_sub(self.geo.text.x) as usize;
        match self.layout.lines.get(line) {
            Some(l) if l.nowrap && rel >= l.prefix_w => rel + self.hscroll,
            _ => rel,
        }
    }

    pub fn save_state(&mut self) {
        let here = self.location_of(self.cursor);
        let key = self.book.source.key();
        self.state.books.entry(key).or_default().at = Some(here);
        self.state.save();
    }
}

fn trim_layout(lay: &mut Layout) {
    while lay.lines.first().is_some_and(|l| l.text().trim().is_empty() && l.image.is_none()) {
        lay.lines.remove(0);
    }
    while lay.lines.last().is_some_and(|l| l.text().trim().is_empty() && l.image.is_none()) {
        lay.lines.pop();
    }
}

pub fn picker_rect(geo: &Geo) -> Rect {
    let f = geo.frame;
    let w = (f.width.saturating_sub(4)).min(110).max(20);
    let h = (f.height.saturating_sub(4)).min(30).max(6);
    Rect { x: f.x + (f.width - w) / 2, y: f.y + (f.height.saturating_sub(h)) / 3, width: w, height: h }
}

fn picker_row_at(geo: &Geo, p: &Picker, y: u16) -> Option<usize> {
    let r = picker_rect(geo);
    // Border, input line, separator
    let first = r.y + 3;
    let rows = r.height.saturating_sub(4) as usize;
    if y >= first && ((y - first) as usize) < rows {
        let per = if matches!(p.kind, PickerKind::Find | PickerKind::Library) { 2 } else { 1 };
        return Some(p.scroll + (y - first) as usize / per);
    }
    None
}

pub fn dialog_rect(geo: &Geo, d: &Dialog) -> Rect {
    let f = geo.frame;
    let w = (f.width.saturating_sub(4)).min(84);
    let h = (d.lines.len() + d.options.len() + 5) as u16;
    Rect {
        x: f.x + (f.width.saturating_sub(w)) / 2,
        y: f.y + (f.height.saturating_sub(h)) / 3,
        width: w,
        height: h.min(f.height),
    }
}

fn dialog_option_at(geo: &Geo, d: &Dialog, y: u16) -> Option<usize> {
    let r = dialog_rect(geo, d);
    let first = r.y + 1 + d.lines.len() as u16 + 1;
    if y >= first && ((y - first) as usize) < d.options.len() {
        return Some((y - first) as usize);
    }
    None
}

const COMMANDS: &[&str] = &[
    "quit",
    "toc",
    "chapter",
    "tool",
    "find",
    "colors",
    "light",
    "dark",
    "width",
    "set",
    "mouse",
    "images",
    "target",
    "run",
    "terminal",
    "sidebar",
    "help",
    "fold",
    "unfold",
    "bookmark",
    "bookmarks",
    "web",
    "next",
    "prev",
    "copy",
];

fn complete_command(input: &str) -> Option<String> {
    if input.contains(' ') {
        return None;
    }
    let m: Vec<&&str> = COMMANDS.iter().filter(|c| c.starts_with(input)).collect();
    if m.len() == 1 {
        return Some(format!("{} ", m[0]));
    }
    None
}
