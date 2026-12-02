//! Search across the whole book. Every paragraph, heading, command line,
//! caption, and footnote is an entry that points at its block, so a result
//! jumps to the exact line.

use std::collections::HashSet;

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::layout::{self, Layout, Options, TargetKind};
use crate::model::Page;
use crate::theme::Role;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading,
    Tool,
    Command,
    Output,
    Text,
    Caption,
    Footnote,
}

impl Kind {
    fn weight(self) -> i64 {
        match self {
            Kind::Heading => 3000,
            Kind::Tool => 3500,
            Kind::Command => 1500,
            Kind::Caption => 1200,
            Kind::Text => 1000,
            Kind::Footnote => 600,
            Kind::Output => 300,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Heading => "#",
            Kind::Tool => "@",
            Kind::Command => "$",
            Kind::Output => ">",
            Kind::Text => "¶",
            Kind::Caption => "!",
            Kind::Footnote => "^",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub page: String,
    pub unit: u32,
    pub kind: Kind,
    pub text: String,
    lower: String,
    /// The section it's in
    pub section: String,
}

#[derive(Default)]
pub struct Index {
    pub entries: Vec<Entry>,
    pages: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub entry: usize,
    pub score: i64,
}

/// One layout without wrapping, so a paragraph is one line
pub fn flat_layout(page: &Page) -> Layout {
    let none = HashSet::new();
    let size = |_: &str| None;
    let opts = Options {
        width: 100_000,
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

impl Index {
    pub fn has(&self, page: &str) -> bool {
        self.pages.contains(page)
    }

    pub fn add(&mut self, page: &Page, chapter: &str) {
        if !self.pages.insert(page.href.clone()) {
            return;
        }
        let lay = flat_layout(page);
        let tools_page = crate::book::is_tools_page(&page.href);
        let mut section = chapter.to_string();
        for (i, line) in lay.lines.iter().enumerate() {
            if line
                .segs
                .iter()
                .all(|s| matches!(s.role, Role::Rule | Role::TableBorder | Role::HeadingRule(_) | Role::Button))
            {
                continue;
            }
            let text: String = line
                .segs
                .iter()
                .filter(|s| {
                    !matches!(s.role, Role::Prompt | Role::Button | Role::CalloutBar(_) | Role::Quote)
                        || s.text.trim().len() > 1
                })
                .map(|s| s.text.as_str())
                .collect();
            let text = text.trim().trim_start_matches(['▌', '│']).trim().to_string();
            if text.is_empty() {
                continue;
            }
            let kind = if let Some(h) = line.heading {
                let h = &lay.headings[h];
                section = match &h.number {
                    Some(n) => format!("{chapter} › {n} {}", h.title),
                    None => format!("{chapter} › {}", h.title),
                };
                if h.level == 1 {
                    section = chapter.to_string();
                }
                if tools_page && h.level == 2 {
                    Kind::Tool
                } else {
                    Kind::Heading
                }
            } else if lay.footnotes_start.is_some_and(|f| i > f) {
                Kind::Footnote
            } else {
                match line.target.map(|t| &lay.targets[t].kind) {
                    Some(TargetKind::Term { .. }) => {
                        if line.segs.iter().any(|s| s.role == Role::Prompt) {
                            Kind::Command
                        } else {
                            Kind::Output
                        }
                    }
                    Some(TargetKind::Code { .. }) => Kind::Command,
                    Some(TargetKind::Figure { .. }) => Kind::Caption,
                    _ => Kind::Text,
                }
            };
            let lower = text.to_lowercase();
            self.entries.push(Entry {
                page: page.href.clone(),
                unit: line.unit,
                kind,
                text,
                lower,
                section: section.clone(),
            });
        }
    }

    /// Search. Prefixes narrow it down: `#` headings, `$` commands, `@`
    /// tools, `!` captions, `^` footnotes.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let q = query.trim_start();
        let (filter, q) = match q.chars().next() {
            Some('#') => (Some(vec![Kind::Heading, Kind::Tool]), &q[1..]),
            Some('$') => (Some(vec![Kind::Command]), &q[1..]),
            Some('@') => (Some(vec![Kind::Tool]), &q[1..]),
            Some('!') => (Some(vec![Kind::Caption]), &q[1..]),
            Some('^') => (Some(vec![Kind::Footnote]), &q[1..]),
            _ => (None, q),
        };
        let q = q.trim().to_lowercase();
        let allowed = |k: Kind| filter.as_ref().is_none_or(|f| f.contains(&k));
        if q.is_empty() {
            if filter.is_some() {
                return self
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| allowed(e.kind))
                    .take(limit)
                    .map(|(i, _)| Hit { entry: i, score: 0 })
                    .collect();
            }
            return Vec::new();
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut hits: Vec<Hit> = Vec::new();
        let mut seen = HashSet::new();
        for (i, e) in self.entries.iter().enumerate() {
            if !allowed(e.kind) {
                continue;
            }
            if words.iter().all(|w| e.lower.contains(w)) {
                let mut score = e.kind.weight();
                if let Some(pos) = e.lower.find(&q) {
                    score += 800;
                    if pos == 0 {
                        score += 400;
                    }
                    // A whole word
                    let before = e.lower[..pos].chars().last();
                    let after = e.lower[pos + q.len()..].chars().next();
                    if before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphanumeric()) {
                        score += 600;
                    }
                }
                if e.lower == q {
                    score += 2000;
                }
                score -= (e.text.len() as i64 / 40).min(400);
                hits.push(Hit { entry: i, score });
                seen.insert(i);
            }
        }
        // Fuzzy matches for short entries (headings, commands, tools)
        if hits.len() < limit {
            let mut matcher = Matcher::new(Config::DEFAULT);
            let pattern = Pattern::new(&q, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
            let mut buf = Vec::new();
            for (i, e) in self.entries.iter().enumerate() {
                if seen.contains(&i) || !allowed(e.kind) || e.text.len() > 160 {
                    continue;
                }
                if !matches!(e.kind, Kind::Heading | Kind::Tool | Kind::Command | Kind::Caption) {
                    continue;
                }
                if let Some(s) = pattern.score(Utf32Str::new(&e.text, &mut buf), &mut matcher) {
                    if s as usize > q.len() * 12 {
                        hits.push(Hit { entry: i, score: s as i64 - 1000 + e.kind.weight() / 10 });
                    }
                }
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.entry.cmp(&b.entry)));
        hits.truncate(limit);
        hits
    }

    pub fn entry(&self, hit: &Hit) -> &Entry {
        &self.entries[hit.entry]
    }
}

/// A part of `text` around the first match, at most `width` characters
pub fn snippet(text: &str, query: &str, width: usize) -> String {
    let lower = text.to_lowercase();
    let q = query.trim_start_matches(['#', '$', '@', '!', '^']).trim().to_lowercase();
    let first = q.split_whitespace().next().unwrap_or("");
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= width {
        return text.to_string();
    }
    let pos = if first.is_empty() { None } else { lower.find(first) };
    let char_pos = pos.map(|p| lower[..p].chars().count()).unwrap_or(0);
    let start = char_pos.saturating_sub(width / 3);
    let end = (start + width).min(chars.len());
    let start = end.saturating_sub(width);
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s = format!("…{}", s.chars().skip(1).collect::<String>());
    }
    if end < chars.len() {
        s.pop();
        s.push('…');
    }
    s
}
