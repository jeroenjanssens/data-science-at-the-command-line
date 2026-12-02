//! Key bindings: Vim-style sequences (`g g`, `z a`, `<leader> e`), counts,
//! and overrides from the configuration.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

macro_rules! actions {
    ($($variant:ident => $name:literal, $help:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Action { $($variant),* }
        impl Action {
            pub fn help(self) -> &'static str {
                match self { $(Action::$variant => $help),* }
            }
            pub fn from_name(s: &str) -> Option<Action> {
                match s { $($name => Some(Action::$variant),)* _ => None }
            }
        }
    };
}

actions! {
    Down => "down", "Down a line";
    Up => "up", "Up a line";
    HalfDown => "half-down", "Down half a screen";
    HalfUp => "half-up", "Up half a screen";
    PageDown => "page-down", "Down a screen";
    PageUp => "page-up", "Up a screen";
    ScrollDown => "scroll-down", "Scroll the text down a line";
    ScrollUp => "scroll-up", "Scroll the text up a line";
    Top => "top", "Go to the top (with a count: line N)";
    Bottom => "bottom", "Go to the bottom";
    ScreenTop => "screen-top", "Cursor to the top of the screen";
    ScreenMiddle => "screen-middle", "Cursor to the middle of the screen";
    ScreenBottom => "screen-bottom", "Cursor to the bottom of the screen";
    Center => "center", "Center the cursor line";
    CursorTop => "cursor-top", "Scroll the cursor line to the top";
    CursorBottom => "cursor-bottom", "Scroll the cursor line to the bottom";
    Percent => "percent", "Go to N% of the page";
    NextPara => "next-para", "Next paragraph";
    PrevPara => "prev-para", "Previous paragraph";
    NextSection => "next-section", "Next section";
    PrevSection => "prev-section", "Previous section";
    NextBlock => "next-block", "Next code block";
    PrevBlock => "prev-block", "Previous code block";
    NextFigure => "next-figure", "Next figure or table";
    PrevFigure => "prev-figure", "Previous figure or table";
    NextChapter => "next-chapter", "Next chapter";
    PrevChapter => "prev-chapter", "Previous chapter";
    ScrollLeft => "scroll-left", "Scroll code and tables left";
    ScrollRight => "scroll-right", "Scroll code and tables right";
    Search => "search", "Search this page";
    SearchNext => "search-next", "Next match";
    SearchPrev => "search-prev", "Previous match";
    SearchWord => "search-word", "Search the word under the cursor";
    Find => "find", "Search the whole book";
    Chapters => "chapters", "Pick a chapter";
    OpenBook => "open-book", "Open another book (a list, a URL, or a path)";
    LinkHints => "link-hints", "Open a link (with labels)";
    CopyUrlHints => "copy-url-hints", "Copy a link's URL (with labels)";
    CopyHints => "copy-hints", "Copy a block's commands (with labels)";
    YankCommands => "yank-commands", "Copy the commands of the block at the cursor";
    YankOutput => "yank-output", "Copy the output of the block at the cursor";
    YankBlock => "yank-block", "Copy the block at the cursor as it looks";
    YankLine => "yank-line", "Copy the cursor line";
    Send => "send", "Send commands to the terminal";
    SendRun => "send-run", "Send commands and run them";
    Open => "open", "Follow the link / open the figure / toggle the fold at the cursor";
    Peek => "peek", "Show the footnote or reference at the cursor";
    NextLink => "next-link", "Select the next link";
    PrevLink => "prev-link", "Select the previous link";
    FoldToggle => "fold-toggle", "Fold or unfold";
    FoldOpen => "fold-open", "Unfold";
    FoldClose => "fold-close", "Fold";
    FoldAll => "fold-all", "Fold all sections";
    UnfoldAll => "unfold-all", "Unfold everything";
    Back => "back", "Go back (jump list)";
    Forward => "forward", "Go forward (jump list)";
    SetMark => "set-mark", "Set a mark (m + letter)";
    GotoMark => "goto-mark", "Go to a mark (' + letter)";
    Bookmark => "bookmark", "Bookmark this place";
    Bookmarks => "bookmarks", "List bookmarks";
    Visual => "visual", "Select lines (y copies)";
    Command => "command", "Command line";
    Help => "help", "Show the keys";
    Quit => "quit", "Quit";
    ToggleSidebar => "toggle-sidebar", "Show or hide the outline";
    FocusSidebar => "focus-sidebar", "Move to the outline";
    ToggleTerminal => "toggle-terminal", "Show or hide the terminal";
    FocusTerminal => "focus-terminal", "Move to the terminal";
    ToggleColors => "toggle-colors", "Terminal or book colors";
    ToggleDark => "toggle-dark", "Light or dark";
    ToggleMouse => "toggle-mouse", "Mouse on or off";
    ToggleImages => "toggle-images", "Images on or off";
    ToggleCodeStyle => "toggle-code-style", "Code blocks with a background or a border";
    ChooseTarget => "choose-target", "Choose where commands are sent";
    OpenWeb => "open-web", "Open this section in the browser";
    WiderText => "wider", "Wider text";
    NarrowerText => "narrower", "Narrower text";
}

