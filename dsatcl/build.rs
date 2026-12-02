//! Embed the rendered book (book/2.5e/_book) when it's there. Without it
//! (e.g. when built from an sdist), `dsatcl` reads the book from the web.
//!
//! Only what the reader uses goes in: the pages (compressed by rust-embed)
//! and the images they show, scaled down to at most MAX_WIDTH pixels and
//! re-encoded. Icons, search.json, the PDF, and so on stay out; links to
//! other files open the online copy.

use std::collections::BTreeSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Wider than any terminal shows an image, even full screen
const MAX_WIDTH: u32 = 1200;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(embed_book)");
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let book = manifest.join("../book/2.5e/_book");
    println!("cargo::rerun-if-changed={}", book.display());
    println!("cargo::rerun-if-changed=build.rs");
    let embed = std::env::var_os("CARGO_FEATURE_BOOK").is_some() && book.join("index.html").exists();
    if embed {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("book");
        prepare(&book, &out);
        println!("cargo::rustc-cfg=embed_book");
        println!("cargo::rustc-env=DSATCL_BOOK_DIR={}", out.display());
    }

    // For --version: when the embedded book was last updated
    let vars = manifest.join("../book/2.5e/_variables.yml");
    println!("cargo::rerun-if-changed={}", vars.display());
    // _variables.yml is written when the book renders (it isn't committed);
    // otherwise the footer of the rendered book says when
    let updated = fs::read_to_string(&vars)
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| l.strip_prefix("last-updated:").map(|v| v.trim().trim_matches('"').to_string()))
        })
        .or_else(|| {
            let html = fs::read_to_string(book.join("index.html")).ok()?;
            let at = html.find("Last updated on ")? + "Last updated on ".len();
            let rest = &html[at..];
            let end = rest.find(['.', '<'])?;
            Some(rest[..end].trim().to_string())
        });
    let version = env!("CARGO_PKG_VERSION");
    let long = match (embed, updated) {
        (true, Some(u)) => format!("{version} (book last updated on {u})"),
        (true, None) => format!("{version} (with the book)"),
        (false, _) => format!("{version} (reads the book from the web)"),
    };
    println!("cargo::rustc-env=DSATCL_LONG_VERSION={long}");
}

/// Copy the pages and the images they use from `book` to `out`
fn prepare(book: &Path, out: &Path) {
    if out.exists() {
        fs::remove_dir_all(out).expect("clean the embedded book");
    }
    fs::create_dir_all(out).unwrap();
    let mut images = BTreeSet::new();
    let src = regex_lite_src();
    for entry in fs::read_dir(book).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".html") || name == "404.html" {
            continue;
        }
        let html = fs::read_to_string(&path).unwrap();
        for s in src(&html) {
            let lower = s.to_lowercase();
            let image = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg"].iter().any(|e| lower.ends_with(e));
            if image && !s.contains("://") && !s.starts_with("data:") {
                images.insert(s.trim_start_matches("./").to_string());
            }
        }
        fs::write(out.join(&name), html).unwrap();
    }
    for img in images {
        let from = book.join(&img);
        let Ok(data) = fs::read(&from) else { continue };
        let to = out.join(&img);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, shrink(&img, data)).unwrap();
    }
}

/// The values of every `src="…"` (no regex crate in the build script)
fn regex_lite_src() -> impl Fn(&str) -> Vec<String> {
    |html: &str| {
        let mut out = Vec::new();
        let mut rest = html;
        while let Some(i) = rest.find(" src=\"") {
            rest = &rest[i + 6..];
            if let Some(j) = rest.find('"') {
                out.push(rest[..j].to_string());
                rest = &rest[j..];
            }
        }
        out
    }
}

/// Scale a PNG down to MAX_WIDTH and re-encode it as compactly as the
/// `image` crate can; keep the original when that isn't smaller
fn shrink(name: &str, data: Vec<u8>) -> Vec<u8> {
    if !name.to_lowercase().ends_with(".png") {
        return data;
    }
    let Ok(img) = image::load_from_memory(&data) else { return data };
    let img = if img.width() > MAX_WIDTH {
        let h = (img.height() as u64 * MAX_WIDTH as u64 / img.width() as u64) as u32;
        img.resize_exact(MAX_WIDTH, h.max(1), image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    // Drop the alpha channel when it's fully opaque
    let img = if img.color().has_alpha() && img.to_rgba8().pixels().all(|p| p.0[3] == 255) {
        image::DynamicImage::ImageRgb8(img.to_rgb8())
    } else {
        img
    };
    let mut buf = Vec::new();
    let enc = image::codecs::png::PngEncoder::new_with_quality(
        Cursor::new(&mut buf),
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    );
    if img.write_with_encoder(enc).is_err() || buf.len() >= data.len() {
        return data;
    }
    buf
}
