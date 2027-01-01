//! What every page is made of. Everything's given its place, and nothing here knows about drives.

use super::*;
use tidy::crop::Columns;
use egui::{CornerRadius, Response, StrokeKind, epaint::RectShape, text::LayoutJob};

pub const GREEN: Color32 = Color32::from_rgb(0x34, 0xC1, 0x6B);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xC7, 0x5C);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x5E);
pub const PINK: Color32 = Color32::from_rgb(0xE8, 0x57, 0x8E);
pub const GREY: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
pub const LEAF: Color32 = Color32::from_rgb(0x34, 0xA8, 0x53);
pub const ORANGE: Color32 = Color32::from_rgb(0xF0, 0xA3, 0x2E);
pub const TEAL: Color32 = Color32::from_rgb(0x2F, 0xA7, 0xA0);
pub const VIOLET: Color32 = Color32::from_rgb(0x8B, 0x7B, 0xFF);
pub const CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x25);
pub const RAISED: Color32 = Color32::from_rgb(0x30, 0x34, 0x37);
pub const WARM: Color32 = Color32::from_rgb(0xFF, 0xB0, 0xA4);

pub fn round(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round() as u8)
}

/// One of the drawings, `size` high.
pub fn draw(painter: &Painter, at: Pos2, icon: Icon, size: f32, width: f32, ink: Color32) {
    let corner = at - Vec2::splat(size / 2.0);
    let width = width * size / 16.0;
    for line in icon.lines() {
        let points: Vec<Pos2> = line.points.iter().map(|(x, y)| corner + vec2(*x, *y) * (size / 16.0)).collect();
        if line.filled {
            // All of these bulge outwards but the star, which does from its middle.
            let middle = points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2()) / points.len() as f32;
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(middle.to_pos2(), ink);
            for point in &points {
                mesh.colored_vertex(*point, ink);
            }
            for i in 0..points.len() as u32 {
                mesh.add_triangle(0, i + 1, (i + 1) % points.len() as u32 + 1);
            }
            painter.add(mesh);
            // Softens its edge.
            paint::line(painter, &points, true, 0.6, ink);
            continue;
        }
        // A sharp turn is where one stroke ends and the next begins.
        let many = points.len();
        let sharp = |i: usize| {
            let (a, b, c) = (points[(i + many - 1) % many], points[i], points[(i + 1) % many]);
            (b - a).normalized().dot((c - b).normalized()) < 0.75
        };
        let turns: Vec<usize> = if line.closed { (0..many).filter(|i| sharp(*i)).collect() } else { (1..many.saturating_sub(1)).filter(|i| sharp(*i)).collect() };
        if turns.is_empty() {
            paint::line(painter, &points, line.closed, width, ink);
        } else if line.closed {
            for (n, from) in turns.iter().enumerate() {
                let to = turns.get(n + 1).copied().unwrap_or(turns[0] + many);
                let part: Vec<Pos2> = (*from..=to).map(|i| points[i % many]).collect();
                paint::line(painter, &part, false, width, ink);
            }
        } else {
            let mut from = 0;
            for to in turns.into_iter().chain([many - 1]) {
                paint::line(painter, &points[from..=to], false, width, ink);
                from = to;
            }
        }
    }
}

/// What the settings have before their words.
pub type Sign = Icon;

/// The one colour of every icon. Only logos have their own, and what says how something is.
pub const ICON: Color32 = QUIET;

pub fn sign(painter: &Painter, middle: Pos2, icon: Sign, size: f32, ink: Color32) {
    draw(painter, middle, icon, size * 0.92, 1.6, ink);
}

/// A drawing on a coloured tile.
pub fn badge(painter: &Painter, middle: Pos2, icon: Icon, colour: Color32, size: f32) {
    painter.rect_filled(Rect::from_center_size(middle, Vec2::splat(size)), round(size * 0.27), colour);
    draw(painter, middle, icon, size * 0.62, 1.7, Color32::WHITE);
}

pub fn layout(painter: &Painter, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(words.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(1.0));
    painter.layout_job(job)
}

