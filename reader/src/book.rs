//! A book: its outline and its pages, parsed on demand or in the background.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use anyhow::{bail, Result};

use crate::model::{Chapter, Page};
use crate::quarto::{self, BookInfo};
use crate::source::Source;

pub struct Book {
    pub source: Arc<dyn Source>,
    pub info: BookInfo,
    /// Pages in reading order (the outline without part headings)
    pub order: Vec<String>,
    pub parsed: HashMap<String, Arc<Page>>,
}

impl Book {
    pub fn open(source: Arc<dyn Source>) -> Result<Book> {
        let start = source.start();
        let Some(html) = source.read(&start) else {
            bail!("can't read {start} from {}", source.key());
        };
        let html = String::from_utf8_lossy(&html).to_string();
        let mut info = quarto::book_info(&html, &start);
        if info.chapters.iter().all(|c| c.is_part) {
            info.chapters =
                vec![Chapter { href: start.clone(), number: None, title: info.title.clone(), is_part: false }];
        }
        let order: Vec<String> = info.chapters.iter().filter(|c| !c.is_part).map(|c| c.href.clone()).collect();
        let mut book = Book { source, info, order, parsed: HashMap::new() };
        let page = quarto::parse_page(&start, &html);
        book.add_palettes(&page);
        book.parsed.insert(start, Arc::new(page));
        Ok(book)
    }

    pub fn start(&self) -> String {
        self.source.start()
    }

    pub fn page(&mut self, href: &str) -> Option<Arc<Page>> {
        if let Some(p) = self.parsed.get(href) {
            return Some(p.clone());
        }
        let html = self.source.read(href)?;
        let page = Arc::new(quarto::parse_page(href, &String::from_utf8_lossy(&html)));
        self.add_palettes(&page);
        self.parsed.insert(href.to_string(), page.clone());
        Some(page)
    }

    /// Parse every page on a background thread
    /// quarto-term writes its palettes only on pages with terminal output;
    /// returns whether this page brought the first ones
    pub fn add_palettes(&mut self, page: &Page) -> bool {
        if self.info.palettes.is_empty() && !page.palettes.is_empty() {
            self.info.palettes = page.palettes.clone();
            return true;
        }
        false
    }

    pub fn load_all<T: Send + 'static>(&self, tx: Sender<T>, wrap: impl Fn(Arc<Page>) -> T + Send + 'static) {
        let todo: Vec<String> = self.order.iter().filter(|h| !self.parsed.contains_key(*h)).cloned().collect();
        let source = self.source.clone();
        std::thread::spawn(move || {
            for href in todo {
                if let Some(html) = source.read(&href) {
                    let page = Arc::new(quarto::parse_page(&href, &String::from_utf8_lossy(&html)));
                    if tx.send(wrap(page)).is_err() {
                        break;
                    }
                }
            }
        });
    }

    pub fn load_all_now(&mut self) {
        for h in self.order.clone() {
            self.page(&h);
        }
    }

    pub fn chapter(&self, href: &str) -> Option<&Chapter> {
        self.info.chapters.iter().find(|c| c.href == href)
    }

    pub fn index_of(&self, href: &str) -> Option<usize> {
        self.order.iter().position(|h| h == href)
    }

    pub fn label(&self, href: &str) -> String {
        match self.chapter(href) {
            Some(c) => match &c.number {
                Some(n) => format!("{n}  {}", c.title),
                None => c.title.clone(),
            },
            None => self.parsed.get(href).map(|p| p.title.clone()).unwrap_or_else(|| href.to_string()),
        }
    }

    /// The appendix with the command-line tools (DSatCL)
    pub fn tools_page(&self) -> Option<String> {
        self.order.iter().find(|h| is_tools_page(h)).cloned()
    }

    /// The section about a tool: (page, anchor)
    pub fn tool(&mut self, name: &str) -> Option<(String, String)> {
        let href = self.tools_page()?;
        let page = self.page(&href)?;
        let lay = crate::search::flat_layout(&page);
        let name = name.trim().to_lowercase();
        let h = lay
            .headings
            .iter()
            .find(|h| h.level == 2 && h.title.to_lowercase() == name)
            .or_else(|| lay.headings.iter().find(|h| h.level == 2 && h.title.to_lowercase().starts_with(&name)))
            .or_else(|| lay.headings.iter().find(|h| h.level == 2 && h.title.to_lowercase().contains(&name)))?;
        Some((href, h.id.clone()?))
    }

    /// A chapter by number ("5"), file name, or part of its title
    pub fn find(&self, query: &str) -> Option<String> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        let pages = self.info.chapters.iter().filter(|c| !c.is_part);
        if let Some(c) = pages.clone().find(|c| c.number.as_deref().map(|n| n.to_lowercase()) == Some(q.clone())) {
            return Some(c.href.clone());
        }
        if let Some(c) =
            pages.clone().find(|c| c.href.to_lowercase() == q || c.href.to_lowercase() == format!("{q}.html"))
        {
            return Some(c.href.clone());
        }
        pages
            .clone()
            .find(|c| c.title.to_lowercase().contains(&q) || c.href.to_lowercase().contains(&q))
            .map(|c| c.href.clone())
    }
}

pub fn is_tools_page(href: &str) -> bool {
    href.contains("list-of-command-line-tools")
}
