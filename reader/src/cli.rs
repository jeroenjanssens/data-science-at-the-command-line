//! The command line: the reader and the commands (`cat`, `toc`, …), for both
//! `tomes` (any Quarto book) and `dsatcl` (with Data Science at the Command
//! Line built in).

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    self, BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::{execute, queue};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use ratatui_image::picker::{Picker, ProtocolType};

use crate::app::{App, Mode, Msg};
use crate::book::Book;
use crate::config::{Config, State};
use crate::source::{Source, UrlSource};
use crate::theme::{ColorMode, Theme};

use crate::SITE_URL;
use crate::{config, images, keys, layout, model, search, source, ui};

#[derive(Parser)]
#[command(args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
    /// A book to read: a URL, a directory with Quarto's output, or an HTML file
    location: Option<String>,
    /// Open this chapter (a number, a file name, or part of the title)
    #[arg(short, long, global = true)]
    chapter: Option<String>,
    /// Colors: `terminal` (your palette) or `book` (the book's palette)
    #[arg(long, global = true, value_parser = ["terminal", "book"])]
    colors: Option<String>,
    /// Use the book's light colors
    #[arg(long, global = true, conflicts_with = "dark")]
    light: bool,
    /// Use the book's dark colors
    #[arg(long, global = true)]
    dark: bool,
    /// Images: auto, kitty, iterm2, sixel, halfblocks, or none
    #[arg(long, global = true)]
    images: Option<String>,
    /// Don't show images
    #[arg(long, global = true)]
    no_images: bool,
    /// Don't use the mouse (the terminal selects text as usual)
    #[arg(long, global = true)]
    no_mouse: bool,
    /// Maximum width of the text
    #[arg(long, global = true)]
    width: Option<usize>,
    /// Read the current website instead of the copy in this program
    #[arg(long, global = true)]
    online: bool,
    /// Another Quarto book or website (a directory, an HTML file, or a URL)
    /// for any command, e.g. `--book ./_book toc`
    #[arg(short, long, global = true, value_name = "LOCATION")]
    book: Option<String>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Read another Quarto book or website: a directory, an HTML file, or a URL
    Open { location: String },
    /// Print a chapter (with colors when the output is a terminal)
    Cat {
        chapter: Option<String>,
        /// Colors: auto, always, or never
        #[arg(long, default_value = "auto")]
        color: String,
    },
    /// Print the outline
    Toc,
    /// Search the book and print the matches
    Search {
        query: Vec<String>,
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Print every command of a chapter (as a script you can follow)
    Commands { chapter: Option<String> },
    /// Look up a command-line tool in the book
    Tool { name: String },
    /// Download the data files that the book uses (data.zip)
    Data {
        /// Where to save data.zip
        #[arg(long, default_value = ".")]
        dir: PathBuf,
    },
    /// Print (or run) the Docker command that starts the Data Science Toolbox
    Docker {
        /// Run it
        #[arg(long)]
        run: bool,
    },
    /// Show where the configuration lives, or create it
    Config {
        /// Write an example configuration file if there is none
        #[arg(long)]
        init: bool,
    },
}

/// What makes `tomes` and `dsatcl` different
pub struct Profile {
    pub name: &'static str,
    pub version: &'static str,
    pub about: &'static str,
    pub examples: &'static str,
    /// Data Science at the Command Line is the default book (and `data`,
    /// `docker`, `--online` are there)
    pub dsatcl: bool,
}

impl Profile {
    pub const TOMES: Profile = Profile {
        name: "tomes",
        version: env!("CARGO_PKG_VERSION"),
        about: "Read books made with Quarto in your terminal",
        examples: "Examples:\n  tomes                          Read where you left off (or pick a book)\n  tomes https://r4ds.hadley.nz/  Read R for Data Science\n  tomes ./_book                  Read a Quarto book on your computer\n  tomes -b ./_book toc           Print the outline\n  tomes -b ./_book cat 3         Print chapter 3\n  tomes -b ./_book search join   Search the book\n\nIn the reader, press ? for all keys and Space o for other books.",
        dsatcl: false,
    };

    pub const DSATCL: Profile = Profile {
        name: "dsatcl",
        version: env!("DSATCL_LONG_VERSION"),
        about: "Read Data Science at the Command Line in your terminal",
        examples: "Examples:\n  dsatcl                    Read the book (where you left off)\n  dsatcl -c 5               Open chapter 5\n  dsatcl cat 5 | less -R    Print chapter 5\n  dsatcl commands 5         Print every command of chapter 5\n  dsatcl search jq          Search the book\n  dsatcl tool jq            Look up a tool\n  dsatcl data               Download the data files\n  dsatcl https://r4ds.hadley.nz/   Read another Quarto book\n\nIn the reader, press ? for all keys and Space o for other books.",
        dsatcl: true,
    };
}