/// On one line, starting at `at` and centred on its height. Gives back where it is.
pub fn write(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(at.x, motion::near(painter.ctx(), at.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// The same, ending there.
pub fn write_to(painter: &Painter, end: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), end.x - galley.size().x), motion::near(painter.ctx(), end.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

pub fn write_mid(painter: &Painter, middle: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), middle.x - galley.size().x / 2.0), motion::near(painter.ctx(), middle.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// Whether it's pointed at or has the keyboard, from 0 to 1.
pub fn near(ctx: &egui::Context, answer: &Response) -> f32 {
    motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// The highlight behind something, growing from its middle.
pub fn glow(painter: &Painter, rect: Rect, radius: f32, strong: u8, at: f32) {
    if at > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.94 + 0.06 * at, 0.84 + 0.16 * at));
        painter.rect_filled(grown, round(radius), white(strong).gamma_multiply(at));
    }
}

/// For whoever uses the keyboard.
pub fn focused(painter: &Painter, rect: Rect, radius: f32, answer: &Response) {
    if answer.has_focus() {
        painter.rect_stroke(rect, round(radius), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
}

pub fn press(ui: &egui::Ui, rect: Rect, id: Id, says: &str) -> Response {
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    answer
}

/// A small button that's only a drawing.
pub fn icon_button(ui: &egui::Ui, middle: Pos2, size: f32, icon: Icon, says: &str) -> Response {
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let answer = press(ui, rect, Id::unique(("icon button", says)), says);
    let lit = near(ui.ctx(), &answer);
    glow(ui.painter(), rect, 8.0, 20, lit);
    focused(ui.painter(), rect, 8.0, &answer);
    draw(ui.painter(), middle, icon, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
    answer
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one that's meant to be pressed.
    Main,
    Quiet,
    /// It takes something away.
    Danger,
}

/// A button with words, and maybe a drawing in front, filling `rect`.
pub fn button(ui: &egui::Ui, rect: Rect, id: Id, words: &str, icon: Option<Icon>, kind: Kind, can: bool) -> bool {
    let answer = ui.interact(rect, id, if can { Sense::click() } else { Sense::hover() });
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let ready = motion::turn(ctx, id.with("ready"), can, motion::QUICK);
    let lit = if can { near(ctx, &answer) } else { 0.0 };
    let down = motion::turn(ctx, id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let (fill, ink) = match kind {
        Kind::Main => (white(22).lerp_to_gamma(TEXT.lerp_to_gamma(Color32::from_rgb(0xD8, 0xDB, 0xDE), lit), ready), white(90).lerp_to_gamma(look::PANEL, ready)),
        Kind::Quiet => (white((26.0 + 14.0 * lit) as u8), TEXT),
        Kind::Danger => (RED.gamma_multiply(0.16 + 0.1 * lit), WARM),
    };
    let rect = rect.shrink(down);
    painter.rect_filled(rect, round(rect.height() / 2.0), fill);
    focused(painter, rect.expand(2.0), rect.height() / 2.0 + 2.0, &answer);
    let galley = layout(painter, words, bold(13.5), rect.width() - 16.0, ink);
    let before = if icon.is_some() { 22.0 } else { 0.0 };
    let start = rect.center().x - (galley.size().x + before) / 2.0;
    if let Some(icon) = icon {
        draw(painter, pos2(start + 7.5, rect.center().y), icon, 16.0, 1.8, ink);
    }
    painter.galley(pos2(motion::near(ctx, start + before), motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, ink);
    answer.clicked()
}

/// How long a button is held before it takes something away.
pub const HOLD: f32 = 0.9;

#[derive(Clone, Copy)]
struct Hold {
    /// How far it is, from 0 to 1.
    at: f32,
    /// What it was held for.
    what: u64,
    /// Whether this press can still do it. Not once it has, was let go, or slipped off.
    live: bool,
    seen: f64,
}

/// What holding is for, so that it starts over if that turns into something else on the way.
pub fn held_for(what: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut sum = DefaultHasher::new();
    what.hash(&mut sum);
    sum.finish()
}

/// A button that has to be held, with the mouse or with Space or Enter, and fills up from the middle meanwhile. Letting go or slipping
/// off takes it back. The first is true once, when it's full, and the second while it's pointed at or held.
pub fn hold(ui: &egui::Ui, rect: Rect, id: Id, words: &str, kind: Kind, what: u64, can: bool) -> (bool, bool) {
    // Without the drag, the window behind it would take a long press for being moved.
    let answer = ui.interact(rect, id, if can { Sense::click_and_drag() } else { Sense::hover() });
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let (now, mouse, pressed, key, began) = ctx.input(|i| {
        let ours = |key: &Key| matches!(key, Key::Space | Key::Enter);
        let began = i.events.iter().any(|event| matches!(event, egui::Event::Key { key, pressed: true, repeat: false, .. } if ours(key)));
        (i.time, i.pointer.primary_down(), i.pointer.primary_pressed(), i.focused && i.keys_down.iter().any(|key| ours(key)), began)
    });
    let by_mouse = mouse && answer.is_pointer_button_down_on() && answer.contains_pointer();
    let by_key = key && answer.has_focus();
    let down = can && (by_mouse || by_key);
    let fresh = Hold { at: 0.0, what, live: false, seen: now };
    // One that wasn't drawn for a moment starts over.
    let mut hold = ctx.data(|d| d.get_temp::<Hold>(id)).filter(|hold| hold.what == what && now - hold.seen < 0.5).unwrap_or(fresh);
    // However long a frame takes, it only counts for a little.
    let gone = ((now - hold.seen) as f32).clamp(0.0, 0.05);
    hold.seen = now;
    if !down {
        hold.live = false;
    } else if by_mouse && pressed || by_key && began {
        (hold.live, hold.at) = (true, 0.0);
    } else if hold.live {
        hold.at += gone / HOLD;
    }
    let done = hold.live && hold.at >= 1.0;
    hold.live &= !done;
    if !hold.live && !done {
        hold.at = if motion::calm() { 0.0 } else { (hold.at.min(1.0) - gone / 0.2).max(0.0) };
    }
    if hold.live || hold.at > 0.0 {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, hold));

    let lit = if can { near(ctx, &answer) } else { 0.0 };
    let pushed = motion::turn(ctx, id.with("down"), hold.live, 0.08);
    let rect = rect.shrink(pushed);
    let at = hold.at.clamp(0.0, 1.0);
    let (ground, fill, ink) = match kind {
        Kind::Main if can => (TEXT.lerp_to_gamma(Color32::from_rgb(0xD8, 0xDB, 0xDE), lit), GREEN, look::PANEL),
        Kind::Danger if can => (RED.gamma_multiply(0.16 + 0.1 * lit), RED, WARM),
        _ => (white(22), GREEN, white(90)),
    };
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, round(radius), ground);
    // A dot first, that gets as wide as the button.
    let wide = rect.width() * at;
    let full = Rect::from_center_size(rect.center(), vec2(wide, wide.min(rect.height())));
    painter.rect_filled(full, round(full.height() / 2.0), fill);
    focused(painter, rect.expand(2.0), radius + 2.0, &answer);
    let galley = layout(painter, words, bold(13.5), rect.width() - 16.0, ink);
    let corner = pos2(motion::near(ctx, rect.center().x - galley.size().x / 2.0), motion::near(ctx, rect.center().y - galley.size().y / 2.0));
    painter.galley(corner, galley, ink);
    if at > 0.0 && can {
        // Dark where it's full.
        let galley = layout(painter, words, bold(13.5), rect.width() - 16.0, look::PANEL);
        painter.with_clip_rect(full.intersect(painter.clip_rect())).galley(corner, galley, look::PANEL);
    }
    (done, can && (answer.hovered() || answer.has_focus() || hold.live))
}

/// How wide a button has to be for these words.
pub fn button_width(ui: &egui::Ui, words: &str, icon: bool) -> f32 {
    layout(ui.painter(), words, bold(13.5), f32::INFINITY, TEXT).size().x + if icon { 22.0 + 28.0 } else { 34.0 }
}

pub fn toggle(ui: &egui::Ui, middle: Pos2, id: Id, on: bool) {
    let at = motion::turn(ui.ctx(), id.with("on"), on, motion::QUICK);
    let track = Rect::from_center_size(middle, vec2(34.0, 20.0));
    ui.painter().rect_filled(track, round(10.0), white(38).lerp_to_gamma(BLUE, at));
    ui.painter().circle_filled(pos2(egui::lerp(track.min.x + 10.0..=track.max.x - 10.0, at), middle.y), 8.0, Color32::WHITE);
}

/// Something that's going on.
pub fn spinner(ui: &egui::Ui, middle: Pos2, size: f32, ink: Color32) {
    let radius = size * 0.4;
    paint::circle(ui.painter(), middle, radius, size * 0.12, white(34));
    let turn = if motion::calm() { 0.0 } else { (ui.input(|i| i.time) * 1.1).fract() as f32 };
    paint::line(ui.painter(), &paint::arc(middle, radius, turn, turn + 0.3), false, size * 0.12, ink);
    // Nobody sees it turn while the window is away, and opening draws it again.
    if !motion::calm() && platform::is_open() {
        ui.ctx().request_repaint_after(motion::BEAT);
    }
}

/// Fills a rounded box with a picture, cutting off what doesn't fit its shape.
pub fn cover(painter: &Painter, rect: Rect, radius: CornerRadius, picture: &TextureHandle, ink: Color32) {
    let (have, want) = (picture.resolution_vec2(), rect.size());
    let scale = (want.x / have.x).max(want.y / have.y);
    let part = want / (have * scale);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
    painter.add(RectShape::filled(rect, radius, ink).with_texture(picture.id(), uv));
}

/// A picture of a game or an app.
#[derive(Clone)]
pub struct Face {
    pub picture: TextureHandle,
    /// Only its colours, for one that shouldn't be cut because its title is in it.
    soft: Option<TextureHandle>,
    columns: Option<std::sync::Arc<Columns>>,
}

/// Those without words are three times as wide as high, and the others about twice.
fn is_plain(wide: u32, high: u32) -> bool { wide * 10 > high * 26 }

/// As big as it's ever shown. `wide` is for those without words, which are cut.
pub fn fitting(face: image::RgbaImage, wide: u32) -> image::RgbaImage {
    let most = if is_plain(face.width(), face.height()) { wide } else { 460 };
    if face.width() <= most { return face }
    let high = (most * face.height() / face.width()).max(1);
    image::imageops::resize(&face, most, high, image::imageops::FilterType::Triangle)
}

fn soft(face: &image::RgbaImage) -> Option<egui::ColorImage> {
    let (wide, high) = face.dimensions();
    // The logo of an app is a square, and is never cut either.
    (wide * 2 > high * 3 && !is_plain(wide, high)).then(|| dots(&image::imageops::resize(face, 5, 3, image::imageops::FilterType::Triangle)))
}

fn columns(face: &image::RgbaImage, app: Option<u32>) -> Option<std::sync::Arc<Columns>> {
    is_plain(face.width(), face.height()).then(|| Columns::of(face).around(app.and_then(tidy::steam::middle)).into())
}

fn dots(face: &image::RgbaImage) -> egui::ColorImage { egui::ColorImage::from_rgba_unmultiplied([face.width() as usize, face.height() as usize], face.as_raw()) }

fn load(ctx: &egui::Context, dots: egui::ColorImage) -> TextureHandle { ctx.load_texture("face", dots, egui::TextureOptions::LINEAR) }

impl Face {
    pub fn new(ctx: &egui::Context, face: &image::RgbaImage, app: Option<u32>) -> Self {
        Self { picture: load(ctx, dots(face)), soft: soft(face).map(|soft| load(ctx, soft)), columns: columns(face, app) }
    }

    /// Where its title would be too small to read. False if it has none in it, as it can be cut then.
    pub fn only_colours(&self, painter: &Painter, rect: Rect, radius: CornerRadius) -> bool {
        self.soft.as_ref().inspect(|soft| cover(painter, rect, radius, soft, Color32::from_gray(190))).is_some()
    }

    /// How much memory it takes.
    pub fn takes(&self) -> usize { self.picture.byte_size() }
}

/// The picture of a game while nobody sees it. As it's shown it takes a megabyte, and there are dozens.
pub struct Packed { bytes: Vec<u8>, soft: Option<egui::ColorImage>, columns: Option<std::sync::Arc<Columns>> }

impl Packed {
    pub fn of(face: &image::RgbaImage, app: Option<u32>) -> Option<Self> {
        let mut bytes = Vec::new();
        // At this quality nobody can tell it from what it was.
        let plain: Vec<u8> = face.pixels().flat_map(|dot| [dot.0[0], dot.0[1], dot.0[2]]).collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode(&plain, face.width(), face.height(), image::ExtendedColorType::Rgb8).ok()?;
        bytes.shrink_to_fit();
        Some(Self { bytes, soft: soft(face), columns: columns(face, app) })
    }

    pub(super) fn open(&self) -> Option<egui::ColorImage> {
        Some(dots(&image::load_from_memory(&self.bytes).ok()?.into_rgba8()))
    }

    #[cfg(test)]
    pub(super) fn weight(&self) -> usize { self.bytes.len() }

    /// Several at once: this is done in the blink before a window appears.
    pub fn show(ctx: &egui::Context, all: &[&Self]) -> Vec<Option<Face>> {
        let part = all.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get().min(8))).max(1);
        let opened: Vec<_> = std::thread::scope(|scope| {
            let going: Vec<_> = all.chunks(part).map(|some| scope.spawn(move || some.iter().map(|one| one.open()).collect::<Vec<_>>())).collect();
            going.into_iter().zip(all.chunks(part)).flat_map(|(one, some)| one.join().unwrap_or_else(|_| vec![None; some.len()])).collect()
        });
        opened.into_iter().zip(all).map(|(picture, one)| Some(Face { picture: load(ctx, picture?), soft: one.soft.clone().map(|soft| load(ctx, soft)), columns: one.columns.clone() })).collect()
    }
}

/// The picture of a game in a box of any shape. One without words fills it. One with its title in it is shown whole, on its own colours,
/// and stays clear of the `words` at the bottom. `shape` is the size of the box when it's not moving, so that it's always cut the same.
pub fn game_cover(painter: &Painter, rect: Rect, shape: Vec2, radius: CornerRadius, face: &Face, near: f32, words: f32) {
    let Some(soft) = &face.soft else {
        let have = face.picture.resolution_vec2();
        let part = |want: Vec2| want / (have * (want.x / have.x).max(want.y / have.y));
        let middle = face.columns.as_ref().map_or(0.5, |columns| columns.best(part(shape).x));
        // Rounding can make the whole width a hair more than that, and there's no middle for it then.
        let size = (part(rect.size()) / near).min(Vec2::splat(1.0));
        let middle = middle.clamp(size.x / 2.0, 1.0 - size.x / 2.0);
        painter.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(face.picture.id(), Rect::from_center_size(pos2(middle, 0.5), size)));
        return;
    };
    cover(painter, rect, radius, soft, Color32::from_gray(150));
    let have = face.picture.resolution_vec2();
    let edge = if rect.width().min(rect.height()) < 74.0 { 3.0 } else { 9.0 };
    let above = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - words)).shrink(edge);
    // On a low box there's more room beside the words.
    let beside = Rect::from_min_max(pos2(rect.center().x, rect.min.y), rect.max).shrink(edge);
    let fit = |room: Rect| have * (room.width() / have.x).min(room.height() / have.y).max(0.0);
    let (room, size) = if words > 0.0 && fit(beside).x > fit(above).x { (beside, fit(beside)) } else { (above, fit(above)) };
    // Too small to read it, and in the way of the words. Its colours are enough then.
    if words > 0.0 && size.x < 96.0 { return }
    let place = Rect::from_center_size(room.center(), size * (1.0 + (near - 1.0) * 0.5));
    cover(painter, place, round((size.y * 0.08).clamp(2.0, 7.0)), &face.picture, Color32::WHITE);
}

