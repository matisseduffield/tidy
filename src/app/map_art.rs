//! What's on a tile of the map that has no picture of its own: a deep colour with one large drawing, so that it's calm beside the covers.

use super::{parts::*, window::sort_look};
use eframe::egui::{self, Color32, Id, Painter, Rect, TextureFilter, TextureHandle, TextureOptions, epaint::RectShape, pos2, vec2};
use tidy::kinds::Kind;

/// What it is before there's any light on it.
const NIGHT: Color32 = Color32::from_rgb(0x12, 0x14, 0x17);

/// The drawing of a kind, in white. It's a picture so that it can be cut by the round corner of its tile.
fn drawing(ctx: &egui::Context, kind: Kind) -> TextureHandle {
    let (name, bytes): (_, &[u8]) = match kind {
        Kind::Games => ("games", include_bytes!("../../assets/map/games.png")),
        Kind::Videos => ("videos", include_bytes!("../../assets/map/videos.png")),
        Kind::Apps => ("apps", include_bytes!("../../assets/map/apps.png")),
        Kind::Windows => ("windows", include_bytes!("../../assets/map/windows.png")),
        Kind::Photos => ("photos", include_bytes!("../../assets/map/photos.png")),
        Kind::Other => ("other", include_bytes!("../../assets/map/other.png")),
    };
    let id = kept_as(name);
    ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let dots = image::load_from_memory(bytes).expect("a drawing that comes with the app").into_rgba8();
        let dots = egui::ColorImage::from_rgba_unmultiplied([dots.width() as usize, dots.height() as usize], dots.as_raw());
        // It's often shown a lot smaller than it is.
        let made = ctx.load_texture(name, dots, TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)));
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    })
}

fn kept_as(name: &str) -> Id { Id::unique(("drawing", name)) }

/// Half a megabyte each, and only seen in the window.
pub(super) fn let_go(ctx: &egui::Context) {
    ctx.data_mut(|d| ["games", "videos", "apps", "windows", "photos", "other"].into_iter().for_each(|name| d.remove::<TextureHandle>(kept_as(name))));
}

/// A deep colour that's lit from the top right.
pub(super) fn ground(painter: &Painter, rect: Rect, corner: f32, colour: Color32, strong: f32) {
    let light = light(painter.ctx());
    painter.rect_filled(rect, round(corner), NIGHT.lerp_to_gamma(colour, 0.11 * strong));
    painter.add(RectShape::filled(rect, round(corner), colour.gamma_multiply(0.34 * strong)).with_texture(light.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
}

/// A tile in the colour of its kind, with the drawing of it. `pointed` goes to 1 when it's pointed at.
pub(super) fn fill(painter: &Painter, rect: Rect, corner: f32, kind: Kind, words: bool, pointed: f32) {
    let (icon, colour) = sort_look(kind);
    ground(painter, rect, corner, colour, 1.0);
    if !words {
        let size = (rect.width().min(rect.height()) * 0.42).min(26.0);
        if size > 9.0 { draw(painter, rect.center(), icon, size, 1.6, bright(colour)) }
        return;
    }
    let size = (rect.width().min(rect.height()) * if rect.height() > rect.width() * 1.4 { 0.98 } else { 0.86 }).min(230.0) * (1.0 + 0.05 * pointed);
    // A bit of it is beyond the corner.
    let place = Rect::from_center_size(rect.right_top() + vec2(-0.40, 0.42) * size, vec2(size, size));
    let part = |at: egui::Pos2| ((at - place.min) / size).to_pos2();
    painter.add(RectShape::filled(rect, round(corner), colour.gamma_multiply(0.80 + 0.12 * pointed)).with_texture(drawing(painter.ctx(), kind).id(), Rect::from_min_max(part(rect.min), part(rect.max))));
}

/// Something on the map inside a folder: its colour, lit from the top right. `pointed` goes to 1 when it's pointed at.
pub(super) fn block(painter: &Painter, rect: Rect, corner: f32, kind: Kind, pointed: f32) {
    let colour = sort_look(kind).1;
    let name = ["block games", "block videos", "block apps", "block windows", "block photos", "block other"][kind as usize];
    let lit = made(painter.ctx(), name, [24, 24], |x, y| {
        let far = ((1.0 - x).hypot(y) / 1.25).min(1.0);
        NIGHT.lerp_to_gamma(colour, 0.70 - 0.28 * far)
    });
    painter.add(RectShape::filled(rect, round(corner), Color32::WHITE).with_texture(lit.id(), Rect::from_min_max(pos2(0.02, 0.02), pos2(0.98, 0.98))));
    if pointed > 0.0 { painter.rect_filled(rect, round(corner), colour.gamma_multiply(0.30 * pointed)); }
}
