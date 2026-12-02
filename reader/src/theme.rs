//! Color modes: the terminal's own palette (default), or the book's palette
//! in light or dark mode. Layout stores semantic roles; the theme turns them
//! into terminal styles at draw time, so switching modes is instant.

use ratatui::style::{Color as TColor, Modifier, Style as TStyle};
use serde::{Deserialize, Serialize};

use crate::model::{Color, Palette, Style};
use crate::quarto::xterm_rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Terminal,
    Book,
}

/// What a piece of text is, for picking its color
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Text,
    Heading(u8),
    HeadingRule(u8),
    Quote,
    /// The bar and title of a callout; the kind is an index (see `callout_kind`)
    CalloutBar(u8),
    CalloutTitle(u8),
    Prompt,
    Marker,
    /// Background of code and terminal blocks
    CodeBg,
    Caption,
    Dim,
    Rule,
    TableBorder,
    TableHeader,
    ListMarker,
    Placeholder,
    Button,
    Math,
}

pub fn callout_kind(kind: &str) -> u8 {
    match kind {
        "note" => 0,
        "tip" => 1,
        "warning" => 2,
        "important" => 3,
        "caution" => 4,
        _ => 5,
    }
}

pub const FRAPPE: Palette = Palette {
    colors: [
        (0x51, 0x57, 0x6d),
        (0xe7, 0x82, 0x84),
        (0xa6, 0xd1, 0x89),
        (0xe5, 0xc8, 0x90),
        (0x8c, 0xaa, 0xee),
        (0xf4, 0xb8, 0xe4),
        (0x81, 0xc8, 0xbe),
        (0xb5, 0xbf, 0xe2),
        (0x62, 0x68, 0x80),
        (0xe7, 0x82, 0x84),
        (0xa6, 0xd1, 0x89),
        (0xe5, 0xc8, 0x90),
        (0x8c, 0xaa, 0xee),
        (0xf4, 0xb8, 0xe4),
        (0x81, 0xc8, 0xbe),
        (0xa5, 0xad, 0xce),
    ],
    fg: (0xc6, 0xd0, 0xf5),
    bg: (0x30, 0x34, 0x46),
};

pub const LATTE: Palette = Palette {
    colors: [
        (0x5c, 0x5f, 0x77),
        (0xd2, 0x0f, 0x39),
        (0x40, 0xa0, 0x2b),
        (0xdf, 0x8e, 0x1d),
        (0x1e, 0x66, 0xf5),
        (0xea, 0x76, 0xcb),
        (0x17, 0x92, 0x99),
        (0xac, 0xb0, 0xbe),
        (0x6c, 0x6f, 0x85),
        (0xd2, 0x0f, 0x39),
        (0x40, 0xa0, 0x2b),
        (0xdf, 0x8e, 0x1d),
        (0x1e, 0x66, 0xf5),
        (0xea, 0x76, 0xcb),
        (0x17, 0x92, 0x99),
        (0xbc, 0xc0, 0xcc),
    ],
    fg: (0x4c, 0x4f, 0x69),
    bg: (0xef, 0xf1, 0xf5),
};

#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: ColorMode,
    /// Light or dark: picks the book palette, and the tints in terminal mode
    pub dark: bool,
    pub truecolor: bool,
    pub light_palette: Palette,
    pub dark_palette: Palette,
    /// Code blocks with a rounded border instead of a background
    pub code_border: bool,
}

fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Nearest xterm-256 color, for terminals without truecolor
pub fn nearest_256((r, g, b): (u8, u8, u8)) -> u8 {
    let mut best = 16u8;
    let mut dist = u32::MAX;
    for i in 16..=255u8 {
        let (cr, cg, cb) = xterm_rgb(i);
        let d = (cr as i32 - r as i32).pow(2) as u32
            + (cg as i32 - g as i32).pow(2) as u32
            + (cb as i32 - b as i32).pow(2) as u32;
        if d < dist {
            dist = d;
            best = i;
        }
    }
    best
}

