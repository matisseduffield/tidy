//! Colours and fonts, the same in every app.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke};

pub const WIDTH: f32 = 304.0;
pub const CORNER: u8 = 14;
/// Room around the popup for its shadow. The window is this much bigger on every side.
pub const ROOM: f32 = 28.0;

pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x18, 0x1A);
pub const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xF7);
pub const QUIET: Color32 = Color32::from_rgb(0x9C, 0xA1, 0xA6);
pub const BLUE: Color32 = Color32::from_rgb(0x3F, 0x82, 0xEE);
pub const GREEN: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x4D);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x60, 0x78);

pub const SHADOW: Shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(110) };

pub fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The popup itself: its shadow, its dark sheet and a hairline around it.
pub fn sheet(painter: &egui::Painter, rect: egui::Rect) {
    let corner = CornerRadius::same(CORNER);
    painter.add(SHADOW.as_shape(rect, corner));
    painter.rect(rect, corner, PANEL, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
}

pub fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes, families) in [
        ("inter", include_bytes!("../Inter-Medium.otf").as_slice(), &[FontFamily::Proportional, FontFamily::Monospace][..]),
        ("inter-bold", include_bytes!("../Inter-SemiBold.otf").as_slice(), &[FontFamily::Name("bold".into())]),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        for family in families {
            fonts.families.insert(family.clone(), vec![name.to_owned()]);
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    // Ctrl and plus would make everything bigger until the next start.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.panel_fill = Color32::TRANSPARENT;
    });
}
