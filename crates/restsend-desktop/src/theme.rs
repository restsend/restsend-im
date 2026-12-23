//! Palette and CPUI theme matching `desktop/ui-concept.html`.

use cpui::{Color, Gradient, Theme};

use crate::model::{Hue, ThemeMode};

#[derive(Clone, Copy)]
pub struct Palette {
    pub chat_bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub paper: Color,
    pub line: Color,
    pub line_strong: Color,
    pub ink: Color,
    pub ink2: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_strong: Color,
    pub accent_soft: Color,
    pub accent_soft2: Color,
    pub mine: Color,
    pub mine_line: Color,
    pub on_accent: Color,
    pub agent: Color,
    pub agent_ink: Color,
    pub agent_soft: Color,
    pub agent_line: Color,
    pub agent_wash: Color,
    pub amber: Color,
    pub amber_ink: Color,
    pub amber_soft: Color,
    pub amber_line: Color,
    pub amber_wash: Color,
    pub danger: Color,
    pub rail: Color,
    pub rail2: Color,
    pub rail_ink: Color,
    pub wave: Color,
    pub dot: Color,
    pub quote_bg: Color,
    pub shadow: Color,
    pub is_dark: bool,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            chat_bg: Color::hex(0xf2f0ea),
            surface: Color::hex(0xfbfaf7),
            surface2: Color::hex(0xf3f1ec),
            surface3: Color::hex(0xeae7e0),
            paper: Color::hex(0xffffff),
            line: Color::hex(0xe9e5dd),
            line_strong: Color::hex(0xd7d1c6),
            ink: Color::hex(0x16251f),
            ink2: Color::hex(0x3d4c46),
            muted: Color::hex(0x7a867f),
            faint: Color::hex(0x9aa39e),
            accent: Color::hex(0x1d7a63),
            accent_strong: Color::hex(0x135b49),
            accent_soft: Color::hex(0xe2f0ea),
            accent_soft2: Color::hex(0xd5ebe2),
            mine: Color::hex(0xd8ede4),
            mine_line: Color::hex(0xc5e2d6),
            on_accent: Color::hex(0xf7fcf9),
            agent: Color::hex(0x6756c4),
            agent_ink: Color::hex(0x5644ae),
            agent_soft: Color::hex(0xf0edfb),
            agent_line: Color::hex(0xddd6f5),
            agent_wash: Color::hex(0xf9f7fe),
            amber: Color::hex(0xa86e16),
            amber_ink: Color::hex(0x85550f),
            amber_soft: Color::hex(0xfbf3e2),
            amber_line: Color::hex(0xf0dfbd),
            amber_wash: Color::hex(0xfdfaf2),
            danger: Color::hex(0xad4d3c),
            rail: Color::hex(0x143a31),
            rail2: Color::hex(0x0e2a23),
            rail_ink: Color::hex(0xeef6f2),
            wave: Color::hex(0xcdd9d3),
            dot: Color::hex(0x1d433a).alpha(0.06),
            quote_bg: Color::hex(0x1d7a63).alpha(0.075),
            shadow: Color::hex(0x142821).alpha(0.08),
            is_dark: false,
        }
    }

    pub fn dark() -> Self {
        Self {
            chat_bg: Color::hex(0x0d1714),
            surface: Color::hex(0x121c18),
            surface2: Color::hex(0x18231f),
            surface3: Color::hex(0x202d28),
            paper: Color::hex(0x1a2722),
            line: Color::hex(0x24332d),
            line_strong: Color::hex(0x33463e),
            ink: Color::hex(0xeef4f0),
            ink2: Color::hex(0xc5d2cc),
            muted: Color::hex(0x93a29b),
            faint: Color::hex(0x6e7e77),
            accent: Color::hex(0x4fb497),
            accent_strong: Color::hex(0x76ccb2),
            accent_soft: Color::hex(0x17342c),
            accent_soft2: Color::hex(0x1c3e34),
            mine: Color::hex(0x1a3b31),
            mine_line: Color::hex(0x254e42),
            on_accent: Color::hex(0x0a1c16),
            agent: Color::hex(0xa696f0),
            agent_ink: Color::hex(0xbcaff7),
            agent_soft: Color::hex(0x211d36),
            agent_line: Color::hex(0x372f59),
            agent_wash: Color::hex(0x171b27),
            amber: Color::hex(0xe2b15a),
            amber_ink: Color::hex(0xe7bd76),
            amber_soft: Color::hex(0x2c2415),
            amber_line: Color::hex(0x4a3b20),
            amber_wash: Color::hex(0x201b11),
            danger: Color::hex(0xe58b78),
            rail: Color::hex(0x0c211c),
            rail2: Color::hex(0x081713),
            rail_ink: Color::hex(0xe9f1ed),
            wave: Color::hex(0x3a4b44),
            dot: Color::hex(0xffffff).alpha(0.035),
            quote_bg: Color::hex(0xffffff).alpha(0.055),
            shadow: Color::hex(0x000000).alpha(0.35),
            is_dark: true,
        }
    }

    pub fn of(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    /// Gradient start, end and text colour for avatars.
    pub fn hue(&self, hue: Hue) -> (Color, Color, Color) {
        let white = if self.is_dark {
            Color::hex(0xf4faf7)
        } else {
            Color::hex(0xfefdfb)
        };
        match hue {
            Hue::Forest => (
                Color::hex(0x2b6d5c),
                Color::hex(0x123b31),
                Color::hex(0xeef8f3),
            ),
            Hue::Clay => (
                Color::hex(0xd9926e),
                Color::hex(0xa95736),
                Color::hex(0xfff8f3),
            ),
            Hue::Ocean => (Color::hex(0x7da1d0), Color::hex(0x446e9e), white),
            Hue::Plum => (
                Color::hex(0xb681ae),
                Color::hex(0x7c4b77),
                Color::hex(0xfdf5fb),
            ),
            Hue::Sand => (
                Color::hex(0xdabd82),
                Color::hex(0xad854b),
                Color::hex(0xfffaf0),
            ),
            Hue::Mint => (
                Color::hex(0x93c2ac),
                Color::hex(0x4f8d75),
                Color::hex(0xf3fff9),
            ),
        }
    }

    pub fn agent_gradient(&self) -> (Color, Color) {
        (Color::hex(0x9382e4), Color::hex(0x5c4ab1))
    }

    pub fn rail_gradient(&self) -> Gradient {
        Gradient::linear(180.0, self.rail, self.rail2)
    }

    /// Text colour for a sender name, derived from the sender seed (same hue maths
    /// as the avatar).
    pub fn sender_color(&self, seed: &str) -> Color {
        let hue = Hue::from_seed(seed);
        let light = !self.is_dark;
        match (hue, light) {
            (Hue::Forest, true) => Color::hex(0x1d6f5b),
            (Hue::Forest, false) => Color::hex(0x78c8ae),
            (Hue::Clay, true) => Color::hex(0xa85332),
            (Hue::Clay, false) => Color::hex(0xe3a081),
            (Hue::Ocean, true) => Color::hex(0x3d6e9f),
            (Hue::Ocean, false) => Color::hex(0x9dbde6),
            (Hue::Plum, true) => Color::hex(0x86507f),
            (Hue::Plum, false) => Color::hex(0xd3a0cb),
            (Hue::Sand, true) => Color::hex(0x98702f),
            (Hue::Sand, false) => Color::hex(0xe0bf86),
            (Hue::Mint, true) => Color::hex(0x3f7d65),
            (Hue::Mint, false) => Color::hex(0x96d1b9),
        }
    }

    pub fn gradient_between(&self, a: Color, b: Color) -> Gradient {
        Gradient::linear(145.0, a, b)
    }

    /// Slightly tinted ink used for a conversation's remark name in lists.
    pub fn remark_ink(&self) -> Color {
        self.ink.mix(self.accent, 0.42)
    }
}

