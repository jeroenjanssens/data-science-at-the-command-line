//! Copying to the clipboard: the system clipboard when we're local, tmux's
//! buffer (which tmux also sends to the outer terminal), or OSC 52 (works
//! over SSH).

use std::io::Write;
use std::process::{Command, Stdio};

use base64::Engine;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Auto,
    System,
    Tmux,
    Osc52,
}

fn pipe(cmd: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) =
        Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() {
            return false;
        }
    }
    child.wait().is_ok_and(|s| s.success())
}

fn system(text: &str) -> bool {
    if cfg!(target_os = "macos") {
        return pipe("pbcopy", &[], text);
    }
    if cfg!(target_os = "windows") {
        return pipe("clip.exe", &[], text);
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && pipe("wl-copy", &[], text) {
        return true;
    }
    if std::env::var_os("DISPLAY").is_some() {
        return pipe("xclip", &["-selection", "clipboard"], text) || pipe("xsel", &["--clipboard", "--input"], text);
    }
    // WSL
    pipe("clip.exe", &[], text)
}

fn tmux(text: &str) -> bool {
    std::env::var_os("TMUX").is_some() && pipe("tmux", &["load-buffer", "-w", "-"], text)
}

pub fn osc52(text: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(text);
    format!("\x1b]52;c;{b64}\x07")
}

/// Copy text; returns how it was done
pub fn copy(text: &str, method: Method) -> &'static str {
    let remote = std::env::var_os("SSH_TTY").is_some() || std::env::var_os("SSH_CONNECTION").is_some();
    let write_osc = || {
        let mut out = std::io::stdout();
        let _ = out.write_all(osc52(text).as_bytes());
        let _ = out.flush();
    };
    match method {
        Method::System => {
            if system(text) {
                "clipboard"
            } else {
                "nothing (no clipboard tool found)"
            }
        }
        Method::Tmux => {
            if tmux(text) {
                "tmux buffer"
            } else {
                "nothing (not in tmux)"
            }
        }
        Method::Osc52 => {
            write_osc();
            "terminal (OSC 52)"
        }
        Method::Auto => {
            let in_tmux = tmux(text);
            if !remote && system(text) {
                return "clipboard";
            }
            if in_tmux {
                return "tmux buffer and clipboard";
            }
            write_osc();
            "terminal (OSC 52)"
        }
    }
}