fn source_for(cli: &Cli, profile: &Profile, state: &State) -> Result<Arc<dyn Source>> {
    let location = match &cli.command {
        Some(Cmd::Open { location }) => Some(location.as_str()),
        _ => cli.location.as_deref().or(cli.book.as_deref()),
    };
    match location {
        Some(l) => source::open_location(l),
        None if profile.dsatcl && cli.online => Ok(Arc::new(UrlSource::new(SITE_URL))),
        None if profile.dsatcl => source::open_location(source::EMBEDDED),
        None => {
            // The book you read last, or a welcome page with books to pick
            let last = state
                .books
                .values()
                .filter(|b| b.location.as_deref().is_some_and(|l| l != source::WELCOME))
                .max_by_key(|b| b.opened)
                .and_then(|b| b.location.clone());
            match last.and_then(|l| source::open_location(&l).ok()) {
                Some(s) => Ok(s),
                None => Ok(Arc::new(source::WelcomeSource)),
            }
        }
    }
}

fn truecolor() -> bool {
    if let Ok(c) = std::env::var("COLORTERM") {
        if c == "truecolor" || c == "24bit" {
            return true;
        }
    }
    if std::env::var_os("KITTY_WINDOW_ID").is_some() || std::env::var_os("WEZTERM_EXECUTABLE").is_some() {
        return true;
    }
    matches!(
        std::env::var("TERM_PROGRAM").as_deref(),
        Ok("iTerm.app") | Ok("WezTerm") | Ok("ghostty") | Ok("vscode") | Ok("Hyper") | Ok("tmux")
    ) || std::env::var("TERM").is_ok_and(|t| {
        t.contains("truecolor")
            || t.contains("24bit")
            || t.contains("kitty")
            || t.contains("ghostty")
            || t.contains("direct")
    })
}

fn detect_dark() -> Option<bool> {
    let mut opts = terminal_colorsaurus::QueryOptions::default();
    opts.timeout = Duration::from_millis(500);
    match terminal_colorsaurus::theme_mode(opts) {
        Ok(terminal_colorsaurus::ThemeMode::Dark) => Some(true),
        Ok(terminal_colorsaurus::ThemeMode::Light) => Some(false),
        Err(_) => None,
    }
}

fn make_theme(cli: &Cli, config: &Config, state: &State, book: &Book, detect: bool) -> Theme {
    // --light and --dark are about the book's colors (in terminal colors,
    // your terminal decides the background)
    let mode = match cli.colors.as_deref() {
        Some("book") => ColorMode::Book,
        Some("terminal") => ColorMode::Terminal,
        _ if cli.light || cli.dark => ColorMode::Book,
        _ => config.colors.or(state.colors).unwrap_or(ColorMode::Terminal),
    };
    let dark = if cli.dark {
        true
    } else if cli.light {
        false
    } else {
        config.dark.or(state.dark).or_else(|| if detect { detect_dark() } else { None }).unwrap_or(true)
    };
    let mut theme = Theme::new(mode, dark, truecolor(), &book.info.palettes);
    theme.code_border = config.code_blocks.as_deref().or(state.code_blocks.as_deref()) == Some("border");
    theme
}

fn chapter_of(book: &Book, arg: Option<&str>, state: &State) -> Result<String> {
    match arg {
        Some(a) => book.find(a).with_context(|| format!("no chapter {a:?} (try `{} toc`)", config::app_name())),
        None => Ok(state
            .books
            .get(&book.source.key())
            .and_then(|b| b.at.as_ref().map(|l| l.page.clone()))
            .unwrap_or_else(|| book.start())),
    }
}

