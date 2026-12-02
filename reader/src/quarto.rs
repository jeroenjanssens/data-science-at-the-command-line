//! The Quarto adapter: turns the HTML that Quarto (and quarto-term) produce
//! into the document model. Everything that knows about Quarto's markup lives
//! here.

use std::collections::HashMap;
use std::sync::OnceLock;

use ego_tree::NodeRef;
use regex::Regex;
use scraper::{node::Element, CaseSensitivity, Html, Node, Selector};

use crate::model::*;

const DEFAULT_CALLOUTS: [&str; 9] = ["➊", "➋", "➌", "➍", "➎", "➏", "➐", "➑", "➒"];

/// What's the same for every page of a book
#[derive(Clone, Debug, Default)]
pub struct BookInfo {
    pub title: String,
    pub chapters: Vec<Chapter>,
    /// The palette for dark terminal blocks and the one for light ones
    pub palettes: Vec<Palette>,
    pub site_url: Option<String>,
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn has_class(el: &Element, c: &str) -> bool {
    el.has_class(c, CaseSensitivity::CaseSensitive)
}

fn text_of(node: NodeRef<Node>) -> String {
    let mut s = String::new();
    for d in node.descendants() {
        if let Node::Text(t) = d.value() {
            s.push_str(t);
        }
    }
    s
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Outline, title, palettes, and site URL, from any page of the book
pub fn book_info(html: &str, page_href: &str) -> BookInfo {
    let doc = Html::parse_document(html);
    let mut info = BookInfo::default();

    if let Some(t) = doc.select(&sel("#quarto-sidebar .sidebar-title")).next() {
        info.title = squash(&text_of(*t));
    }
    if info.title.is_empty() {
        if let Some(t) = doc.select(&sel("nav.navbar .navbar-title")).next() {
            info.title = squash(&text_of(*t));
        }
    }
    if info.title.is_empty() {
        if let Some(t) = doc.select(&sel("title")).next() {
            info.title = squash(&text_of(*t));
        }
    }

    let mut seen = std::collections::HashSet::new();
    for a in doc.select(&sel(
        "#quarto-sidebar a.sidebar-link, #quarto-sidebar a.sidebar-item-text, #quarto-sidebar button.sidebar-item-text",
    )) {
        let el = a.value();
        let title_node = a.select(&sel(".menu-text")).next().map(|n| *n).unwrap_or(*a);
        let number = a.select(&sel(".chapter-number")).next().map(|n| squash(&text_of(*n)));
        let title = match a.select(&sel(".chapter-title")).next() {
            Some(t) => squash(&text_of(*t)),
            None => squash(&text_of(title_node)),
        };
        let href = el.attr("href").unwrap_or("");
        let toggles = el.attr("data-bs-toggle").is_some();
        if toggles || href.is_empty() || href.starts_with('#') {
            if !title.is_empty() {
                info.chapters.push(Chapter { href: String::new(), number: None, title, is_part: true });
            }
            continue;
        }
        if href.contains("://") {
            continue;
        }
        let resolved = resolve_path(page_href, href);
        let resolved = resolved.split('#').next().unwrap_or("").to_string();
        let resolved =
            if resolved.is_empty() || resolved.ends_with('/') { format!("{resolved}index.html") } else { resolved };
        if seen.insert(resolved.clone()) {
            info.chapters.push(Chapter { href: resolved, number, title, is_part: false });
        }
    }

    // A website without a sidebar: use the navbar
    if info.chapters.iter().all(|c| c.is_part) {
        info.chapters.clear();
        for a in doc.select(&sel("nav.navbar a.nav-link")) {
            let href = a.value().attr("href").unwrap_or("");
            if href.contains("://") || href.starts_with('#') || href.is_empty() {
                continue;
            }
            let resolved = resolve_path(page_href, href);
            if seen.insert(resolved.clone()) {
                info.chapters.push(Chapter {
                    href: resolved,
                    number: None,
                    title: squash(&text_of(*a)),
                    is_part: false,
                });
            }
        }
    }

    for style in doc.select(&sel("style")) {
        let css = text_of(*style);
        info.palettes.extend(parse_palettes(&css));
    }
    if let Some(m) = doc.select(&sel("meta[property=\"og:url\"]")).next() {
        info.site_url = m.value().attr("content").map(|u| {
            let u = u.rsplit_once('/').map(|(a, _)| a).unwrap_or(u);
            format!("{u}/")
        });
    }
    info
}

static PALETTE_RE: OnceLock<Regex> = OnceLock::new();
static VAR_RE: OnceLock<Regex> = OnceLock::new();

/// quarto-term writes `body.quarto-light { --term-0: #…; … }` and the same
/// for `.quarto-dark` (or a single `:root` block)
pub fn parse_palettes(css: &str) -> Vec<Palette> {
    let block_re = PALETTE_RE.get_or_init(|| Regex::new(r"(?s)([^{}]*)\{([^{}]*--term-bg[^{}]*)\}").unwrap());
    let var_re = VAR_RE.get_or_init(|| Regex::new(r"--term-([0-9a-z]+)\s*:\s*(#[0-9a-fA-F]{3,6})").unwrap());
    let mut out = Vec::new();
    for cap in block_re.captures_iter(css) {
        let body = &cap[2];
        let mut p = Palette { colors: [(0, 0, 0); 16], fg: (255, 255, 255), bg: (0, 0, 0) };
        let mut found = 0;
        for v in var_re.captures_iter(body) {
            let Some(Color::Rgb(r, g, b)) = parse_hex(&v[2]).map(|c| match c {
                Color::Indexed(i) => {
                    let (r, g, b) = xterm_rgb(i);
                    Color::Rgb(r, g, b)
                }
                c => c,
            }) else {
                continue;
            };
            match &v[1] {
                "fg" => p.fg = (r, g, b),
                "bg" => p.bg = (r, g, b),
                n => {
                    if let Ok(i) = n.parse::<usize>() {
                        if i < 16 {
                            p.colors[i] = (r, g, b);
                            found += 1;
                        }
                    }
                }
            }
        }
        if found >= 8 && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The callout markers per `term-callouts-…` class, from the page's CSS
fn parse_callout_symbols(doc: &Html) -> HashMap<String, Vec<String>> {
    let re = Regex::new(r#"(?s)@counter-style\s+(term-callouts-[0-9a-f]+)\s*\{[^}]*symbols:\s*([^;]*);"#).unwrap();
    let sym = Regex::new(r#""([^"]*)""#).unwrap();
    let mut map = HashMap::new();
    for style in doc.select(&sel("style")) {
        let css = text_of(*style);
        for cap in re.captures_iter(&css) {
            let symbols: Vec<String> = sym.captures_iter(&cap[2]).map(|c| c[1].to_string()).collect();
            if !symbols.is_empty() {
                map.insert(cap[1].to_string(), symbols);
            }
        }
    }
    map
}

/// Resolve `href` against the directory of `page` (both relative to the book
/// root). Keeps the `#anchor`.
pub fn resolve_path(page: &str, href: &str) -> String {
    let (path, anchor) = match href.split_once('#') {
        Some((p, a)) => (p, Some(a)),
        None => (href, None),
    };
    let mut parts: Vec<&str> = if path.starts_with('/') {
        Vec::new()
    } else {
        let mut v: Vec<&str> = page.split('/').collect();
        v.pop();
        v
    };
    let trailing_slash = path.ends_with('/') || path == "." || path == "./";
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let mut out = parts.join("/");
    if trailing_slash && !path.is_empty() {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str("index.html");
    }
    if path.is_empty() {
        out = page.to_string();
    }
    match anchor {
        Some(a) => format!("{out}#{a}"),
        None => out,
    }
}

pub fn parse_page(href: &str, html: &str) -> Page {
    let doc = Html::parse_document(html);
    let symbols = parse_callout_symbols(&doc);
    let mut conv = Conv { page: href.to_string(), links: Vec::new(), footnotes: Vec::new(), symbols };

    let main = doc
        .select(&sel("main#quarto-document-content"))
        .next()
        .or_else(|| doc.select(&sel("main")).next())
        .or_else(|| doc.select(&sel("body")).next());
    let blocks = match main {
        Some(m) => conv.blocks(*m),
        None => Vec::new(),
    };

    let mut title = String::new();
    if let Some(t) = doc.select(&sel("h1.title")).next() {
        title = squash(&text_of(*t));
    }
    if title.is_empty() {
        if let Some(t) = doc.select(&sel("title")).next() {
            title = squash(&text_of(*t));
        }
    }

    let mut palettes = Vec::new();
    for style in doc.select(&sel("style")) {
        let css = text_of(*style);
        if css.contains("--term-bg") {
            palettes.extend(parse_palettes(&css));
        }
    }
    Page {
        href: href.to_string(),
        title,
        blocks: clean_blocks(blocks),
        footnotes: conv.footnotes,
        links: conv.links,
        palettes,
    }
}

/// Drop empty paragraphs, merge nothing else
fn clean_blocks(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .filter(|b| match b {
            Block::Para(runs) => runs.iter().any(|r| !r.text.trim().is_empty()),
            _ => true,
        })
        .collect()
}

struct Conv {
    page: String,
    links: Vec<Link>,
    footnotes: Vec<Footnote>,
    symbols: HashMap<String, Vec<String>>,
}

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "dialog",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
    "iframe",
    "video",
    "audio",
    "script",
    "style",
    "noscript",
    "template",
    "button",
    "canvas",
    "svg",
    "object",
    "embed",
    "summary",
    "center",
];

fn is_block(el: &Element) -> bool {
    BLOCK_TAGS.contains(&el.name()) || (el.name() == "span" && has_class(el, "math") && has_class(el, "display"))
}

fn is_blank(node: NodeRef<Node>) -> bool {
    match node.value() {
        Node::Text(t) => t.trim().is_empty(),
        Node::Comment(_) => true,
        _ => false,
    }
}

impl Conv {
    fn link(&mut self, href: &str) -> usize {
        let target = if href.contains("://") || href.starts_with("mailto:") || href.starts_with("tel:") {
            Target::External(href.to_string())
        } else if let Some(id) = href.strip_prefix('#') {
            if id.starts_with("fn") && self.is_footnote_id(id) {
                Target::Footnote(id.to_string())
            } else {
                Target::Internal { page: self.page.clone(), anchor: Some(id.to_string()) }
            }
        } else {
            let resolved = resolve_path(&self.page, href);
            let (path, anchor) = match resolved.split_once('#') {
                Some((p, a)) => (p.to_string(), Some(a.to_string())),
                None => (resolved.clone(), None),
            };
            if path.ends_with(".html") || path.ends_with('/') || path.is_empty() {
                Target::Internal { page: path, anchor }
            } else {
                Target::File(path)
            }
        };
        let href = match &target {
            Target::Internal { page, anchor } => match anchor {
                Some(a) => format!("{page}#{a}"),
                None => page.clone(),
            },
            Target::File(p) => p.clone(),
            _ => href.to_string(),
        };
        self.links.push(Link { href, target });
        self.links.len() - 1
    }

    fn is_footnote_id(&self, id: &str) -> bool {
        id[2..].chars().all(|c| c.is_ascii_digit()) && id.len() > 2
    }

    /// Convert the children of `node`, wrapping loose inline content in
    /// paragraphs
    fn blocks(&mut self, node: NodeRef<Node>) -> Vec<Block> {
        let mut out = Vec::new();
        let mut inl: Vec<Run> = Vec::new();
        let children: Vec<NodeRef<Node>> = node.children().collect();
        for (i, child) in children.iter().enumerate() {
            match child.value() {
                Node::Text(t) => push_text(&mut inl, t, Style::default(), None),
                Node::Element(el) => {
                    if el.name() == "img" {
                        let alone = inl.iter().all(|r| r.text.trim().is_empty())
                            && children[i + 1..].iter().all(|n| is_blank(*n));
                        if alone {
                            inl.clear();
                            out.push(self.image_figure(el, Vec::new()));
                            continue;
                        }
                    }
                    if is_block(el) {
                        self.flush(&mut inl, &mut out);
                        self.block(*child, el, &mut out);
                    } else {
                        self.inline(*child, Style::default(), None, false, &mut inl);
                    }
                }
                _ => {}
            }
        }
        self.flush(&mut inl, &mut out);
        out
    }

    fn flush(&mut self, inl: &mut Vec<Run>, out: &mut Vec<Block>) {
        if inl.iter().any(|r| !r.text.trim().is_empty()) {
            out.push(Block::Para(normalize(std::mem::take(inl))));
        }
        inl.clear();
    }

    fn inline_runs(&mut self, node: NodeRef<Node>) -> Vec<Run> {
        let mut runs = Vec::new();
        for c in node.children() {
            self.inline(c, Style::default(), None, false, &mut runs);
        }
        normalize(runs)
    }

    fn image_figure(&mut self, el: &Element, caption: Vec<Run>) -> Block {
        let src = el.attr("src").unwrap_or("").to_string();
        let src = if src.contains("://") || src.starts_with("data:") { src } else { resolve_path(&self.page, &src) };
        let width = el.attr("style").and_then(|s| {
            let re = Regex::new(r"width:\s*([0-9.]+)%").unwrap();
            re.captures(s).and_then(|c| c[1].parse::<f32>().ok()).map(|w| w / 100.0)
        });
        Block::Figure { src, alt: el.attr("alt").unwrap_or("").to_string(), caption, width }
    }

    fn block(&mut self, node: NodeRef<Node>, el: &Element, out: &mut Vec<Block>) {
        let name = el.name();
        if let Some(id) = el.id() {
            if !matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                out.push(Block::Anchor(id.to_string()));
            }
        }
        match name {
            "script" | "style" | "nav" | "button" | "noscript" | "template" | "form" | "canvas" => {}
            "section" | "aside" if has_class(el, "footnotes") || el.id() == Some("footnotes") => {
                self.footnote_section(node);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<u8>().unwrap_or(2);
                out.push(self.heading(node, el, level));
            }
            "p" | "center" | "address" | "hgroup" | "main" | "article" | "section" | "aside" | "header" | "footer"
            | "fieldset" | "summary" | "figcaption" | "li" | "dt" | "dd" => {
                if name == "p" && has_class(el, "subtitle") {
                    let mut runs = self.inline_runs(node);
                    for r in &mut runs {
                        r.style.italic = true;
                    }
                    out.push(Block::Para(runs));
                    return;
                }
                if name == "header" && el.id() == Some("title-block-header") {
                    // Skip empty metadata; keep the title, subtitle, authors
                    out.extend(self.blocks(node));
                    return;
                }
                out.extend(self.blocks(node));
            }
            "div" => self.div(node, el, out),
            "pre" => out.push(self.pre(node, el)),
            "ul" | "ol" => out.push(self.list(node, el, None)),
            "dl" => out.push(self.deflist(node)),
            "blockquote" => {
                let b = self.blocks(node);
                out.push(Block::Quote(clean_blocks(b)));
            }
            "table" => out.push(Block::Table(self.table(node, Vec::new()))),
            "figure" => self.figure(node, out),
            "hr" => out.push(Block::Rule),
            "details" => {
                let open = el.attr("open").is_some();
                let mut title = Vec::new();
                let mut body = Vec::new();
                for c in node.children() {
                    if let Node::Element(ce) = c.value() {
                        if ce.name() == "summary" {
                            title = self.inline_runs(c);
                            continue;
                        }
                    }
                    let mut tmp = Vec::new();
                    if let Node::Element(ce) = c.value() {
                        if is_block(ce) {
                            self.block(c, ce, &mut tmp);
                        } else {
                            let mut runs = Vec::new();
                            self.inline(c, Style::default(), None, false, &mut runs);
                            tmp.push(Block::Para(normalize(runs)));
                        }
                    }
                    body.extend(tmp);
                }
                out.push(Block::Callout { kind: "details".into(), title, body: clean_blocks(body), collapsed: !open });
            }
            "iframe" | "video" | "audio" | "object" | "embed" => {
                let src = el.attr("src").or_else(|| el.attr("data")).unwrap_or("");
                out.push(Block::Unsupported(format!("{name}: {src}")));
            }
            "svg" => out.push(Block::Unsupported("SVG graphic".into())),
            "span" => {
                // display math
                let tex = strip_math(&text_of(node));
                out.push(Block::Math(tex));
            }
            _ => out.extend(self.blocks(node)),
        }
    }

    fn heading(&mut self, node: NodeRef<Node>, el: &Element, level: u8) -> Block {
        let mut number = None;
        let mut runs = Vec::new();
        for c in node.children() {
            if let Node::Element(ce) = c.value() {
                if ce.name() == "span" && (has_class(ce, "header-section-number") || has_class(ce, "chapter-number")) {
                    number = Some(squash(&text_of(c)));
                    continue;
                }
                if ce.name() == "span" && has_class(ce, "quarto-section-identifier") {
                    // The title block wraps the chapter number and title
                    for cc in c.children() {
                        if let Node::Element(cce) = cc.value() {
                            if has_class(cce, "chapter-number") {
                                number = Some(squash(&text_of(cc)));
                                continue;
                            }
                        }
                        self.inline(cc, Style::default(), None, false, &mut runs);
                    }
                    continue;
                }
                if ce.name() == "a" && has_class(ce, "anchorjs-link") {
                    continue;
                }
            }
            self.inline(c, Style::default(), None, false, &mut runs);
        }
        let id = el.id().map(String::from).or_else(|| el.attr("data-anchor-id").map(String::from));
        let mut runs = normalize(runs);
        // "5&nbsp; Scrubbing Data": the number is shown separately
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start_matches(|c: char| c.is_whitespace()).to_string();
        }
        runs.retain(|r| !r.text.is_empty());
        Block::Heading { level, number, runs, id }
    }

    fn div(&mut self, node: NodeRef<Node>, el: &Element, out: &mut Vec<Block>) {
        if has_class(el, "callout") {
            out.push(self.callout(node, el));
        } else if has_class(el, "term-callout-list") {
            let markers = el
                .classes()
                .find_map(|c| self.symbols.get(c).cloned())
                .unwrap_or_else(|| DEFAULT_CALLOUTS.iter().map(|s| s.to_string()).collect());
            for c in node.children() {
                if let Node::Element(ce) = c.value() {
                    if ce.name() == "ol" || ce.name() == "ul" {
                        out.push(self.list(c, ce, Some(markers.clone())));
                    }
                }
            }
        } else if has_class(el, "panel-tabset") {
            out.push(self.tabset(node));
        } else if has_class(el, "quarto-title-meta") {
            // "Author / Jeroen Janssens" as one line each
            let mut lines = Vec::new();
            for d in node.descendants() {
                if let Node::Element(de) = d.value() {
                    if has_class(de, "quarto-title-meta-heading") {
                        let heading = squash(&text_of(d));
                        let contents = d
                            .next_siblings()
                            .find(
                                |s| matches!(s.value(), Node::Element(e) if has_class(e, "quarto-title-meta-contents")),
                            )
                            .map(|s| squash(&text_of(s)))
                            .unwrap_or_default();
                        if !contents.is_empty() {
                            lines.push(Block::Para(vec![
                                Run::styled(format!("{heading}: "), Style { dim: true, ..Default::default() }),
                                Run::plain(contents),
                            ]));
                        }
                    }
                }
            }
            out.extend(lines);
        } else if has_class(el, "quarto-title-banner")
            || has_class(el, "quarto-alternate-formats")
            || has_class(el, "quarto-other-links")
            || has_class(el, "code-copy-button")
        {
        } else {
            let mut inner = self.blocks(node);
            out.append(&mut inner);
        }
    }

    fn callout(&mut self, node: NodeRef<Node>, el: &Element) -> Block {
        let kind = el
            .classes()
            .filter_map(|c| c.strip_prefix("callout-"))
            .find(|k| matches!(*k, "note" | "tip" | "warning" | "important" | "caution"))
            .unwrap_or("note")
            .to_string();
        let mut title = Vec::new();
        let mut body = Vec::new();
        let mut collapsed = false;
        for d in node.descendants() {
            if let Node::Element(de) = d.value() {
                if has_class(de, "callout-title-container") && title.is_empty() {
                    title = self.inline_runs(d);
                }
                if has_class(de, "callout-collapse") && has_class(de, "collapse") && !has_class(de, "show") {
                    collapsed = true;
                }
                if has_class(de, "callout-body-container") && body.is_empty() {
                    body = self.blocks(d);
                }
            }
        }
        if title.is_empty() {
            let mut k = kind.clone();
            if let Some(f) = k.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            title = vec![Run::plain(k)];
        }
        Block::Callout { kind, title, body: clean_blocks(body), collapsed }
    }

    fn tabset(&mut self, node: NodeRef<Node>) -> Block {
        let mut titles = Vec::new();
        let mut panes = Vec::new();
        for d in node.descendants() {
            if let Node::Element(de) = d.value() {
                if de.name() == "a" && has_class(de, "nav-link") {
                    titles.push(squash(&text_of(d)));
                }
                if de.name() == "div" && has_class(de, "tab-pane") {
                    let b = self.blocks(d);
                    panes.push(clean_blocks(b));
                }
            }
        }
        while titles.len() < panes.len() {
            titles.push(format!("Tab {}", titles.len() + 1));
        }
        Block::Tabset { titles, panes }
    }

    fn figure(&mut self, node: NodeRef<Node>, out: &mut Vec<Block>) {
        let mut caption = Vec::new();
        let mut imgs = Vec::new();
        let mut table = None;
        for d in node.descendants() {
            if let Node::Element(de) = d.value() {
                match de.name() {
                    "figcaption" if caption.is_empty() => caption = self.inline_runs(d),
                    "img" => imgs.push(d),
                    "table" if table.is_none() => table = Some(d),
                    _ => {}
                }
            }
        }
        if let Some(t) = table {
            out.push(Block::Table(self.table(t, caption)));
            return;
        }
        if imgs.len() == 1 {
            if let Node::Element(e) = imgs[0].value() {
                out.push(self.image_figure(e, caption));
                return;
            }
        }
        for c in node.children() {
            if let Node::Element(ce) = c.value() {
                if ce.name() == "figcaption" {
                    continue;
                }
                if is_block(ce) {
                    self.block(c, ce, out);
                } else {
                    let mut runs = Vec::new();
                    self.inline(c, Style::default(), None, false, &mut runs);
                    if !runs.is_empty() {
                        out.push(Block::Para(normalize(runs)));
                    }
                }
            }
        }
        if !caption.is_empty() {
            for r in &mut caption {
                r.style.italic = true;
            }
            out.push(Block::Para(caption));
        }
    }

    fn list(&mut self, node: NodeRef<Node>, el: &Element, markers: Option<Vec<String>>) -> Block {
        let ordered = el.name() == "ol";
        let start = el.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1);
        let mut items = Vec::new();
        for c in node.children() {
            if let Node::Element(ce) = c.value() {
                if ce.name() == "li" {
                    let mut b = Vec::new();
                    if let Some(id) = ce.id() {
                        b.push(Block::Anchor(id.to_string()));
                    }
                    b.extend(self.blocks(c));
                    items.push(clean_blocks(b));
                }
            }
        }
        Block::List { ordered, start, markers, items }
    }

    fn deflist(&mut self, node: NodeRef<Node>) -> Block {
        let mut items: Vec<(Vec<Run>, Vec<Block>)> = Vec::new();
        for c in node.children() {
            if let Node::Element(ce) = c.value() {
                match ce.name() {
                    "dt" => items.push((self.inline_runs(c), Vec::new())),
                    "dd" => {
                        let b = self.blocks(c);
                        match items.last_mut() {
                            Some(last) => last.1.extend(clean_blocks(b)),
                            None => items.push((Vec::new(), clean_blocks(b))),
                        }
                    }
                    _ => {}
                }
            }
        }
        Block::DefList(items)
    }

    fn footnote_section(&mut self, node: NodeRef<Node>) {
        for d in node.descendants() {
            if let Node::Element(de) = d.value() {
                if de.name() == "li" {
                    if let Some(id) = de.id() {
                        let label = id.trim_start_matches("fn").to_string();
                        let blocks = clean_blocks(self.blocks(d));
                        self.footnotes.push(Footnote { id: id.to_string(), label, blocks });
                    }
                }
            }
        }
    }

    fn table(&mut self, node: NodeRef<Node>, mut caption: Vec<Run>) -> Table {
        let mut rows = Vec::new();
        let mut header_rows = 0;
        let mut in_body = false;
        let mut col_align: Vec<Align> = Vec::new();
        for d in node.descendants() {
            let Node::Element(de) = d.value() else { continue };
            // Skip nested tables
            if de.name() == "table" && d != node {
                continue;
            }
            match de.name() {
                "caption" if caption.is_empty() => caption = self.inline_runs(d),
                "col" => {
                    let a = de.attr("style").map(align_of).unwrap_or(Align::Left);
                    col_align.push(a);
                }
                "tbody" | "tfoot" => in_body = true,
                "tr" => {
                    if d.ancestors().find(|a| matches!(a.value(), Node::Element(e) if e.name() == "table"))
                        != Some(node)
                    {
                        continue;
                    }
                    let mut row = Vec::new();
                    for c in d.children() {
                        let Node::Element(ce) = c.value() else { continue };
                        if ce.name() != "td" && ce.name() != "th" {
                            continue;
                        }
                        let align = ce
                            .attr("style")
                            .map(align_of)
                            .or_else(|| ce.attr("align").map(|a| align_of(&format!("text-align:{a}"))))
                            .or_else(|| {
                                if has_class(ce, "text-right") || has_class(ce, "gt_right") {
                                    Some(Align::Right)
                                } else if has_class(ce, "text-center") || has_class(ce, "gt_center") {
                                    Some(Align::Center)
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_else(|| col_align.get(row.len()).copied().unwrap_or(Align::Left));
                        let colspan = ce.attr("colspan").and_then(|s| s.parse().ok()).unwrap_or(1usize);
                        let blocks = self.blocks(c);
                        let mut runs = Vec::new();
                        for (i, b) in blocks.into_iter().enumerate() {
                            if i > 0 {
                                runs.push(Run::plain("\n"));
                            }
                            match b {
                                Block::Para(r) => runs.extend(r),
                                other => runs.push(Run::plain(crate::layout::plain_text(&[other]))),
                            }
                        }
                        row.push(Cell { runs, align, colspan, header: ce.name() == "th" });
                    }
                    if !in_body && (d.ancestors().any(|a| matches!(a.value(), Node::Element(e) if e.name() == "thead")))
                    {
                        header_rows += 1;
                    }
                    if !row.is_empty() {
                        rows.push(row);
                    }
                }
                _ => {}
            }
        }
        if header_rows == 0 && rows.first().is_some_and(|r| r.iter().all(|c| c.header)) {
            header_rows = 1;
        }
        Table { caption, header_rows, rows }
    }

    fn pre(&mut self, node: NodeRef<Node>, el: &Element) -> Block {
        if has_class(el, "term-output") || has_class(el, "term-screen") || has_class(el, "term-source") {
            return Block::Term(self.term(node));
        }
        let mut lang = el
            .classes()
            .find(|c| *c != "sourceCode" && *c != "code-with-copy" && !c.starts_with("number"))
            .map(String::from);
        let mut runs = Vec::new();
        for c in node.children() {
            if let Node::Element(ce) = c.value() {
                if ce.name() == "code" && lang.is_none() {
                    lang = ce.classes().find_map(|c| c.strip_prefix("language-")).map(String::from);
                }
            }
            self.inline(c, Style::default(), None, true, &mut runs);
        }
        Block::Code { lang, lines: split_lines(runs) }
    }

    fn term(&mut self, node: NodeRef<Node>) -> TermBlock {
        let code =
            node.children().find(|c| matches!(c.value(), Node::Element(e) if e.name() == "code")).unwrap_or(node);
        let mut lines: Vec<TermLine> = Vec::new();
        let mut cur = TermLine { kind: TermLineKind::Output, prompt: String::new(), runs: Vec::new(), callout: None };
        let mut started = false;
        let finish = |cur: &mut TermLine, lines: &mut Vec<TermLine>, started: &mut bool| {
            if *started || !cur.runs.is_empty() {
                lines.push(std::mem::replace(
                    cur,
                    TermLine { kind: TermLineKind::Output, prompt: String::new(), runs: Vec::new(), callout: None },
                ));
            }
            *started = false;
        };
        for c in code.children() {
            match c.value() {
                Node::Text(t) => {
                    let mut parts = t.split('\n');
                    if let Some(first) = parts.next() {
                        push_text(&mut cur.runs, first, Style::default(), None);
                    }
                    for p in parts {
                        finish(&mut cur, &mut lines, &mut started);
                        push_text(&mut cur.runs, p, Style::default(), None);
                    }
                }
                Node::Element(ce) => {
                    if ce.name() == "span" && has_class(ce, "term-prompt") {
                        let prompt = ce.attr("data-prompt").unwrap_or("$ ").to_string();
                        let continuation = prompt.trim() == ">";
                        cur.kind = TermLineKind::Command { continuation };
                        cur.prompt = prompt;
                        started = true;
                    } else if ce.name() == "span" && has_class(ce, "term-output") {
                        cur.kind = TermLineKind::Output;
                        started = true;
                        let mut runs = Vec::new();
                        for cc in c.children() {
                            self.inline(cc, Style::default(), None, true, &mut runs);
                        }
                        // An output span is one line, but be safe
                        let mut split = split_lines(runs).into_iter();
                        if let Some(first) = split.next() {
                            cur.runs.extend(first);
                        }
                        for l in split {
                            finish(&mut cur, &mut lines, &mut started);
                            cur.runs = l;
                            started = true;
                        }
                    } else if ce.name() == "span" && has_class(ce, "term-callout") {
                        cur.callout = Some(squash(&text_of(c)));
                        // Remove the space before the marker
                        if let Some(last) = cur.runs.last_mut() {
                            let t = last.text.trim_end().to_string();
                            last.text = t;
                        }
                    } else {
                        let mut runs = Vec::new();
                        self.inline(c, Style::default(), None, true, &mut runs);
                        let mut split = split_lines(runs).into_iter();
                        if let Some(first) = split.next() {
                            cur.runs.extend(first);
                        }
                        for l in split {
                            finish(&mut cur, &mut lines, &mut started);
                            cur.runs = l;
                        }
                    }
                }
                _ => {}
            }
        }
        finish(&mut cur, &mut lines, &mut started);
        for l in &mut lines {
            l.runs.retain(|r| !r.text.is_empty());
        }
        TermBlock { lines }
    }

    fn inline(&mut self, node: NodeRef<Node>, style: Style, link: Option<usize>, pre: bool, out: &mut Vec<Run>) {
        match node.value() {
            Node::Text(t) => push_text(out, t, style, link),
            Node::Element(el) => {
                let mut style = style;
                let mut link = link;
                match el.name() {
                    "script" | "style" | "button" | "noscript" | "template" | "svg" => return,
                    "br" => {
                        push_text(out, "\u{2028}", style, link);
                        return;
                    }
                    "wbr" => return,
                    "a" => {
                        if has_class(el, "footnote-back") || has_class(el, "anchorjs-link") {
                            return;
                        }
                        if pre && el.attr("aria-hidden") == Some("true") {
                            return;
                        }
                        if let Some(href) = el.attr("href") {
                            let idx = self.link(href);
                            if has_class(el, "footnote-ref") || el.attr("role") == Some("doc-noteref") {
                                let label = squash(&text_of(node));
                                if let Target::Internal { anchor: Some(a), .. } = &self.links[idx].target {
                                    self.links[idx].target = Target::Footnote(a.clone());
                                }
                                let s = Style { note: true, ..style };
                                out.push(Run { text: superscript(&label), style: s, link: Some(idx) });
                                return;
                            }
                            link = Some(idx);
                        }
                    }
                    "em" | "i" | "cite" | "var" | "dfn" => {
                        if el.classes().any(|c| c.starts_with("bi") || c.starts_with("callout-icon")) {
                            return;
                        }
                        style.italic = true;
                    }
                    "strong" | "b" => style.bold = true,
                    "code" | "kbd" | "samp" | "tt" => {
                        if !pre {
                            style.code = true;
                        }
                    }
                    "del" | "s" | "strike" => style.strike = true,
                    "u" | "ins" => style.underline = true,
                    "mark" => style.bold = true,
                    "sup" | "sub" => {
                        let t = text_of(node);
                        let conv = if el.name() == "sup" { superscript(&t) } else { subscript(&t) };
                        if conv != t {
                            out.push(Run { text: conv, style, link });
                        } else {
                            let prefix = if el.name() == "sup" { "^" } else { "_" };
                            out.push(Run { text: format!("{prefix}{t}"), style, link });
                        }
                        return;
                    }
                    "img" => {
                        let alt = el.attr("alt").unwrap_or("image");
                        out.push(Run { text: format!("[{alt}]"), style: Style { dim: true, ..style }, link });
                        return;
                    }
                    "q" => {
                        out.push(Run { text: "“".into(), style, link });
                        for c in node.children() {
                            self.inline(c, style, link, pre, out);
                        }
                        out.push(Run { text: "”".into(), style, link });
                        return;
                    }
                    "input" => {
                        if el.attr("type") == Some("checkbox") {
                            let t = if el.attr("checked").is_some() { "☑ " } else { "☐ " };
                            out.push(Run { text: t.into(), style, link });
                        }
                        return;
                    }
                    "span" => {
                        if has_class(el, "math") {
                            let tex = strip_math(&text_of(node));
                            out.push(Run { text: tex, style: Style { math: true, ..style }, link });
                            return;
                        }
                        if has_class(el, "term-prompt")
                            || has_class(el, "screen-reader-only")
                            || has_class(el, "visually-hidden")
                            || has_class(el, "sr-only")
                        {
                            return;
                        }
                        if let Some(tok) = el.classes().next().filter(|_| pre) {
                            apply_token(&mut style, tok);
                        }
                    }
                    _ => {}
                }
                if let Some(css) = el.attr("style") {
                    apply_css(&mut style, css);
                }
                for c in node.children() {
                    self.inline(c, style, link, pre, out);
                }
            }
            _ => {}
        }
    }
}

fn align_of(css: &str) -> Align {
    let css = css.to_ascii_lowercase();
    if css.contains("text-align: right") || css.contains("text-align:right") {
        Align::Right
    } else if css.contains("text-align: center") || css.contains("text-align:center") {
        Align::Center
    } else {
        Align::Left
    }
}

fn strip_math(s: &str) -> String {
    let s = s.trim();
    for (a, b) in [("\\(", "\\)"), ("\\[", "\\]"), ("$$", "$$"), ("$", "$")] {
        if let Some(inner) = s.strip_prefix(a).and_then(|x| x.strip_suffix(b)) {
            return inner.trim().to_string();
        }
    }
    s.to_string()
}

/// Pandoc's highlighting classes, mapped to the 16 terminal colors so code
/// follows the reader's palette
fn apply_token(style: &mut Style, class: &str) {
    let c = |n| Some(Color::Ansi(n));
    match class {
        "kw" | "cf" => {
            style.fg = c(4);
            style.bold = true;
        }
        "dt" | "dv" | "bn" | "fl" | "cn" | "at" => style.fg = c(3),
        "ch" | "st" | "vs" | "ss" | "sc" => style.fg = c(2),
        "co" | "do" | "an" | "cv" | "in" | "wa" => {
            style.fg = c(8);
            style.italic = true;
        }
        "fu" | "im" | "pp" => style.fg = c(5),
        "va" | "bu" | "ex" => style.fg = c(6),
        "al" | "er" => {
            style.fg = c(1);
            style.bold = true;
        }
        _ => {}
    }
}

fn apply_css(style: &mut Style, css: &str) {
    for decl in css.split(';') {
        let Some((k, v)) = decl.split_once(':') else { continue };
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        match k.as_str() {
            "color" => {
                if let Some(c) = parse_color(v) {
                    style.fg = Some(c);
                }
            }
            "background" | "background-color" => {
                if let Some(c) = parse_color(v) {
                    style.bg = Some(c);
                }
            }
            "font-weight" => style.bold = v == "bold" || v == "bolder" || v.parse::<u32>().is_ok_and(|w| w >= 600),
            "font-style" => style.italic = v == "italic" || v == "oblique",
            "text-decoration" | "text-decoration-line" => {
                if v.contains("underline") {
                    style.underline = true;
                }
                if v.contains("line-through") {
                    style.strike = true;
                }
            }
            "opacity" if v.parse::<f32>().is_ok_and(|o| o < 0.8) => {
                style.dim = true;
            }
            _ => {}
        }
    }
}

pub fn parse_color(v: &str) -> Option<Color> {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix("var(") {
        let name = inner.trim_end_matches(')').split(',').next()?.trim();
        let name = name.strip_prefix("--term-")?;
        return match name {
            "fg" => Some(Color::TermFg),
            "bg" => Some(Color::TermBg),
            n => {
                let i: u16 = n.parse().ok()?;
                if i < 16 {
                    Some(Color::Ansi(i as u8))
                } else if i < 256 {
                    Some(Color::Indexed(i as u8))
                } else {
                    None
                }
            }
        };
    }
    if v.starts_with('#') {
        return parse_hex(v);
    }
    if let Some(inner) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")) {
        let nums: Vec<u8> = inner
            .trim_end_matches(')')
            .split(',')
            .take(3)
            .filter_map(|n| n.trim().parse::<f32>().ok().map(|f| f.clamp(0.0, 255.0) as u8))
            .collect();
        if nums.len() == 3 {
            return Some(Color::Rgb(nums[0], nums[1], nums[2]));
        }
    }
    None
}

fn parse_hex(v: &str) -> Option<Color> {
    let h = v.trim_start_matches('#');
    let (r, g, b) = match h.len() {
        3 => {
            let p = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|x| x * 17);
            (p(0)?, p(1)?, p(2)?)
        }
        6 | 8 => {
            let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
            (p(0)?, p(2)?, p(4)?)
        }
        _ => return None,
    };
    Some(match xterm_index(r, g, b) {
        Some(i) => Color::Indexed(i),
        None => Color::Rgb(r, g, b),
    })
}

const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The xterm-256 index (16–255) of an exact color
pub fn xterm_index(r: u8, g: u8, b: u8) -> Option<u8> {
    let pos = |v: u8| CUBE.iter().position(|&c| c == v);
    if let (Some(ri), Some(gi), Some(bi)) = (pos(r), pos(g), pos(b)) {
        return Some(16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8);
    }
    if r == g && g == b && r >= 8 && (r - 8).is_multiple_of(10) && (r - 8) / 10 < 24 {
        return Some(232 + (r - 8) / 10);
    }
    None
}

pub fn xterm_rgb(i: u8) -> (u8, u8, u8) {
    match i {
        0..=15 => {
            const BASIC: [(u8, u8, u8); 16] = [
                (0, 0, 0),
                (205, 0, 0),
                (0, 205, 0),
                (205, 205, 0),
                (0, 0, 238),
                (205, 0, 205),
                (0, 205, 205),
                (229, 229, 229),
                (127, 127, 127),
                (255, 0, 0),
                (0, 255, 0),
                (255, 255, 0),
                (92, 92, 255),
                (255, 0, 255),
                (0, 255, 255),
                (255, 255, 255),
            ];
            BASIC[i as usize]
        }
        16..=231 => {
            let i = i - 16;
            (CUBE[(i / 36) as usize], CUBE[((i % 36) / 6) as usize], CUBE[(i % 6) as usize])
        }
        _ => {
            let l = 8 + 10 * (i - 232);
            (l, l, l)
        }
    }
}

fn superscript(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '+' => '⁺',
            '-' => '⁻',
            '(' => '⁽',
            ')' => '⁾',
            'n' => 'ⁿ',
            'i' => 'ⁱ',
            c => c,
        })
        .collect()
}

fn subscript(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32('₀' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
            '+' => '₊',
            '-' => '₋',
            '(' => '₍',
            ')' => '₎',
            c => c,
        })
        .collect()
}