/// A few sparks that fly out from something that's done. `gone` goes from 0 to 1.
pub fn sparks(painter: &Painter, middle: Pos2, gone: f32) {
    const MANY: usize = 12;
    for at in 0..MANY {
        let way = Vec2::angled(at as f32 / MANY as f32 * std::f32::consts::TAU + 0.3);
        // Every other one stays closer and is smaller.
        let (far, big) = if at % 2 == 0 { (48.0, 3.8) } else { (32.0, 2.6) };
        let colour = [LEAF, AMBER, BLUE][at % 3];
        let place = middle + way * (16.0 + far * motion::ease(gone));
        painter.circle_filled(place, big * (1.0 - gone * 0.6), colour.gamma_multiply((1.0 - gone).powf(0.7)));
    }
}

/// The first letter of a name on a tile of its colour.
pub fn letter(painter: &Painter, rect: Rect, radius: f32, name: &str, colour: Color32) {
    painter.rect_filled(rect, round(radius), look::PANEL.lerp_to_gamma(colour, 0.42));
    let first = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string();
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, first, bold(rect.width() * 0.44), colour.lerp_to_gamma(Color32::WHITE, 0.62));
}

pub fn own_colour(name: &str) -> Color32 {
    const ALL: [Color32; 7] = [VIOLET, BLUE, ORANGE, LEAF, PINK, Color32::from_rgb(0x2F, 0xA8, 0xB5), Color32::from_rgb(0xE0, 0x6A, 0x3C)];
    ALL[name.bytes().map(usize::from).sum::<usize>() % ALL.len()]
}