pub fn main(profile: Profile) {
    config::set_app(profile.name);
    if let Err(e) = run(&profile) {
        restore_terminal();
        eprintln!("{}: {e:#}", profile.name);
        std::process::exit(1);
    }
}

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn run(profile: &Profile) -> Result<()> {
    START.get_or_init(Instant::now);
    let mut command = Cli::command()
        .name(profile.name)
        .bin_name(profile.name)
        .version(profile.version)
        .about(profile.about)
        .long_about(if profile.dsatcl {
            format!("{}, or any other book or website made with Quarto.", profile.about)
        } else {
            format!("{}: a book on the web, or one on your computer.", profile.about)
        })
        .after_help(profile.examples);
    if !profile.dsatcl {
        for sub in ["data", "docker", "tool"] {
            command = command.mut_subcommand(sub, |c| c.hide(true));
        }
        command = command.mut_arg("online", |a| a.hide(true));
    }
    let cli = Cli::from_arg_matches(&command.get_matches())?;
    if !profile.dsatcl && (matches!(cli.command, Some(Cmd::Data { .. }) | Some(Cmd::Docker { .. })) || cli.online) {
        bail!("that's for Data Science at the Command Line: use `dsatcl` (uvx dsatcl)");
    }
    let (mut config, config_error) = Config::load();
    if let Some(w) = cli.width {
        config.width = w.max(30);
    }
    let state = State::load();

    match &cli.command {
        Some(Cmd::Config { init }) => {
            let path = config::config_path().context("no home directory")?;
            if *init && !path.exists() {
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d)?;
                }
                std::fs::write(&path, config::EXAMPLE)?;
                println!("Wrote {}", path.display());
            } else {
                println!(
                    "Configuration: {}{}",
                    path.display(),
                    if path.exists() { "" } else { " (doesn't exist; --init creates it)" }
                );
                if let Some(s) = config::state_path() {
                    println!("State:         {}", s.display());
                }
                if let Some(e) = config_error {
                    println!("Error: {e}");
                }
            }
            return Ok(());
        }
        Some(Cmd::Docker { run }) => {
            let cwd = std::env::current_dir()?.display().to_string();
            let args = ["run", "--rm", "-it", "-v", &format!("{cwd}:/data"), &config.docker_image];
            if *run {
                let status = std::process::Command::new("docker").args(args).status().context("can't run docker")?;
                std::process::exit(status.code().unwrap_or(1));
            }
            println!(
                "docker {}",
                args.iter()
                    .map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.to_string() })
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            return Ok(());
        }
        Some(Cmd::Data { dir }) => {
            let url = format!("{SITE_URL}data.zip");
            let path = dir.join("data.zip");
            eprintln!("Downloading {url} …");
            let mut resp = ureq::get(&url).header("User-Agent", "dsatcl-reader").call()?;
            let data = resp.body_mut().with_config().limit(256 * 1024 * 1024).read_to_vec()?;
            std::fs::write(&path, &data)?;
            println!("Saved {} ({} KB). Unpack it with: unzip {}", path.display(), data.len() / 1024, path.display());
            return Ok(());
        }
        _ => {}
    }

    let source = source_for(&cli, profile, &state)?;
    let mut book = Book::open(source)?;

    match &cli.command {
        Some(Cmd::Toc) => {
            book.load_all_now();
            for c in book.info.chapters.clone() {
                if c.is_part {
                    println!("\n{}", c.title);
                    continue;
                }
                match &c.number {
                    Some(n) => println!("{n:>3}  {}", c.title),
                    None => println!("     {}", c.title),
                }
                if let Some(p) = book.page(&c.href) {
                    let lay = search::flat_layout(&p);
                    for h in lay.headings.iter().filter(|h| h.level == 2) {
                        match &h.number {
                            Some(n) => println!("       {n} {}", h.title),
                            None => println!("       {}", h.title),
                        }
                    }
                }
            }
            return Ok(());
        }
        Some(Cmd::Search { query, limit }) => {
            book.load_all_now();
            let mut index = search::Index::default();
            for h in book.order.clone() {
                if let Some(p) = book.page(&h) {
                    index.add(&p, &book.label(&h));
                }
            }
            let q = query.join(" ");
            let hits = index.search(&q, *limit);
            if hits.is_empty() {
                eprintln!("No matches for {q:?}");
                std::process::exit(1);
            }
            let tty = std::io::stdout().is_terminal();
            for h in hits {
                let e = index.entry(&h);
                if tty {
                    println!("\x1b[2m{}\x1b[0m\n  {} {}", e.section, e.kind.icon(), search::snippet(&e.text, &q, 100));
                } else {
                    println!("{}\t{}\t{}", e.page, e.section, e.text);
                }
            }
            return Ok(());
        }
        Some(Cmd::Commands { chapter }) => {
            let href = chapter_of(&book, chapter.as_deref().or(cli.chapter.as_deref()), &state)?;
            let page = book.page(&href).context("can't read the chapter")?;
            let lay = search::flat_layout(&page);
            println!("# {}", book.label(&href));
            let mut last_heading = None;
            for t in &lay.targets {
                if let layout::TargetKind::Term { commands, .. } = &t.kind {
                    if commands.is_empty() {
                        continue;
                    }
                    let h = lay.heading_at(t.start);
                    if h != last_heading {
                        if let Some(h) = h {
                            let h = &lay.headings[h];
                            if h.level > 1 {
                                println!(
                                    "\n# {}{}",
                                    h.number.as_ref().map(|n| format!("{n} ")).unwrap_or_default(),
                                    h.title
                                );
                            }
                        }
                        last_heading = h;
                    }
                    println!("{commands}");
                }
            }
            return Ok(());
        }
        Some(Cmd::Cat { chapter, color }) => {
            let href = chapter_of(&book, chapter.as_deref().or(cli.chapter.as_deref()), &state)?;
            let page = book.page(&href).context("can't read the chapter")?;
            let tty = std::io::stdout().is_terminal();
            let color = match color.as_str() {
                "always" => true,
                "never" => false,
                _ => tty && std::env::var_os("NO_COLOR").is_none(),
            };
            let width = cli
                .width
                .or_else(|| if tty { terminal::size().ok().map(|(w, _)| (w as usize).saturating_sub(2)) } else { None })
                .unwrap_or(82)
                .min(config.width.max(cli.width.unwrap_or(0)));
            let theme = make_theme(&cli, &config, &state, &book, false);
            let none = std::collections::HashSet::new();
            let size = |_: &str| None;
            let opts = layout::Options {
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
            let lay = layout::layout(&page, &opts);
            let text = ui::ansi(&lay, &theme, color);
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes());
            return Ok(());
        }
        _ => {}
    }

    // The reader
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        bail!("the reader needs a terminal (try `{} cat`)", profile.name);
    }
    let mut start = None;
    if let Some(Cmd::Tool { name }) = &cli.command {
        let (href, anchor) = book.tool(name).with_context(|| format!("no tool {name:?} in the book"))?;
        start = Some((href, Some(anchor)));
    } else if let Some(c) = &cli.chapter {
        let href = book.find(c).with_context(|| format!("no chapter {c:?} (try `{} toc`)", profile.name))?;
        start = Some((href, None));
    }

    let (keymap, key_errors) = keys::Keymap::new(&config.keys_preset, &config.keys);
    if cli.no_mouse {
        config.mouse = Some(false);
    }

    setup_terminal()?;
    std::panic::set_hook(Box::new(|info| {
        restore_terminal();
        eprintln!("{info}");
    }));

    // Images: ask the terminal what it can do
    let image_setting =
        if cli.no_images { "none".to_string() } else { cli.images.clone().unwrap_or(config.images.clone()) };
    let picker = match image_setting.as_str() {
        "none" | "off" | "false" => None,
        setting => {
            let mut p = image_picker();
            match setting {
                "kitty" => p.set_protocol_type(ProtocolType::Kitty),
                "iterm2" | "iterm" => p.set_protocol_type(ProtocolType::Iterm2),
                "sixel" => p.set_protocol_type(ProtocolType::Sixel),
                "halfblocks" | "blocks" => p.set_protocol_type(ProtocolType::Halfblocks),
                _ => {}
            }
            Some(p)
        }
    };
    let images = images::Images::new(picker, book.source.clone());
    // Only now ask for the background color: a late answer to that question
    // would otherwise be read as the answer about images
    let theme = make_theme(&cli, &config, &state, &book, true);
    // Drop answers that came in after their question timed out, so they
    // aren't read as key presses
    while event::poll(Duration::from_millis(30)).unwrap_or(false) {
        let _ = event::read();
    }

    let (tx, rx) = mpsc::channel::<Msg>();
    book.load_all(tx.clone(), |p| Msg::Page(0, p));
    let mut app = App::new(book, config, state, theme, keymap, images, tx.clone(), start);
    if app.book.source.key() == source::WELCOME {
        app.open_library();
    }
    if let Some(e) = config_error {
        app.toast(format!("Config error: {e}"));
    } else if let Some(e) = key_errors.first() {
        app.toast(format!("Config: {e}"));
    } else if app.state.books.get(&app.book.source.key()).is_none_or(|b| b.visited.len() <= 1) {
        app.toast("Welcome! Press ? for the keys, Space e for the outline, Ctrl-p to search");
    }

    // Read input on a thread, so everything arrives on one channel
    {
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            match event::read() {
                Ok(Event::Key(k)) => {
                    if tx.send(Msg::Key(k)).is_err() {
                        break;
                    }
                }
                Ok(Event::Mouse(m)) => {
                    let _ = tx.send(Msg::Mouse(m));
                }
                Ok(Event::Paste(s)) => {
                    let _ = tx.send(Msg::Paste(s));
                }
                Ok(Event::Resize(_, _)) => {
                    let _ = tx.send(Msg::Resize);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        });
    }

    let result = event_loop(&mut app, rx);
    app.save_state();
    if let Some(t) = app.term.as_mut() {
        t.kill();
    }
    restore_terminal();
    result
}

