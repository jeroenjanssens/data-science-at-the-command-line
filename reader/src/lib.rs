//! tomes: read books made with Quarto in the terminal. The `tomes` binary
//! reads any book; the `dsatcl` crate (in `dsatcl/`) builds the same reader
//! with Data Science at the Command Line built in.

mod app;
mod book;
mod cli;
mod clipboard;
mod config;
mod images;
mod keys;
mod layout;
mod library;
mod model;
mod quarto;
mod search;
mod source;
mod termpane;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

pub use cli::{main, Profile};

/// Data Science at the Command Line on the web
pub const SITE_URL: &str = "https://dsatcl.jeroenjanssens.com/";
