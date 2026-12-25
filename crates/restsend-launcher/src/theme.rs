//! Compact palette/theme shared by the launcher UI.

use cpui::{Color, Theme};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub paper: Color,
    pub line: Color,
    pub ink: Color,
    pub ink2: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_strong: Color,
    pub accent_soft: Color,
    pub on_accent: Color,
    pub amber: Color,
    pub amber_soft: Color,
    pub danger: Color,
    pub rail: Color,
    pub rail2: Color,
    pub rail_ink: Color,
    pub is_dark: bool,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: Color::hex(0x0d1714),
            surface: Color::hex(0x121c18),
            surface2: Color::hex(0x18231f),
            surface3: Color::hex(0x202d28),
            paper: Color::hex(0x1a2722),
            line: Color::hex(0x24332d),
            ink: Color::hex(0xeef4f0),
            ink2: Color::hex(0xc5d2cc),
            muted: Color::hex(0x93a29b),
            faint: Color::hex(0x6e7e77),
            accent: Color::hex(0x4fb497),
            accent_strong: Color::hex(0x76ccb2),
            accent_soft: Color::hex(0x17342c),
            on_accent: Color::hex(0x0a1c16),
            amber: Color::hex(0xe2b15a),
            amber_soft: Color::hex(0x2c2415),
            danger: Color::hex(0xe58b78),
            rail: Color::hex(0x0c211c),
            rail2: Color::hex(0x081713),
            rail_ink: Color::hex(0xe9f1ed),
            is_dark: true,
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color::hex(0xf2f0ea),
            surface: Color::hex(0xfbfaf7),
            surface2: Color::hex(0xf3f1ec),
            surface3: Color::hex(0xeae7e0),
            paper: Color::hex(0xffffff),
            line: Color::hex(0xe9e5dd),
            ink: Color::hex(0x16251f),
            ink2: Color::hex(0x3d4c46),
            muted: Color::hex(0x7a867f),
            faint: Color::hex(0x9aa39e),
            accent: Color::hex(0x1d7a63),
            accent_strong: Color::hex(0x135b49),
            accent_soft: Color::hex(0xe2f0ea),
            on_accent: Color::hex(0xf7fcf9),
            amber: Color::hex(0xa86e16),
            amber_soft: Color::hex(0xfbf3e2),
            danger: Color::hex(0xad4d3c),
            rail: Color::hex(0x143a31),
            rail2: Color::hex(0x0e2a23),
            rail_ink: Color::hex(0xeef6f2),
            is_dark: false,
        }
    }

    pub fn of(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

pub fn cpui_theme(dark: bool) -> Theme {
    let p = Palette::of(dark);
    let base = if dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let mut t = base.with_font_size(13.0);
    t.background = p.bg;
    t.foreground = p.ink;
    t.surface = p.paper;
    t.muted = p.surface2;
    t.muted_foreground = p.muted;
    t.border = p.line;
    t.border_strong = p.line;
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
    t.warning_foreground = p.rail;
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
