//! Configuration (`config.toml`, written by you) and state (`state.json`,
//! written by the reader: where you were, your settings, bookmarks).
//!
//! Both live in `$XDG_CONFIG_HOME/<app>` and `$XDG_STATE_HOME/<app>`
//! (`~/.config` and `~/.local/state` by default), where the app is `tomes`
//! or `dsatcl`. `TOMES_HOME` or `DSATCL_HOME` puts both in one directory.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::clipboard::Method;
use crate::theme::ColorMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SendTo {
    Auto,
    Tmux,
    Terminal,
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunIn {
    Docker,
    Local,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `terminal` or `book` (overrides the saved choice)
    pub colors: Option<ColorMode>,
    /// Light or dark (overrides detection and the saved choice)
    pub dark: Option<bool>,
    /// Maximum width of the text
    pub width: usize,
    /// Code blocks: `fill` (a background) or `border` (a rounded border)
    pub code_blocks: Option<String>,
    /// `auto`, `kitty`, `iterm2`, `sixel`, `halfblocks`, or `none`
    pub images: String,
    /// The tallest an image may be, in rows
    pub max_image_rows: usize,
    pub mouse: Option<bool>,
    /// Clickable links (OSC 8)
    pub hyperlinks: bool,
    pub sidebar: Option<bool>,
    /// Fold the output of terminal blocks with more lines than this (0: never)
    pub fold_output_after: usize,
    pub clipboard: Method,
    /// Where `s` sends commands
    pub send: SendTo,
    /// `auto`, `bottom`, or `right`
    pub terminal_position: String,
    /// Run the follow-along terminal in Docker or locally (overrides the saved choice)
    pub run_in: Option<RunIn>,
    pub docker_image: String,
    pub shell: Option<String>,
    /// Lines to keep above and below the cursor
    pub scrolloff: usize,
    /// Animate half-page and page scrolling
    pub smooth_scroll: bool,
    /// `vim` or `less`
    pub keys_preset: String,
    /// Extra bindings: key sequence = action, e.g. `"ctrl-n" = "next-chapter"`
    pub keys: HashMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            colors: None,
            dark: None,
            width: 82,
            code_blocks: None,
            images: "auto".into(),
            max_image_rows: 30,
            mouse: None,
            hyperlinks: true,
            sidebar: None,
            fold_output_after: 30,
            clipboard: Method::Auto,
            send: SendTo::Auto,
            terminal_position: "auto".into(),
            run_in: None,
            docker_image: "datasciencetoolbox/dsatcl2e".into(),
            shell: None,
            scrolloff: 4,
            smooth_scroll: false,
            keys_preset: "vim".into(),
            keys: HashMap::new(),
        }
    }
}

static APP: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// `tomes` or `dsatcl`: each has its own configuration and state
pub fn set_app(name: &'static str) {
    let _ = APP.set(name);
}

pub fn app_name() -> &'static str {
    APP.get().copied().unwrap_or("tomes")
}

/// `TOMES_HOME` or `DSATCL_HOME` puts the configuration and state in one directory
fn home_override() -> Option<PathBuf> {
    std::env::var_os(format!("{}_HOME", app_name().to_uppercase())).map(PathBuf::from)
}

fn xdg(var: &str, default: &str) -> Option<PathBuf> {
    if let Some(v) = std::env::var_os(var) {
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    dirs::home_dir().map(|h| h.join(default))
}

pub fn config_path() -> Option<PathBuf> {
    home_override()
        .or_else(|| xdg("XDG_CONFIG_HOME", ".config").map(|d| d.join(app_name())))
        .map(|d| d.join("config.toml"))
}

pub fn state_path() -> Option<PathBuf> {
    home_override()
        .or_else(|| xdg("XDG_STATE_HOME", ".local/state").map(|d| d.join(app_name())))
        .map(|d| d.join("state.json"))
}

impl Config {
    pub fn load() -> (Config, Option<String>) {
        let Some(path) = config_path() else { return (Config::default(), None) };
        match std::fs::read_to_string(&path) {
            Ok(s) => match toml::from_str(&s) {
                Ok(c) => (c, None),
                Err(e) => (Config::default(), Some(format!("{}: {e}", path.display()))),
            },
            Err(_) => (Config::default(), None),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Location {
    pub page: String,
    pub unit: u32,
    /// Lines into the unit
    pub offset: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bookmark {
    pub at: Location,
    pub label: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BookState {
    pub at: Option<Location>,
    pub marks: HashMap<char, Location>,
    pub bookmarks: Vec<Bookmark>,
    /// Pages you've opened
    pub visited: Vec<String>,
    /// The book's title and where it came from (for the list of books)
    pub title: Option<String>,
    pub location: Option<String>,
    /// When it was last opened (seconds since 1970)
    pub opened: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub books: HashMap<String, BookState>,
    pub colors: Option<ColorMode>,
    pub dark: Option<bool>,
    pub mouse: Option<bool>,
    pub sidebar: Option<bool>,
    pub run_in: Option<RunIn>,
    pub sidebar_width: Option<u16>,
    pub code_blocks: Option<String>,
}

impl State {
    pub fn load() -> State {
        state_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = state_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let tmp = p.with_extension("json.tmp");
                if std::fs::write(&tmp, s).is_ok() {
                    let _ = std::fs::rename(tmp, p);
                }
            }
        }
    }
}

pub const EXAMPLE: &str = r#"# Configuration of tomes / dsatcl (all settings are optional)

# colors = "terminal"        # or "book": the book's own palette
# dark = true                # light or dark (default: follow the terminal)
# code_blocks = "fill"       # or "border": a rounded border instead of a background
# width = 82                 # maximum width of the text (82 fits 80-column code)
# images = "auto"            # kitty, iterm2, sixel, halfblocks, or none
# max_image_rows = 30
# mouse = true
# hyperlinks = true          # clickable links (OSC 8)
# sidebar = true
# fold_output_after = 30     # fold long output (0: never)
# clipboard = "auto"         # system, tmux, or osc52
# send = "auto"              # where `s` sends commands: tmux, terminal, or clipboard
# terminal_position = "auto" # bottom or right
# run_in = "docker"          # or "local"
# docker_image = "datasciencetoolbox/dsatcl2e"
# shell = "/bin/zsh"
# scrolloff = 4
# smooth_scroll = false
# keys_preset = "vim"        # or "less"

[keys]
# "ctrl-n" = "next-chapter"
# "ctrl-p" = "prev-chapter"
"#;
