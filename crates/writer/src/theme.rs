//! Colours, fonts and the egui style, light and dark.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Theme, Visuals, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    /// Bars and side panel.
    pub chrome: Color32,
    /// Menus, dialogs and fields.
    pub surface: Color32,
    /// Behind the pages.
    pub canvas: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub shadow: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const LIGHT: Palette = Palette {
    chrome: rgb(0xfbfbfc),
    surface: rgb(0xffffff),
    canvas: rgb(0xebecf0),
    text: rgb(0x1d1f24),
    muted: rgb(0x5d626d),
    border: rgb(0xdfe1e6),
    hover: rgb(0xedeef2),
    accent: rgb(0x3355d1),
    accent_soft: rgb(0xe3e9fc),
    on_accent: rgb(0xffffff),
    danger: rgb(0xc0362c),
    shadow: Color32::from_black_alpha(34),
};

pub const DARK: Palette = Palette {
    chrome: rgb(0x1f2024),
    surface: rgb(0x292b30),
    canvas: rgb(0x151619),
    text: rgb(0xe9eaee),
    muted: rgb(0xa2a7b2),
    border: rgb(0x383b42),
    hover: rgb(0x32343b),
    accent: rgb(0x8ea6ff),
    accent_soft: rgb(0x2d3656),
    on_accent: rgb(0x10142a),
    danger: rgb(0xff8a80),
    shadow: Color32::from_black_alpha(120),
};

pub fn palette(ctx: &egui::Context) -> Palette {
    if ctx.theme() == Theme::Dark { DARK } else { LIGHT }
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn serif() -> FontFamily {
    FontFamily::Name("serif".into())
}

/// Share of the font size.
const CARLITO_DROP: f32 = 0.11;

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let files: [(&str, &[u8]); 5] = [
        ("ui", include_bytes!("../../../assets/fonts/Carlito-Regular.ttf")),
        ("ui-bold", include_bytes!("../../../assets/fonts/Carlito-Bold.ttf")),
        ("serif", include_bytes!("../../../assets/fonts/LiberationSerif-Regular.ttf")),
        ("symbols", include_bytes!("../../../assets/fonts/DejaVuSans.ttf")),
        ("icons", lucide_icons::LUCIDE_FONT_BYTES),
    ];
    for (name, bytes) in files {
        // Carlito sits high in its line: moved down to be centred in buttons and beside check boxes.
        let y_offset_factor = if name.starts_with("ui") { CARLITO_DROP } else { 0.0 };
        let tweak = egui::FontTweak { y_offset_factor, ..Default::default() };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes).tweak(tweak)));
    }
    let families = [
        (FontFamily::Proportional, ["ui", "symbols"]),
        (FontFamily::Monospace, ["ui", "symbols"]),
        (bold(), ["ui-bold", "symbols"]),
        (serif(), ["serif", "symbols"]),
        (icons(), ["icons", "symbols"]),
    ];
    for (family, names) in families {
        fonts.families.insert(family, names.map(String::from).to_vec());
    }
    ctx.set_fonts(fonts);
}

fn visuals(p: Palette, dark: bool) -> Visuals {
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let radius = CornerRadius::same(7);
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.muted);
    v.panel_fill = p.chrome;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.hover;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow { offset: [0, 12], blur: 40, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 22, spread: 0, color: p.shadow };
    v.selection.bg_fill = p.accent.gamma_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.text_cursor.stroke = Stroke::new(1.5, p.accent);
    for (state, fill, line) in [
        (&mut v.widgets.noninteractive, p.chrome, p.border),
        (&mut v.widgets.inactive, p.surface, p.border),
        (&mut v.widgets.hovered, p.hover, p.accent.gamma_multiply(0.5)),
        (&mut v.widgets.active, p.accent_soft, p.accent),
        (&mut v.widgets.open, p.hover, p.border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    v
}

pub fn install_style(ctx: &egui::Context) {
    for (theme, p) in [(Theme::Light, LIGHT), (Theme::Dark, DARK)] {
        let mut style = egui::Style { visuals: visuals(p, theme == Theme::Dark), ..Default::default() };
        let font = |size| FontId::new(size, FontFamily::Proportional);
        style.text_styles = [
            (TextStyle::Small, font(12.5)),
            (TextStyle::Body, font(15.0)),
            (TextStyle::Button, font(15.0)),
            (TextStyle::Monospace, font(14.0)),
            (TextStyle::Heading, FontId::new(21.0, bold())),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size = vec2(36.0, 30.0);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.default_area_size = vec2(600.0, 720.0);
        style.spacing.window_margin = Margin::same(20);
        style.spacing.icon_width = 18.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.animation_time = 0.12;
        style.interaction.selectable_labels = false;
        ctx.set_style_of(theme, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for p in [LIGHT, DARK] {
            for back in [p.chrome, p.surface, p.hover, p.accent_soft] {
                assert!(contrast(p.text, back) >= 7.0);
            }
            for back in [p.chrome, p.surface] {
                assert!(contrast(p.muted, back) >= 4.5);
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5);
        }
    }
}