/// Lights up the corner of a card in this colour, and lets it run out towards the other.
pub fn tint(ctx: &egui::Context, colour: Color32) -> TextureHandle {
    let id = Id::unique(("tint", colour.to_array()));
    if let Some(made) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return made;
    }
    const WIDE: usize = 96;
    const HIGH: usize = 48;
    let dots = (0..WIDE * HIGH).map(|i| {
        let (x, y) = ((i % WIDE) as f32 / (WIDE - 1) as f32 / 1.2, (i / WIDE) as f32 / (HIGH - 1) as f32 / 1.7);
        let far = x.hypot(y);
        let strong = if far < 0.62 { egui::lerp(0.80..=0.28, far / 0.62) } else { egui::lerp(0.28..=0.17, ((far - 0.62) / 0.38).min(1.0)) };
        look::PANEL.lerp_to_gamma(colour, strong)
    });
    let made = ctx.load_texture("tint", egui::ColorImage::new([WIDE, HIGH], dots.collect()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}


/// A card in one colour.
pub fn coloured(painter: &Painter, rect: Rect, radius: f32, colour: Color32) {
    let texture = tint(painter.ctx(), colour);
    painter.add(RectShape::filled(rect, round(radius), Color32::WHITE).with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    painter.rect_stroke(rect, round(radius), Stroke::new(1.0, white(23)), StrokeKind::Inside);
}


/// A texture that's made once.
pub fn made(ctx: &egui::Context, name: &'static str, size: [usize; 2], dot: impl Fn(f32, f32) -> Color32) -> TextureHandle {
    let id = Id::unique(("made", name));
    ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let part = |at: usize, of: usize| if of > 1 { at as f32 / (of - 1) as f32 } else { 0.0 };
        let dots = (0..size[0] * size[1]).map(|i| dot(part(i % size[0], size[0]), part(i / size[0], size[1]))).collect();
        let made = ctx.load_texture(name, egui::ColorImage::new(size, dots), egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    })
}

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// White that fades out from the top right.
pub fn light(ctx: &egui::Context) -> TextureHandle {
    made(ctx, "light", [48, 48], |x, y| {
        let far = (x - 0.78).hypot(y - 0.12) / 0.95;
        Color32::from_white_alpha(((1.0 - far).clamp(0.0, 1.0).powf(1.2) * 255.0) as u8)
    })
}

/// A colour that's easy to see on a dark one of its own.
pub fn bright(colour: Color32) -> Color32 { colour.lerp_to_gamma(Color32::WHITE, 0.2) }

/// Darkens the lower half, so that words can be read on a picture.
pub fn darken(painter: &Painter, rect: Rect, radius: f32) {
    let dark = made(painter.ctx(), "dark", [1, 32], |_, y| Color32::from_black_alpha((((y - 0.25) / 0.75).max(0.0) * 190.0) as u8));
    painter.add(RectShape::filled(rect, round(radius), Color32::WHITE).with_texture(dark.id(), WHOLE));
}

/// The blocks of the app's own picture: left, top, width and height on a square of 64.
pub const BLOCKS: [([f32; 4], Color32); 4] = [
    ([13.0, 13.0, 20.0, 24.0], Color32::WHITE),
    ([37.0, 13.0, 14.0, 15.0], BLUE),
    ([37.0, 32.0, 14.0, 19.0], QUIET),
    ([13.0, 41.0, 20.0, 10.0], QUIET),
];

pub fn mark(painter: &Painter, middle: Pos2, size: f32) {
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let back = made(painter.ctx(), "mark", [1, 32], |_, y| Color32::from_rgb(0x32, 0x36, 0x3A).lerp_to_gamma(Color32::from_rgb(0x1E, 0x20, 0x23), y));
    painter.add(RectShape::filled(rect, round(size * 0.25), Color32::WHITE).with_texture(back.id(), WHOLE));
    for ([x, y, w, h], colour) in BLOCKS {
        painter.rect_filled(Rect::from_min_size(rect.min + vec2(x, y) * (size / 64.0), vec2(w, h) * (size / 64.0)), round(size * 0.055), colour);
    }
}

/// How full something is, going round, with round ends.
pub fn gauge(painter: &Painter, middle: Pos2, radius: f32, width: f32, part: f32, ink: Color32) {
    paint::circle(painter, middle, radius, width, white(20));
    if part > 0.004 {
        paint::line(painter, &paint::arc(middle, radius, 0.0, part.min(0.999)), false, width, ink);
    }
}

/// A part of a page that cuts off what's beyond its edges.
pub fn part(ui: &egui::Ui, area: Rect) -> egui::Ui {
    let mut part = egui::Ui::new(ui.ctx().clone(), ui.scope_id().with(("part", area.min.x as i32, area.min.y as i32)), egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(area));
    part.set_clip_rect(area.intersect(ui.clip_rect()));
    part.set_opacity(ui.opacity());
    part
}

pub fn card(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, round(13.0), CARD);
}

