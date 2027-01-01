//! On the About page, below the version: the app's page on the web, its source code, and an address to write to. Then what's new
//! in this version, from the app's `CHANGELOG.md`, which leads to all of it.
//! The same file in every app. It only says what was pressed. Opening that is up to the app, and nothing goes online before.

use crate::{
    look::{BLUE, QUIET, TEXT, bold, medium, white},
    motion, paint,
};
use eframe::egui::{self, Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

/// Where someone can write to.
pub const CONTACT: &str = "support@teloone.au";
/// How high the buttons are, and how far from each other.
pub const HIGH: f32 = 28.0;
const APART: f32 = 8.0;
/// Before the words, with the picture in it, and after them.
const BEFORE: f32 = 33.0;
const AFTER: f32 = 13.0;
/// How long the address can be read once it was pressed: not every PC has something to write mail with.
const READ: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Link {
    Website,
    Source,
    Contact,
}

impl Link {
    const ALL: [Link; 3] = [Link::Website, Link::Source, Link::Contact];

    fn says(self) -> &'static str {
        match self {
            Link::Website => "Website",
            Link::Source => "Source code",
            Link::Contact => "Contact",
        }
    }

    fn goes_to(self, name: &str, version: &str) -> String {
        let app = name.to_lowercase();
        match self {
            Link::Website => format!("https://taskbar.cc/{app}/"),
            Link::Source => format!("https://github.com/matisseduffield/{app}"),
            Link::Contact => format!("mailto:{CONTACT}?subject={name}%20{version}"),
        }
    }
}

/// All three in a row around this place. What was pressed, as an address for the browser or for whatever someone writes mail with.
pub fn row(ui: &egui::Ui, middle: Pos2, name: &str, version: &str) -> Option<String> {
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let now = Instant::now();
    let shown = Id::unique(("links", "shown"));
    let left = ctx.data(|data| data.get_temp::<Instant>(shown)).and_then(|since| READ.checked_sub(now.saturating_duration_since(since)));
    if let Some(left) = left {
        ctx.request_repaint_after(left);
    }
    let all = Link::ALL.map(|link| {
        let says = if link == Link::Contact && left.is_some_and(|left| !left.is_zero()) { CONTACT } else { link.says() };
        let words = painter.layout_no_wrap(says.to_owned(), bold(13.0), Color32::PLACEHOLDER);
        // It gets as wide as the address in a moment, and the others make room.
        let wide = motion::follow(ctx, Id::unique(("links", "wide", link.says())), BEFORE + words.size().x.ceil() + AFTER, motion::QUICK);
        (link, says, words, wide)
    });
    let whole = all.iter().map(|(.., wide)| wide).sum::<f32>() + APART * 2.0;
    let mut x = motion::near(ctx, middle.x - whole / 2.0);
    let mut pressed = None;
    for (link, says, words, wide) in all {
        let rect = Rect::from_min_size(pos2(x, motion::near(ctx, middle.y - HIGH / 2.0)), vec2(wide, HIGH));
        x = rect.right() + APART;
        let answer = press(ui, rect, link.says(), says);
        let lit = motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK);
        let down = motion::turn(ctx, answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
        painter.rect_filled(rect.shrink(down), CornerRadius::same(14), white(18).lerp_to_gamma(white(40), lit));
        if answer.has_focus() {
            painter.rect_stroke(rect.expand(2.0), CornerRadius::same(16), Stroke::new(1.5, BLUE), StrokeKind::Inside);
        }
        mark(painter, rect.left_center() + vec2(18.5, 0.0), link, QUIET.lerp_to_gamma(TEXT, lit));
        let at = pos2(rect.left() + BEFORE, motion::near(ctx, rect.center().y - words.size().y / 2.0));
        painter.with_clip_rect(rect.intersect(ui.clip_rect())).galley(at, words, TEXT);
        if answer.clicked() {
            if link == Link::Contact {
                ctx.data_mut(|data| data.insert_temp(shown, now));
                ctx.request_repaint();
            }
            pressed = Some(link.goes_to(name, version));
        }
    }
    pressed
}

/// How high the row about this version is.
pub const NEWS: f32 = 58.0;

/// From the middle of the logo down to the buttons and to the card below them, and how much less high that one is than the card for a
/// new version. That takes its place, and everything is a little closer together then.
pub fn places(new: bool) -> (f32, f32, f32) {
    if new { (108.0, 136.0, 0.0) } else { (113.0, 146.0, 104.0 - NEWS) }
}

/// What `CHANGELOG.md` says about its newest version: which one that is, and the first line below it, which is the short one.
pub fn newest(log: &str) -> Option<(&str, &str)> {
    let mut lines = log.lines().map(str::trim).skip_while(|line| !line.starts_with("## "));
    let version = lines.next()?.trim_start_matches("## ").split_whitespace().next()?;
    let line = lines.find(|line| !line.is_empty()).filter(|line| !line.starts_with('#'))?;
    Some((version, line.trim_start_matches("- ")))
}