impl Theme {
    pub fn new(mode: ColorMode, dark: bool, truecolor: bool, palettes: &[Palette]) -> Self {
        let light_palette = palettes.iter().find(|p| !p.is_dark()).copied().unwrap_or(LATTE);
        let dark_palette = palettes.iter().find(|p| p.is_dark()).copied().unwrap_or(FRAPPE);
        Theme { mode, dark, truecolor, light_palette, dark_palette, code_border: false }
    }

    /// The book's own palettes (or the defaults)
    pub fn set_palettes(&mut self, palettes: &[Palette]) {
        self.light_palette = palettes.iter().find(|p| !p.is_dark()).copied().unwrap_or(LATTE);
        self.dark_palette = palettes.iter().find(|p| p.is_dark()).copied().unwrap_or(FRAPPE);
    }

    pub fn palette(&self) -> &Palette {
        if self.dark {
            &self.dark_palette
        } else {
            &self.light_palette
        }
    }

    fn rgb(&self, c: (u8, u8, u8)) -> TColor {
        if self.truecolor {
            TColor::Rgb(c.0, c.1, c.2)
        } else {
            TColor::Indexed(nearest_256(c))
        }
    }

    fn ansi(&self, n: u8) -> TColor {
        match self.mode {
            ColorMode::Terminal => TColor::Indexed(n),
            ColorMode::Book => self.rgb(self.palette().colors[n as usize % 16]),
        }
    }

    fn model_color(&self, c: Color) -> TColor {
        match c {
            Color::Ansi(n) => self.ansi(n),
            Color::Indexed(i) if i < 16 => self.ansi(i),
            Color::Indexed(i) => match self.mode {
                ColorMode::Terminal => TColor::Indexed(i),
                ColorMode::Book => self.rgb(xterm_rgb(i)),
            },
            Color::Rgb(r, g, b) => self.rgb((r, g, b)),
            Color::TermFg => self.fg(),
            Color::TermBg => self.bg(),
        }
    }

    pub fn fg(&self) -> TColor {
        match self.mode {
            ColorMode::Terminal => TColor::Reset,
            ColorMode::Book => self.rgb(self.palette().fg),
        }
    }

    pub fn bg(&self) -> TColor {
        match self.mode {
            ColorMode::Terminal => TColor::Reset,
            ColorMode::Book => self.rgb(self.palette().bg),
        }
    }

    /// The style for the whole window
    pub fn base(&self) -> TStyle {
        TStyle::default().fg(self.fg()).bg(self.bg())
    }

    /// A subtle background: code blocks, the cursor line, the status line
    pub fn tint(&self, amount: f32) -> TColor {
        match self.mode {
            ColorMode::Terminal => {
                // Grays from the 256-color ramp
                let steps = (amount * 24.0).round() as u8;
                if self.dark {
                    TColor::Indexed(234u8.saturating_add(steps))
                } else {
                    TColor::Indexed(255u8.saturating_sub(1 + steps).max(232))
                }
            }
            ColorMode::Book => {
                let p = self.palette();
                self.rgb(blend(p.bg, p.fg, amount))
            }
        }
    }

    pub fn accent(&self) -> TColor {
        self.ansi(4)
    }

    pub fn link_color(&self) -> TColor {
        match self.mode {
            ColorMode::Terminal => TColor::Indexed(if self.dark { 12 } else { 4 }),
            ColorMode::Book => self.ansi(4),
        }
    }

    pub fn callout_color(&self, kind: u8) -> TColor {
        match kind {
            0 => self.ansi(4),
            1 => self.ansi(2),
            2 => self.ansi(3),
            3 => self.ansi(1),
            4 => self.ansi(5),
            _ => self.ansi(8),
        }
    }

    pub fn dim(&self) -> TStyle {
        match self.mode {
            ColorMode::Terminal => TStyle::default().add_modifier(Modifier::DIM),
            ColorMode::Book => TStyle::default().fg(self.rgb(blend(self.palette().fg, self.palette().bg, 0.45))),
        }
    }

    pub fn code_bg(&self) -> TColor {
        self.tint(0.06)
    }

    pub fn cursor_bg(&self) -> TColor {
        self.tint(0.10)
    }