fn push_text(out: &mut Vec<Run>, t: &str, style: Style, link: Option<usize>) {
    if t.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style && last.link == link {
            last.text.push_str(t);
            return;
        }
    }
    out.push(Run { text: t.to_string(), style, link });
}

/// Split runs on newlines (for preformatted text)
fn split_lines(runs: Vec<Run>) -> Vec<Vec<Run>> {
    let mut lines = vec![Vec::new()];
    for r in runs {
        let mut parts = r.text.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() {
                lines.last_mut().unwrap().push(Run { text: first.to_string(), ..r.clone() });
            }
        }
        for p in parts {
            lines.push(Vec::new());
            if !p.is_empty() {
                lines.last_mut().unwrap().push(Run { text: p.to_string(), ..r.clone() });
            }
        }
    }
    if lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

/// HTML whitespace rules for flowing text: runs of whitespace become one
/// space, no space at the start or end. `<br>` (U+2028) becomes `\n`.
pub fn normalize(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut prev_space = true;
    for r in runs {
        let mut text = String::with_capacity(r.text.len());
        for ch in r.text.chars() {
            if ch == '\u{2028}' {
                // Drop a space before the break
                if text.ends_with(' ') {
                    text.pop();
                } else if text.is_empty() {
                    if let Some(last) = out.last_mut() {
                        if last.text.ends_with(' ') {
                            last.text.pop();
                        }
                    }
                }
                text.push('\n');
                prev_space = true;
            } else if ch.is_whitespace() && ch != '\u{a0}' {
                if !prev_space {
                    text.push(' ');
                    prev_space = true;
                }
            } else {
                text.push(ch);
                prev_space = false;
            }
        }
        if !text.is_empty() {
            match out.last_mut() {
                Some(last) if last.style == r.style && last.link == r.link => last.text.push_str(&text),
                _ => out.push(Run { text, ..r }),
            }
        }
    }
    if let Some(last) = out.last_mut() {
        let t = last.text.trim_end_matches(' ').to_string();
        last.text = t;
    }
    out.retain(|r| !r.text.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve_path("chapter-5.html", "./chapter-2.html#x"), "chapter-2.html#x");
        assert_eq!(resolve_path("a/b.html", "../c.html"), "c.html");
        assert_eq!(resolve_path("a/b.html", "d.html"), "a/d.html");
        assert_eq!(resolve_path("index.html", "./"), "index.html");
        assert_eq!(resolve_path("x.html", "#sec"), "x.html#sec");
    }

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("var(--term-2)"), Some(Color::Ansi(2)));
        assert_eq!(parse_color("var(--term-bg, #000)"), Some(Color::TermBg));
        assert_eq!(parse_color("#5f87af"), Some(Color::Indexed(67)));
        assert_eq!(parse_color("#080808"), Some(Color::Indexed(232)));
        assert_eq!(parse_color("#123456"), Some(Color::Rgb(0x12, 0x34, 0x56)));
    }

    #[test]
    fn term_block() {
        let html = r#"<main id="quarto-document-content"><pre class="term-output"><code><span class="term-prompt" data-prompt="$ "></span><span style="color:var(--term-2)">seq</span> 100 |
<span class="term-prompt" data-prompt="> "></span><span style="color:var(--term-2)">fizzbuzz</span> | <span class="term-callout">➊</span>
<span class="term-prompt" data-prompt="> "></span>tee fb.seq
<span class="term-output">1</span>
<span class="term-output"><span style="font-weight:bold">2</span></span></code></pre></main>"#;
        let page = parse_page("x.html", html);
        let Block::Term(t) = &page.blocks[0] else { panic!("{:?}", page.blocks) };
        assert_eq!(t.lines.len(), 5);
        assert_eq!(t.commands(), "seq 100 |\nfizzbuzz |\ntee fb.seq");
        assert_eq!(t.output(), "1\n2");
        assert_eq!(t.lines[1].callout.as_deref(), Some("➊"));
        assert_eq!(t.lines[0].runs[0].style.fg, Some(Color::Ansi(2)));
    }
}