pub fn key_token(k: &KeyEvent) -> String {
    let mut mods = String::new();
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    if ctrl {
        mods.push_str("ctrl-");
    }
    if alt {
        mods.push_str("alt-");
    }
    let base = match k.code {
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => {
            if ctrl {
                c.to_ascii_lowercase().to_string()
            } else {
                c.to_string()
            }
        }
        KeyCode::Enter => "enter".into(),
        KeyCode::Esc => "esc".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => "backtab".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::F(n) => format!("f{n}"),
        _ => "?unknown".into(),
    };
    format!("{mods}{base}")
}

pub struct Keymap {
    pub map: HashMap<String, Action>,
}

const VIM: &[(&str, Action)] = &[
    ("j", Action::Down),
    ("down", Action::Down),
    ("k", Action::Up),
    ("up", Action::Up),
    ("ctrl-d", Action::HalfDown),
    ("ctrl-u", Action::HalfUp),
    ("ctrl-f", Action::PageDown),
    ("pagedown", Action::PageDown),
    ("ctrl-b", Action::PageUp),
    ("pageup", Action::PageUp),
    ("ctrl-e", Action::ScrollDown),
    ("ctrl-y", Action::ScrollUp),
    ("g g", Action::Top),
    ("home", Action::Top),
    ("G", Action::Bottom),
    ("end", Action::Bottom),
    ("H", Action::ScreenTop),
    ("M", Action::ScreenMiddle),
    ("L", Action::ScreenBottom),
    ("z z", Action::Center),
    ("z t", Action::CursorTop),
    ("z b", Action::CursorBottom),
    ("%", Action::Percent),
    ("}", Action::NextPara),
    ("{", Action::PrevPara),
    ("] ]", Action::NextSection),
    ("[ [", Action::PrevSection),
    ("] c", Action::NextBlock),
    ("[ c", Action::PrevBlock),
    ("] f", Action::NextFigure),
    ("[ f", Action::PrevFigure),
    ("g t", Action::NextChapter),
    ("g T", Action::PrevChapter),
    (">", Action::NextChapter),
    ("<", Action::PrevChapter),
    ("z h", Action::ScrollLeft),
    ("z l", Action::ScrollRight),
    ("left", Action::ScrollLeft),
    ("right", Action::ScrollRight),
    ("/", Action::Search),
    ("n", Action::SearchNext),
    ("N", Action::SearchPrev),
    ("*", Action::SearchWord),
    ("<leader> /", Action::Find),
    ("ctrl-p", Action::Find),
    ("<leader> <leader>", Action::Chapters),
    ("<leader> o", Action::OpenBook),
    ("f", Action::LinkHints),
    ("F", Action::CopyUrlHints),
    ("Y", Action::CopyHints),
    ("y c", Action::YankCommands),
    ("y o", Action::YankOutput),
    ("y b", Action::YankBlock),
    ("y t", Action::YankBlock),
    ("y y", Action::YankLine),
    ("s", Action::Send),
    ("S", Action::SendRun),
    ("enter", Action::Open),
    ("K", Action::Peek),
    ("tab", Action::NextLink),
    ("backtab", Action::PrevLink),
    ("z a", Action::FoldToggle),
    ("z o", Action::FoldOpen),
    ("z c", Action::FoldClose),
    ("z M", Action::FoldAll),
    ("z R", Action::UnfoldAll),
    ("ctrl-o", Action::Back),
    ("backspace", Action::Back),
    ("alt-left", Action::Back),
    ("ctrl-i", Action::Forward),
    ("alt-right", Action::Forward),
    ("m", Action::SetMark),
    ("'", Action::GotoMark),
    ("`", Action::GotoMark),
    ("B", Action::Bookmark),
    ("<leader> b", Action::Bookmarks),
    ("V", Action::Visual),
    ("v", Action::Visual),
    (":", Action::Command),
    ("?", Action::Help),
    ("f1", Action::Help),
    ("q", Action::Quit),
    ("<leader> e", Action::ToggleSidebar),
    ("ctrl-w h", Action::FocusSidebar),
    ("ctrl-w left", Action::FocusSidebar),
    ("<leader> t", Action::ToggleTerminal),
    ("ctrl-w j", Action::FocusTerminal),
    ("ctrl-w l", Action::FocusTerminal),
    ("ctrl-w w", Action::FocusTerminal),
    ("ctrl-w ctrl-w", Action::FocusTerminal),
    ("ctrl-w down", Action::FocusTerminal),
    ("ctrl-w right", Action::FocusTerminal),
    ("<leader> c", Action::ToggleColors),
    ("<leader> l", Action::ToggleDark),
    ("<leader> m", Action::ToggleMouse),
    ("<leader> i", Action::ToggleImages),
    ("<leader> k", Action::ToggleCodeStyle),
    ("<leader> s", Action::ChooseTarget),
    ("g x", Action::OpenWeb),
    ("<leader> +", Action::WiderText),
    ("<leader> =", Action::WiderText),
    ("<leader> -", Action::NarrowerText),
];