/// The round tick of something that's picked, or the empty ring of what isn't.
pub fn tick(ctx: &egui::Context, painter: &Painter, middle: Pos2, size: f32, id: Id, on: bool) {
    let there = motion::turn(ctx, id.with("tick"), on, motion::QUICK);
    paint::circle(painter, middle, size / 2.0 - 0.8, 1.5, white(56).gamma_multiply(1.0 - there));
    painter.circle_filled(middle, size / 2.0 * (0.7 + 0.3 * there), BLUE.gamma_multiply(there));
    draw(painter, middle, Icon::Tick, size * 0.62, 2.3, Color32::WHITE.gamma_multiply(there));
}

/// A few words next to each other, one of which counts. Gives back what was pressed.
pub fn segments(ui: &egui::Ui, end: Pos2, name: &str, words: &[&str], on: usize) -> Option<usize> {
    let sizes: Vec<f32> = words.iter().map(|w| layout(ui.painter(), w, bold(12.5), 200.0, TEXT).size().x.ceil() + 22.0).collect();
    let all = Rect::from_min_max(pos2(end.x - sizes.iter().sum::<f32>() - 6.0, end.y - 15.0), pos2(end.x, end.y + 15.0));
    ui.painter().rect_filled(all, round(9.0), Color32::from_black_alpha(90));
    let (mut left, mut pressed) = (all.left() + 3.0, None);
    for (at, (word, wide)) in words.iter().zip(sizes).enumerate() {
        let rect = Rect::from_min_size(pos2(left, all.top() + 3.0), vec2(wide, 24.0));
        left += wide;
        let answer = press(ui, rect, Id::unique((name, at)), word);
        let there = motion::turn(ui.ctx(), answer.id.with("on"), at == on, motion::QUICK);
        if there > 0.0 {
            let grown = Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * there));
            ui.painter().rect_filled(grown, round(7.0), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(there));
        }
        focused(ui.painter(), rect, 7.0, &answer);
        write_mid(ui.painter(), rect.center(), word, bold(12.5), wide, QUIET.lerp_to_gamma(TEXT, there.max(near(ui.ctx(), &answer))));
        if answer.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}