/// Builds the CPUI theme used by built-in controls (buttons, inputs, tooltips, toasts).
pub fn cpui_theme(mode: ThemeMode) -> Theme {
    let p = Palette::of(mode);
    let base = match mode {
        ThemeMode::Light => Theme::light(),
        ThemeMode::Dark => Theme::dark(),
    };
    let mut t = base.with_font_size(13.0);
    t.background = p.chat_bg;
    t.foreground = p.ink;
    t.surface = p.paper;
    t.muted = p.surface2;
    t.muted_foreground = p.muted;
    t.border = p.line;
    t.border_strong = p.line_strong;
    t.accent = p.accent;
    t.accent_hover = p.accent_strong;
    t.accent_active = p.accent_strong;
    t.accent_foreground = p.on_accent;
    t.ring = p.accent.alpha(0.28);
    t.selection = p.accent.alpha(0.22);
    t.danger = p.danger;
    t.danger_hover = p.danger;
    t.danger_active = p.danger;
    t.danger_foreground = p.on_accent;
    t.success = p.accent;
    t.success_foreground = p.on_accent;
    t.warning = p.amber;
    t.warning_foreground = p.amber_wash;
    t.tooltip = if p.is_dark {
        Color::hex(0xe4efe9)
    } else {
        Color::hex(0x17332c)
    };
    t.tooltip_foreground = if p.is_dark {
        Color::hex(0x11221c)
    } else {
        Color::hex(0xf4faf6)
    };
    t.radius = 10.0;
    t.radius_sm = 6.0;
    t.radius_lg = 14.0;
    t.control_height = 34.0;
    t.control_height_sm = 28.0;
    t.control_height_lg = 40.0;
    t.row_height = 36.0;
    t.spacing = 8.0;
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_follow_the_chosen_mode() {
        let light = Palette::light();
        let dark = Palette::dark();
        assert!(!light.is_dark && dark.is_dark);
        assert_ne!(light.chat_bg, dark.chat_bg);
        assert_ne!(light.ink, dark.ink);
        assert_eq!(Palette::of(ThemeMode::Light).chat_bg, light.chat_bg);
        assert_eq!(Palette::of(ThemeMode::Dark).ink, dark.ink);
        assert!(cpui_theme(ThemeMode::Dark).background == dark.chat_bg);
        assert!(cpui_theme(ThemeMode::Light).accent == light.accent);
    }

    #[test]
    fn every_hue_and_sender_has_colors() {
        for hue in [
            Hue::Forest,
            Hue::Clay,
            Hue::Ocean,
            Hue::Plum,
            Hue::Sand,
            Hue::Mint,
        ] {
            let (a, b, text) = Palette::light().hue(hue);
            assert_ne!(a, b);
            assert!(text.a > 0.9);
            let (a, b, _) = Palette::dark().hue(hue);
            assert_ne!(a, b);
        }
        for seed in ["林夏", "苏禾", "陈默", "小岚", "unknown"] {
            assert!(Palette::light().sender_color(seed).a == 1.0);
            assert!(Palette::dark().sender_color(seed).a == 1.0);
        }
    }
}