/// Which image protocol the terminal supports. Asking the terminal is the
/// reliable way, but in tmux without passthrough nobody answers (and the
/// question would eat a key press), so there we use half blocks.
#[allow(deprecated)]
fn image_picker() -> Picker {
    if std::env::var_os("TMUX").is_some() {
        let passthrough = std::process::Command::new("tmux")
            .args(["show", "-Av", "allow-passthrough"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if passthrough != "on" && passthrough != "all" {
            let mut p = match terminal::window_size() {
                Ok(ws) if ws.width > 0 && ws.columns > 0 && ws.rows > 0 => {
                    Picker::from_fontsize(((ws.width / ws.columns).max(1), (ws.height / ws.rows).max(1)).into())
                }
                _ => Picker::halfblocks(),
            };
            p.set_protocol_type(ProtocolType::Halfblocks);
            return p;
        }
    }
    Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
}

fn setup_terminal() -> Result<()> {
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    execute!(out, EnterAlternateScreen, EnableBracketedPaste)?;
    if terminal::supports_keyboard_enhancement().unwrap_or(false) {
        let _ = execute!(out, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    Ok(())
}

fn restore_terminal() {
    let mut out = std::io::stdout();
    let _ = execute!(
        out,
        PopKeyboardEnhancementFlags,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = terminal::disable_raw_mode();
}

fn event_loop(app: &mut App, rx: mpsc::Receiver<Msg>) -> Result<()> {
    let mut term = Terminal::new(CrosstermBackend::new(std::io::stdout()))?;
    term.hide_cursor()?;
    let mut mouse_on = false;
    let mut last_toast_redraw = Instant::now();
    let mut first_frame = None;
    let timing = std::env::var_os("DSATCL_TIMING").is_some();
    loop {
        if app.mouse != mouse_on {
            mouse_on = app.mouse;
            if mouse_on {
                execute!(std::io::stdout(), EnableMouseCapture)?;
            } else {
                execute!(std::io::stdout(), DisableMouseCapture)?;
            }
        }
        app.tick_anim();
        queue!(std::io::stdout(), BeginSynchronizedUpdate)?;
        if app.needs_clear {
            app.needs_clear = false;
            // Not term.clear(): that asks for the cursor position, and the
            // input thread would eat the answer
            let size = term.size()?;
            term.resize(ratatui::layout::Rect::new(0, 0, size.width, size.height))?;
        }

        let completed = term.draw(|f| app.draw(f))?;
        // Clickable links
        if app.config.hyperlinks && matches!(app.mode, Mode::Normal | Mode::Visual { .. } | Mode::Search { .. }) {
            let links: Vec<(u16, u16, u16, String)> = app
                .screen_links
                .iter()
                .filter_map(|s| {
                    let link = app.page.links.get(s.link)?;
                    let url = match &link.target {
                        model::Target::External(u) => u.clone(),
                        model::Target::Footnote(_) => return None,
                        _ => app.book.source.web_url(&link.href)?,
                    };
                    Some((s.y, s.x0, s.x1, url))
                })
                .collect();
            let mut out = std::io::stdout();
            ui::hyperlinks(&mut out, completed.buffer, &links)?;
        }
        execute!(std::io::stdout(), EndSynchronizedUpdate)?;
        if first_frame.is_none() {
            first_frame = START.get().map(|s| s.elapsed());
        }
        if app.quit {
            if timing {
                if let Some(t) = first_frame {
                    app.toast(format!("first frame after {} ms", t.as_millis()));
                    eprintln!("{}: first frame after {} ms", config::app_name(), t.as_millis());
                }
            }
            return Ok(());
        }
        // Drawing asked for a full redraw (images moved)
        if app.needs_clear {
            continue;
        }
        // Wait for something to happen
        let timeout = if app.anim.is_some() {
            Duration::from_millis(16)
        } else if app.toast.as_ref().is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(3600)) {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(1000)
        };
        match rx.recv_timeout(timeout) {
            Ok(msg) => {
                app.on_msg(msg);
                // Handle everything that's waiting before drawing again
                let start = Instant::now();
                while let Ok(m) = rx.try_recv() {
                    app.on_msg(m);
                    if app.quit || start.elapsed() > Duration::from_millis(30) {
                        break;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_toast_redraw.elapsed() > Duration::from_secs(1) {
                    last_toast_redraw = Instant::now();
                }
                if let Some(t) = app.term.as_mut() {
                    t.check_exit();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