const LESS: &[(&str, Action)] = &[
    ("space", Action::PageDown),
    ("b", Action::PageUp),
    ("d", Action::HalfDown),
    ("u", Action::HalfUp),
    ("g", Action::Top),
    ("e", Action::Down),
    ("y", Action::Up),
    ("h", Action::Help),
];

pub enum Lookup {
    Action(Action),
    Pending,
    None,
}

impl Keymap {
    pub fn new(preset: &str, extra: &HashMap<String, String>) -> (Keymap, Vec<String>) {
        let leader = if preset == "less" { "," } else { "space" };
        let mut map = HashMap::new();
        for (k, a) in VIM {
            map.insert(k.replace("<leader>", leader), *a);
        }
        if preset == "less" {
            map.retain(|k, _| !k.starts_with("g ") && !k.starts_with("y "));
            for (k, a) in LESS {
                map.insert(k.to_string(), *a);
            }
        }
        let mut errors = Vec::new();
        for (k, a) in extra {
            match Action::from_name(a) {
                Some(a) => {
                    map.insert(k.replace("<leader>", leader), a);
                }
                None => errors.push(format!("unknown action {a:?} for key {k:?}")),
            }
        }
        (Keymap { map }, errors)
    }

    pub fn lookup(&self, seq: &[String]) -> Lookup {
        let s = seq.join(" ");
        if let Some(a) = self.map.get(&s) {
            return Lookup::Action(*a);
        }
        let prefix = format!("{s} ");
        if self.map.keys().any(|k| k.starts_with(&prefix)) {
            return Lookup::Pending;
        }
        Lookup::None
    }

    /// Keys for an action, for the help screen
    pub fn keys_for(&self, a: Action) -> Vec<String> {
        let mut ks: Vec<String> = self.map.iter().filter(|(_, v)| **v == a).map(|(k, _)| pretty(k)).collect();
        ks.sort_by_key(|k| (k.len(), k.clone()));
        ks
    }
}

fn pretty(k: &str) -> String {
    let toks: Vec<String> = k
        .split(' ')
        .map(|t| {
            let (mods, base) = if let Some(b) = t.strip_prefix("ctrl-") {
                ("Ctrl-", b)
            } else if let Some(b) = t.strip_prefix("alt-") {
                ("Alt-", b)
            } else {
                ("", t)
            };
            let base = match base {
                "space" => "Space".to_string(),
                "enter" => "Enter".to_string(),
                "esc" => "Esc".to_string(),
                "tab" => "Tab".to_string(),
                "backtab" => "Shift-Tab".to_string(),
                "backspace" => "Backspace".to_string(),
                "pagedown" => "PageDown".to_string(),
                "pageup" => "PageUp".to_string(),
                "home" => "Home".to_string(),
                "end" => "End".to_string(),
                "up" => "↑".to_string(),
                "down" => "↓".to_string(),
                "left" => "←".to_string(),
                "right" => "→".to_string(),
                b if b.starts_with('f') && b.len() > 1 && b[1..].chars().all(|c| c.is_ascii_digit()) => {
                    b.to_uppercase()
                }
                b => b.to_string(),
            };
            format!("{mods}{base}")
        })
        .collect();
    if toks.iter().all(|t| t.chars().count() == 1) {
        toks.concat()
    } else {
        toks.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty("g g"), "gg");
        assert_eq!(pretty("ctrl-w w"), "Ctrl-w w");
        assert_eq!(pretty("space e"), "Space e");
        assert_eq!(pretty("ctrl-d"), "Ctrl-d");
    }

    #[test]
    fn sequences() {
        let (km, errs) = Keymap::new("vim", &HashMap::new());
        assert!(errs.is_empty());
        assert!(matches!(km.lookup(&["g".into()]), Lookup::Pending));
        assert!(matches!(km.lookup(&["g".into(), "g".into()]), Lookup::Action(Action::Top)));
        assert!(matches!(km.lookup(&["]".into(), "c".into()]), Lookup::Action(Action::NextBlock)));
        assert!(matches!(km.lookup(&["space".into(), "e".into()]), Lookup::Action(Action::ToggleSidebar)));
    }
}