/// What this version brought, on a card. The address of the whole log, if it was pressed.
pub fn news(ui: &egui::Ui, rect: Rect, name: &str, log: &str) -> Option<String> {
    let (version, line) = newest(log)?;
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let over = format!("New in {version}");
    let answer = press(ui, rect, "news", &over);
    let lit = motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK);
    let inner = rect.shrink(4.0);
    painter.rect_filled(rect, CornerRadius::same(13), Color32::from_rgb(0x20, 0x23, 0x25));
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(inner.center(), inner.size() * vec2(0.94 + 0.06 * lit, 0.84 + 0.16 * lit)), CornerRadius::same(9), white(12).gamma_multiply(lit));
    }
    if answer.has_focus() {
        painter.rect_stroke(inner, CornerRadius::same(9), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    sparkles(painter, rect.left_center() + vec2(23.0, 0.0), QUIET);
    let write = |down: f32, words: &str, font: egui::FontId, ink: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 80.0);
        let words = painter.layout_job(job);
        painter.galley(pos2(rect.left() + 41.0, motion::near(ctx, rect.center().y + down - words.size().y / 2.0)), words, ink);
    };
    write(-9.5, &over, medium(14.0), TEXT);
    write(9.5, line, medium(12.0), QUIET);
    let end = rect.right_center() - vec2(18.0, 0.0);
    paint::line(painter, &[end + vec2(-2.2, -4.4), end + vec2(2.2, 0.0), end + vec2(-2.2, 4.4)], false, 1.6, QUIET.lerp_to_gamma(TEXT, lit));
    answer.clicked().then(|| format!("{}/blob/main/CHANGELOG.md", Link::Source.goes_to(name, version)))
}

/// A large one and a small one, 16 across.
fn sparkles(painter: &Painter, at: Pos2, ink: Color32) {
    for (middle, size) in [(vec2(-1.3, 1.0), 6.6), (vec2(5.4, -5.0), 2.7)] {
        // Four points, with sides that bend inwards.
        let edge: Vec<Pos2> = (0..4)
            .flat_map(|side| {
                let (from, to) = (Vec2::angled(side as f32 * std::f32::consts::FRAC_PI_2) * size, Vec2::angled((side + 1) as f32 * std::f32::consts::FRAC_PI_2) * size);
                (0..8).map(move |step| {
                    let part = step as f32 / 8.0;
                    from * (1.0 - part).powi(2) + (from + to) * 0.22 * part * (1.0 - part) + to * part * part
                })
            })
            .map(|point| at + middle + point)
            .collect();
        paint::line(painter, &edge, true, 1.3, ink);
    }
}

fn press(ui: &egui::Ui, rect: Rect, id: &'static str, says: &str) -> Response {
    let answer = ui.interact(rect, Id::unique(("links", id)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, says));
    answer
}

/// Its picture, 16 across and as thin as every other one.
fn mark(painter: &Painter, at: Pos2, link: Link, ink: Color32) {
    const WIDTH: f32 = 1.4;
    match link {
        Link::Website => {
            let round = |wide: f32| (0..48).map(|i| (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos()).map(|(x, y)| at + vec2(x * wide, y * 6.2)).collect::<Vec<_>>();
            paint::line(painter, &round(6.2), true, WIDTH, ink);
            paint::line(painter, &round(2.7), true, WIDTH, ink);
            paint::line(painter, &[at - vec2(6.2, 0.0), at + vec2(6.2, 0.0)], false, WIDTH, ink);
        }
        // GitHub's own, in the grey of the rest.
        Link::Source => {
            painter.image(cat(painter.ctx()).id(), Rect::from_center_size(at, Vec2::splat(15.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), ink);
        }
        Link::Contact => {
            let box_of = Rect::from_center_size(at, vec2(12.6, 9.6)).shrink(2.0);
            let mut edge = Vec::new();
            for (corner, from) in [(box_of.right_top(), 0.0), (box_of.right_bottom(), 0.25), (box_of.left_bottom(), 0.5), (box_of.left_top(), 0.75)] {
                edge.extend(paint::arc(corner, 2.0, from, from + 0.25));
            }
            paint::line(painter, &edge, true, WIDTH, ink);
            paint::line(painter, &[at + vec2(-5.6, -3.4), at + vec2(0.0, 0.9), at + vec2(5.6, -3.4)], false, WIDTH, ink);
        }
    }
}

fn cat(ctx: &egui::Context) -> egui::TextureHandle {
    texture(ctx, "github", include_bytes!("github.png"))
}

/// Made the first time someone looks at the page.
fn texture(ctx: &egui::Context, name: &'static str, file: &[u8]) -> egui::TextureHandle {
    let id = Id::unique(("links", "picture", name));
    if let Some(made) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return made;
    }
    let read = eframe::icon_data::from_png_bytes(file).unwrap_or_default();
    let dots = egui::ColorImage::from_rgba_unmultiplied([read.width as usize, read.height as usize], &read.rgba);
    let made = ctx.load_texture(name, dots, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
    ctx.data_mut(|data| data.insert_temp(id, made.clone()));
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    /// They go to a browser and to a mail program, which take an address as it is.
    #[test]
    fn the_addresses_are_whole() {
        let all = Link::ALL.map(|link| link.goes_to("Clips", "0.9.1"));
        assert_eq!(all, ["https://taskbar.cc/clips/", "https://github.com/matisseduffield/clips", "mailto:support@teloone.au?subject=Clips%200.9.1"]);
    }

    #[test]
    fn the_newest_version_comes_first() {
        let log = "# Clips\n\nWhat changed.\n\n## 0.9.1 \u{b7} 1 January 2027\n\nGeneral bug fixes\n\n- One\n\n## 0.9.0\nOlder\n";
        assert_eq!(newest(log), Some(("0.9.1", "General bug fixes")));
        assert_eq!(newest("## 1.0.0\n- A list right away\n"), Some(("1.0.0", "A list right away")));
        for bare in ["", "# Clips\n", "## 0.9.1\n", "## 0.9.1\n\n## 0.9.0\nOlder"] {
            assert_eq!(newest(bare), None);
        }
    }
}
