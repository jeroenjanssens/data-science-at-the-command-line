//! Images: sizes for layout, decoding on a background thread, and protocols
//! (Kitty, iTerm2, Sixel, half blocks) via ratatui-image. Images are "sliced"
//! so they can scroll partly off screen.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use image::DynamicImage;
use ratatui::layout::Size;
use ratatui_image::picker::Picker;
use ratatui_image::sliced::SlicedProtocol;

use crate::source::Source;

pub struct Images {
    pub picker: Option<Picker>,
    source: Arc<dyn Source>,
    dims: RefCell<HashMap<String, Option<(u32, u32)>>>,
    decoded: HashMap<String, Option<Arc<DynamicImage>>>,
    pending: HashSet<String>,
    protocols: HashMap<(String, u16, u16), SlicedProtocol>,
    order: VecDeque<(String, u16, u16)>,
    /// Which book the images are for (decoding can finish after a switch)
    gen: u64,
}

pub enum ImageMsg {
    /// (book generation, src, image)
    Decoded(u64, String, Option<DynamicImage>),
}

fn read_src(source: &dyn Source, src: &str) -> Option<Vec<u8>> {
    if let Some(data) = src.strip_prefix("data:") {
        let (meta, payload) = data.split_once(',')?;
        if meta.ends_with(";base64") {
            use base64::Engine;
            return base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok();
        }
        return Some(payload.as_bytes().to_vec());
    }
    if src.contains("://") {
        return None;
    }
    source.read(src)
}

fn is_svg(src: &str, data: &[u8]) -> bool {
    src.ends_with(".svg")
        || src.starts_with("data:image/svg")
        || data.starts_with(b"<svg")
        || data.starts_with(b"<?xml")
}

fn svg_tree(data: &[u8]) -> Option<resvg::usvg::Tree> {
    let mut opt = resvg::usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    resvg::usvg::Tree::from_data(data, &opt).ok()
}

/// Decode an image; SVG is rendered at twice its size (sharper when scaled)
pub fn decode(src: &str, data: &[u8]) -> Option<DynamicImage> {
    if is_svg(src, data) {
        let tree = svg_tree(data)?;
        let size = tree.size();
        let scale = (1600.0 / size.width().max(1.0)).clamp(1.0, 4.0);
        let w = (size.width() * scale).ceil() as u32;
        let h = (size.height() * scale).ceil() as u32;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
        pixmap.fill(resvg::tiny_skia::Color::WHITE);
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        let img = image::RgbaImage::from_raw(w, h, pixmap.take())?;
        return Some(DynamicImage::ImageRgba8(img));
    }
    image::load_from_memory(data).ok()
}

impl Images {
    pub fn new(picker: Option<Picker>, source: Arc<dyn Source>) -> Self {
        Images {
            picker,
            source,
            dims: RefCell::new(HashMap::new()),
            decoded: HashMap::new(),
            pending: HashSet::new(),
            protocols: HashMap::new(),
            order: VecDeque::new(),
            gen: 0,
        }
    }

    /// Forget everything: another book was opened
    pub fn reset(&mut self, source: Arc<dyn Source>, gen: u64) {
        self.source = source;
        self.dims.borrow_mut().clear();
        self.decoded.clear();
        self.pending.clear();
        self.clear();
        self.gen = gen;
    }

    pub fn enabled(&self) -> bool {
        self.picker.is_some()
    }

    /// The protocol, and the size of a cell in pixels
    pub fn describe(&self) -> String {
        match &self.picker {
            None => "off".into(),
            Some(p) => {
                let name = match p.protocol_type() {
                    ratatui_image::picker::ProtocolType::Kitty => "Kitty",
                    ratatui_image::picker::ProtocolType::Iterm2 => "iTerm2",
                    ratatui_image::picker::ProtocolType::Sixel => "Sixel",
                    ratatui_image::picker::ProtocolType::Halfblocks => "half blocks (no image protocol found)",
                };
                let f = p.font_size();
                format!("{name}, cells of {}×{} pixels", f.width, f.height)
            }
        }
    }

    /// Height of a cell divided by its width
    pub fn cell_aspect(&self) -> f32 {
        match &self.picker {
            Some(p) => {
                let f = p.font_size();
                if f.width > 0 {
                    f.height as f32 / f.width as f32
                } else {
                    2.0
                }
            }
            None => 2.0,
        }
    }

    pub fn dims(&self, src: &str) -> Option<(u32, u32)> {
        if let Some(d) = self.dims.borrow().get(src) {
            return *d;
        }
        let d = read_src(self.source.as_ref(), src).and_then(|data| {
            if is_svg(src, &data) {
                let t = svg_tree(&data)?;
                return Some((t.size().width().ceil() as u32, t.size().height().ceil() as u32));
            }
            image::ImageReader::new(Cursor::new(&data)).with_guessed_format().ok()?.into_dimensions().ok()
        });
        self.dims.borrow_mut().insert(src.to_string(), d);
        d
    }

    pub fn clear(&mut self) {
        self.protocols.clear();
        self.order.clear();
    }

    pub fn on_decoded(&mut self, gen: u64, src: String, img: Option<DynamicImage>) {
        if gen != self.gen {
            return;
        }
        self.pending.remove(&src);
        self.decoded.insert(src, img.map(Arc::new));
    }

    /// Start decoding an image in the background
    pub fn request<T: Send + 'static>(&mut self, src: &str, tx: &Sender<T>, wrap: fn(ImageMsg) -> T) {
        if self.decoded.contains_key(src) || self.pending.contains(src) || self.picker.is_none() {
            return;
        }
        self.pending.insert(src.to_string());
        let source = self.source.clone();
        let src = src.to_string();
        let tx = tx.clone();
        let gen = self.gen;
        std::thread::spawn(move || {
            let img = read_src(source.as_ref(), &src).and_then(|d| decode(&src, &d));
            let _ = tx.send(wrap(ImageMsg::Decoded(gen, src, img)));
        });
    }

    pub fn decoded(&self, src: &str) -> Option<Arc<DynamicImage>> {
        self.decoded.get(src).cloned().flatten()
    }

    pub fn failed(&self, src: &str) -> bool {
        matches!(self.decoded.get(src), Some(None))
    }

    /// The protocol for an image at a size in cells (cached)
    pub fn protocol(&mut self, src: &str, cols: u16, rows: u16) -> Option<&SlicedProtocol> {
        let key = (src.to_string(), cols, rows);
        if !self.protocols.contains_key(&key) {
            let img = self.decoded(src)?;
            let picker = self.picker.as_ref()?;
            let fs = picker.font_size();
            // Resize ourselves, so the image fills the slot exactly
            let w = (cols as u32 * fs.width as u32).max(1);
            let h = (rows as u32 * fs.height as u32).max(1);
            let resized = img.resize_exact(w, h, image::imageops::FilterType::Triangle);
            let proto = SlicedProtocol::new(picker, resized, Some(Size::new(cols, rows))).ok()?;
            self.protocols.insert(key.clone(), proto);
            self.order.push_back(key.clone());
            while self.order.len() > 24 {
                if let Some(old) = self.order.pop_front() {
                    self.protocols.remove(&old);
                }
            }
        }
        self.protocols.get(&key)
    }
}
