//! dsatcl: Data Science at the Command Line in your terminal. This is the
//! tomes reader (https://tomes.jeroenjanssens.com) with the book built in.

use std::borrow::Cow;

/// The book on the web
const URL: &str = "https://dsatcl.jeroenjanssens.com/";

#[cfg(embed_book)]
#[derive(rust_embed::RustEmbed)]
#[folder = "$DSATCL_BOOK_DIR"]
struct Book;

/// The files of the rendered book (book/2.5e/_book, prepared by build.rs)
#[cfg(embed_book)]
fn files(path: &str) -> Option<Cow<'static, [u8]>> {
    Book::get(path).map(|f| f.data)
}

/// Built without the book: tomes reads it from the web instead
#[cfg(not(embed_book))]
fn files(_path: &str) -> Option<Cow<'static, [u8]>> {
    None
}

fn main() {
    let companion = tomes::Companion {
        key: "dsatcl",
        url: URL,
        files,
        data_url: Some("https://dsatcl.jeroenjanssens.com/data.zip"),
        docker_image: Some("datasciencetoolbox/dsatcl2e"),
        toolbox_env: Some("DSATCL_TOOLBOX"),
    };
    let profile = tomes::Profile {
        name: "dsatcl",
        version: env!("DSATCL_LONG_VERSION"),
        about: "Read Data Science at the Command Line in your terminal",
        examples: "Examples:\n  dsatcl                    Read the book (where you left off)\n  dsatcl -c 5               Open chapter 5\n  dsatcl cat 5 | less -R    Print chapter 5\n  dsatcl commands 5         Print every command of chapter 5\n  dsatcl search jq          Search the book\n  dsatcl tool jq            Look up a tool\n  dsatcl data               Download the data files\n  dsatcl https://r4ds.hadley.nz/   Read another Quarto book\n\nIn the reader, press ? for all keys and Space o for other books.\ndsatcl is tomes with the book built in: https://tomes.jeroenjanssens.com",
        companion: Some(companion),
    };
    tomes::main(profile);
}