    pub fn selection(&self) -> TStyle {
        match self.mode {
            ColorMode::Terminal => TStyle::default().add_modifier(Modifier::REVERSED),
            ColorMode::Book => {
                let p = self.palette();
                TStyle::default().bg(self.rgb(blend(p.bg, p.colors[4], 0.35)))
            }
        }
    }

    pub fn search_hit(&self) -> TStyle {
        TStyle::default().bg(self.ansi(3)).fg(match self.mode {
            ColorMode::Terminal => TColor::Black,
            ColorMode::Book => self.rgb(self.palette().bg),
        })
    }

    pub fn hint_label(&self) -> TStyle {
        TStyle::default()
            .bg(self.ansi(3))
            .fg(match self.mode {
                ColorMode::Terminal => TColor::Black,
                ColorMode::Book => self.rgb(self.dark_palette.bg),
            })
            .add_modifier(Modifier::BOLD)
    }

    pub fn status(&self) -> TStyle {
        TStyle::default().bg(self.tint(0.14)).fg(self.fg())
    }

    pub fn border(&self) -> TStyle {
        self.dim()
    }

    /// Resolve a piece of text
    pub fn style(&self, role: Role, s: &Style, link: bool) -> TStyle {
        let mut t = TStyle::default();
        match role {
            Role::Text => {}
            Role::Heading(l) => {
                t = t.add_modifier(Modifier::BOLD);
                if l <= 2 {
                    t = t.fg(self.accent());
                }
                if l >= 4 {
                    t = t.add_modifier(Modifier::ITALIC);
                }
            }
            Role::HeadingRule(_) => t = t.fg(self.accent()),
            Role::Quote => t = t.patch(self.dim()).add_modifier(Modifier::ITALIC),
            Role::CalloutBar(k) => t = t.fg(self.callout_color(k)),
            Role::CalloutTitle(k) => t = t.fg(self.callout_color(k)).add_modifier(Modifier::BOLD),
            Role::Prompt => t = t.patch(self.dim()),
            Role::Marker => t = t.fg(self.ansi(3)).add_modifier(Modifier::BOLD),
            Role::CodeBg => t = t.bg(self.code_bg()),
            Role::Caption => t = t.add_modifier(Modifier::ITALIC),
            Role::Dim | Role::Rule | Role::TableBorder | Role::Placeholder => t = t.patch(self.dim()),
            Role::TableHeader => t = t.add_modifier(Modifier::BOLD),
            Role::ListMarker => t = t.fg(self.accent()),
            Role::Button => t = t.patch(self.dim()),
            Role::Math => t = t.fg(self.ansi(5)),
        }
        if let Some(fg) = s.fg {
            t = t.fg(self.model_color(fg));
        }
        if let Some(bg) = s.bg {
            t = t.bg(self.model_color(bg));
        }
        // Reverse video in terminal mode: let the terminal do it
        if self.mode == ColorMode::Terminal && s.fg == Some(Color::TermBg) && s.bg == Some(Color::TermFg) {
            t.fg = None;
            t.bg = None;
            t = t.add_modifier(Modifier::REVERSED);
        }
        if s.bold {
            t = t.add_modifier(Modifier::BOLD);
        }
        if s.italic {
            t = t.add_modifier(Modifier::ITALIC);
        }
        if s.underline {
            t = t.add_modifier(Modifier::UNDERLINED);
        }
        if s.strike {
            t = t.add_modifier(Modifier::CROSSED_OUT);
        }
        if s.dim {
            t = t.patch(self.dim());
        }
        if s.code {
            t = t.fg(self.ansi(if self.mode == ColorMode::Terminal { 6 } else { 5 }));
        }
        if s.math {
            t = t.fg(self.ansi(5));
        }
        if s.note {
            t = t.fg(self.link_color());
        }
        if link && !s.note {
            t = t.fg(self.link_color()).add_modifier(Modifier::UNDERLINED);
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest() {
        assert_eq!(nearest_256((0x5f, 0x87, 0xaf)), 67);
        assert_eq!(nearest_256((255, 255, 255)), 231);
    }
}
