//! The embedded terminal: a shell (or the Docker image) in a pane next to
//! the book, so you can follow along. `portable-pty` runs it, `avt` keeps
//! the screen.

use std::io::{Read, Write};
use std::sync::mpsc::Sender;

use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TColor, Modifier, Style as TStyle};

use crate::theme::Theme;

pub struct TermPane {
    vt: avt::Terminal,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    pending: Vec<u8>,
    pub cols: u16,
    pub rows: u16,
    pub title: String,
    pub exited: bool,
    /// Rows scrolled back into history (0: live)
    pub scroll: usize,
}

pub enum PtyMsg {
    Output(Vec<u8>),
    Exited,
}

impl TermPane {
    pub fn spawn<T: Send + 'static>(
        argv: &[String],
        title: String,
        cols: u16,
        rows: u16,
        tx: Sender<T>,
        wrap: fn(PtyMsg) -> T,
    ) -> Result<Self> {
        let pty = native_pty_system();
        let pair = pty.openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })?;
        let mut cmd = CommandBuilder::new(&argv[0]);
        for a in &argv[1..] {
            cmd.arg(a);
        }
        if let Ok(cwd) = std::env::current_dir() {
            cmd.cwd(cwd);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env_remove("TMUX");
        cmd.env_remove("TMUX_PANE");
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => {
                        let _ = tx.send(wrap(PtyMsg::Exited));
                        break;
                    }
                    Ok(n) => {
                        if tx.send(wrap(PtyMsg::Output(buf[..n].to_vec()))).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let vt = avt::Terminal::with_scrollback(cols.max(1) as usize, rows.max(1) as usize, Some(5000))
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(TermPane {
            vt,
            writer,
            master: pair.master,
            child,
            pending: Vec::new(),
            cols,
            rows,
            title,
            exited: false,
            scroll: 0,
        })
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        // Answer "where is the cursor?" (some shells and tools ask)
        if bytes.windows(4).any(|w| w == b"\x1b[6n") {
            let c = self.vt.cursor();
            let _ = write!(self.writer, "\x1b[{};{}R", c.row + 1, c.col + 1);
        }
        self.pending.extend_from_slice(bytes);
        let valid = match std::str::from_utf8(&self.pending) {
            Ok(_) => self.pending.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => self.pending.len(),
        };
        let chunk: Vec<u8> = self.pending.drain(..valid).collect();
        let text = String::from_utf8_lossy(&chunk);
        self.vt.feed(text.as_ref());
        self.scroll = 0;
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        if cols == self.cols && rows == self.rows || cols == 0 || rows == 0 {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let _ = self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        self.vt.resize(cols as usize, rows as usize);
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// Type text at the prompt; with `run`, press Enter too
    pub fn send_text(&mut self, text: &str, run: bool) {
        let text = text.replace("\r\n", "\n");
        if self.vt.bracketed_paste_mode() {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            // Without bracketed paste a newline would run the line
            self.write(text.replace('\n', "\r").as_bytes());
        }
        if run {
            self.write(b"\r");
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.send_text(text, false);
    }

    pub fn key(&mut self, key: KeyEvent) {
        let app = self.vt.cursor_key_app_mode();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let mut bytes: Vec<u8> = match key.code {
            KeyCode::Char(c) if ctrl => {
                let c = c.to_ascii_lowercase();
                match c {
                    'a'..='z' => vec![c as u8 - b'a' + 1],
                    ' ' | '@' | '2' => vec![0],
                    '[' | '3' => vec![27],
                    '\\' | '4' => vec![28],
                    ']' | '5' => vec![29],
                    '^' | '6' => vec![30],
                    '_' | '7' | '/' => vec![31],
                    _ => c.to_string().into_bytes(),
                }
            }
            KeyCode::Char(c) => c.to_string().into_bytes(),
            KeyCode::Enter => vec![b'\r'],
            KeyCode::Tab => vec![b'\t'],
            KeyCode::BackTab => b"\x1b[Z".to_vec(),
            KeyCode::Backspace => vec![0x7f],
            KeyCode::Esc => vec![27],
            KeyCode::Left => {
                if app {
                    b"\x1bOD".to_vec()
                } else {
                    b"\x1b[D".to_vec()
                }
            }
            KeyCode::Right => {
                if app {
                    b"\x1bOC".to_vec()
                } else {
                    b"\x1b[C".to_vec()
                }
            }
            KeyCode::Up => {
                if app {
                    b"\x1bOA".to_vec()
                } else {
                    b"\x1b[A".to_vec()
                }
            }
            KeyCode::Down => {
                if app {
                    b"\x1bOB".to_vec()
                } else {
                    b"\x1b[B".to_vec()
                }
            }
            KeyCode::Home => b"\x1b[H".to_vec(),
            KeyCode::End => b"\x1b[F".to_vec(),
            KeyCode::PageUp => b"\x1b[5~".to_vec(),
            KeyCode::PageDown => b"\x1b[6~".to_vec(),
            KeyCode::Delete => b"\x1b[3~".to_vec(),
            KeyCode::Insert => b"\x1b[2~".to_vec(),
            KeyCode::F(n) => match n {
                1 => b"\x1bOP".to_vec(),
                2 => b"\x1bOQ".to_vec(),
                3 => b"\x1bOR".to_vec(),
                4 => b"\x1bOS".to_vec(),
                5 => b"\x1b[15~".to_vec(),
                6..=10 => format!("\x1b[{}~", n + 11).into_bytes(),
                11 | 12 => format!("\x1b[{}~", n + 12).into_bytes(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        if alt && !bytes.is_empty() {
            bytes.insert(0, 27);
        }
        self.write(&bytes);
    }

    pub fn mouse(&mut self, kind: MouseEventKind) {
        match kind {
            MouseEventKind::ScrollUp => self.scroll += 3,
            MouseEventKind::ScrollDown => self.scroll = self.scroll.saturating_sub(3),
            _ => {}
        }
    }

    pub fn check_exit(&mut self) -> bool {
        if let Ok(Some(_)) = self.child.try_wait() {
            self.exited = true;
        }
        self.exited
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme, focused: bool) {
        let rows: Vec<&avt::Row> = self.vt.screen().all_rows().collect();
        let total = rows.len();
        let h = area.height as usize;
        let max_scroll = total.saturating_sub(h);
        let scroll = self.scroll.min(max_scroll);
        let start = total.saturating_sub(h + scroll);
        for (y, row) in rows[start..(start + h).min(total)].iter().enumerate() {
            let mut x = 0u16;
            for cell in row.cells() {
                if x >= area.width {
                    break;
                }
                let w = cell.width();
                if w == 0 {
                    continue;
                }
                let pen = cell.pen();
                let mut st = TStyle::default();
                if let Some(c) = pen.foreground() {
                    st = st.fg(conv(c, theme));
                }
                if let Some(c) = pen.background() {
                    st = st.bg(conv(c, theme));
                }
                if pen.is_bold() {
                    st = st.add_modifier(Modifier::BOLD);
                }
                if pen.is_faint() {
                    st = st.add_modifier(Modifier::DIM);
                }
                if pen.is_italic() {
                    st = st.add_modifier(Modifier::ITALIC);
                }
                if pen.is_underline() {
                    st = st.add_modifier(Modifier::UNDERLINED);
                }
                if pen.is_strikethrough() {
                    st = st.add_modifier(Modifier::CROSSED_OUT);
                }
                if pen.is_inverse() {
                    st = st.add_modifier(Modifier::REVERSED);
                }
                let ch = cell.char();
                let ch = if ch == '\0' { ' ' } else { ch };
                let pos = (area.x + x, area.y + y as u16);
                if let Some(c) = buf.cell_mut(pos) {
                    c.set_char(ch);
                    c.set_style(theme.base().patch(st));
                }
                x += w as u16;
            }
        }
        if focused && scroll == 0 {
            let c = self.vt.cursor();
            if c.visible {
                let vt_rows = self.rows as usize;
                let row_on_screen = (h + c.row).saturating_sub(vt_rows.min(total));
                let pos = (area.x + c.col as u16, area.y + row_on_screen as u16);
                if pos.0 < area.x + area.width && pos.1 < area.y + area.height {
                    if let Some(cell) = buf.cell_mut(pos) {
                        cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                    }
                }
            }
        }
    }
}

fn conv(c: avt::Color, theme: &Theme) -> TColor {
    match c {
        avt::Color::Indexed(i) => {
            let m = if i < 16 { crate::model::Color::Ansi(i) } else { crate::model::Color::Indexed(i) };
            theme
                .style(crate::theme::Role::Text, &crate::model::Style { fg: Some(m), ..Default::default() }, false)
                .fg
                .unwrap_or(TColor::Reset)
        }
        avt::Color::RGB(rgb) => TColor::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

/// tmux as the place to send commands to
pub mod tmux {
    use std::io::Write;
    use std::process::{Command, Stdio};

    pub fn inside() -> bool {
        std::env::var_os("TMUX").is_some()
    }

    fn run(args: &[&str]) -> Option<String> {
        let out = Command::new("tmux").args(args).stderr(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Panes in our window, except our own: (id, label)
    pub fn other_panes() -> Vec<(String, String)> {
        let me = std::env::var("TMUX_PANE").unwrap_or_default();
        let target = if me.is_empty() { None } else { Some(me.as_str()) };
        let mut args = vec![
            "list-panes",
            "-F",
            "#{pane_id}\t#{pane_index}: #{pane_current_command} (#{pane_width}x#{pane_height})",
        ];
        if let Some(t) = target {
            args.extend(["-t", t]);
        }
        run(&args)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter(|(id, _)| *id != me)
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    /// The pane to send to: the last active pane in our window, or another one
    pub fn default_pane() -> Option<String> {
        let others = other_panes();
        let last = run(&["display-message", "-p", "-t", "{last}", "#{pane_id}"]);
        if let Some(l) = last {
            if others.iter().any(|(id, _)| *id == l) {
                return Some(l);
            }
        }
        others.first().map(|(id, _)| id.clone())
    }

    /// Open a pane next to ours (without moving focus there)
    pub fn split() -> Option<String> {
        let me = std::env::var("TMUX_PANE").unwrap_or_default();
        let mut args = vec!["split-window", "-h", "-d", "-P", "-F", "#{pane_id}"];
        if !me.is_empty() {
            args.extend(["-t", me.as_str()]);
        }
        let pane = run(&args)?;
        // Give the new shell time to start before typing into it
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(1500) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let cursor = run(&["display-message", "-p", "-t", &pane, "#{cursor_x}"]).unwrap_or_default();
            if cursor != "0" && !cursor.is_empty() {
                break;
            }
        }
        Some(pane)
    }

    pub fn exists(pane: &str) -> bool {
        run(&["display-message", "-p", "-t", pane, "#{pane_id}"]).is_some_and(|p| p == pane)
    }

    /// Paste text into a pane (bracketed, so multi-line commands don't run
    /// line by line); with `run`, press Enter too
    pub fn send(pane: &str, text: &str, run_it: bool) -> bool {
        let Ok(mut child) = Command::new("tmux")
            .args(["load-buffer", "-b", "dsatcl-send", "-"])
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if !child.wait().is_ok_and(|s| s.success()) {
            return false;
        }
        if run(&["paste-buffer", "-p", "-d", "-b", "dsatcl-send", "-t", pane]).is_none() {
            return false;
        }
        if run_it {
            run(&["send-keys", "-t", pane, "Enter"]);
        }
        true
    }
}
