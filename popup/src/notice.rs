//! That there's a new version: the badge on the popup's corner, the page it opens, the card and the switch in the settings, and the dot
//! on the icon.
//! The same file in every app. What it shows, and what a press does, is `renew`'s.

use crate::{
    look::{self, AMBER, BLUE, QUIET, TEXT, bold, medium, white},
    motion, paint,
    platform::{self, Picture},
};
use eframe::egui::{self, Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Vec2, epaint::RectShape, pos2, vec2};
use renew::{Stage, Start, Updates};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

const CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x25);
const LEAF: Color32 = Color32::from_rgb(0x34, 0xC1, 0x6B);
/// Half as wide as the badge.
const BADGE: f32 = 14.0;
/// How high the popup's sheet is while it shows the page.
pub const PAGE: f32 = 236.0;

/// What this app, which is running, knows about new versions of itself. `files` are those of its own that a new version may change.
pub fn begin(ctx: &egui::Context, name: &str, version: &str, files: &[&str]) -> Updates {
    let waker = ctx.clone();
    Updates::new(about(name, platform::data_folder(), files), version, std::env::args().any(|arg| arg == "--renewed"), move || waker.request_repaint())
}

/// The same without looking for any, until `begin` takes its place, and for tests.
pub fn asleep(name: &str, version: &str, folder: &std::path::Path) -> Updates {
    Updates::asleep(about(name, folder.into(), &[]), version)
}

fn about(name: &str, data: std::path::PathBuf, files: &[&str]) -> renew::App {
    let exe = std::env::current_exe().unwrap_or_default();
    renew::App { name: name.into(), repo: format!("matisseduffield/{}", name.to_lowercase()), exe, data, files: files.iter().map(|file| (*file).to_owned()).collect() }
}

/// 0 before anything was drawn, 1 once something was, and 2 when that has been said.
static DRAWN: AtomicU8 = AtomicU8::new(0);

/// With every frame.
pub fn drawn(ctx: &egui::Context) {
    if DRAWN.compare_exchange(0, 1, Relaxed, Relaxed).is_ok() {
        ctx.request_repaint();
    }
}

/// Between frames, also while nothing can be seen. Whoever put this version here hears that it works, the icon gets its dot, and a new
/// version that's ready is put in place as soon as the app isn't in the middle of something.
pub fn tend(updates: &Updates, name: &str, free: bool) {
    if DRAWN.compare_exchange(1, 2, Relaxed, Relaxed).is_ok() {
        renew::started(name);
    }
    platform::set_dot(updates.dot());
    if free && updates.stage() == Stage::Ready {
        let open = platform::is_open();
        let aside = || {
            platform::step_aside();
            Ok(())
        };
        updates.put(if open { Start::Open } else { Start::Quietly }, aside, move || platform::come_back(open), || platform::leave());
    }
}

/// What the menu says, if there's something to get: also when someone said Later.
pub fn offer(updates: &Updates) -> Option<String> {
    let (version, stage) = (updates.release()?.version, updates.stage());
    Some(match stage {
        Stage::Getting(_) | Stage::Ready | Stage::Starting => format!("Getting {version}"),
        _ => format!("Update to {version}"),
    })
}

/// A new version's name and what it says about itself. Made up ones are for pictures.
fn words(updates: &Updates) -> (String, Vec<String>) {
    updates.release().map_or_else(Default::default, |release| (release.version.to_string(), release.news))
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Down,
    Tick,
    Again,
}

fn mark(painter: &Painter, at: Pos2, what: Mark, size: f32, ink: Color32) {
    let (unit, width) = (size / 16.0, size * 0.115);
    let line = |points: &[(f32, f32)]| paint::line(painter, &points.iter().map(|(x, y)| at + unit * vec2(x - 8.0, y - 8.0)).collect::<Vec<_>>(), false, width, ink);
    match what {
        Mark::Down => [&[(8.0, 2.6), (8.0, 9.6)][..], &[(4.9, 6.9), (8.0, 10.0)], &[(8.0, 10.0), (11.1, 6.9)], &[(3.2, 13.2), (12.8, 13.2)]].into_iter().for_each(line),
        Mark::Tick => [&[(3.6, 8.4), (6.8, 11.5)][..], &[(6.8, 11.5), (12.6, 5.0)]].into_iter().for_each(line),
        Mark::Again => {
            paint::line(painter, &paint::arc(at, 5.0 * unit, 0.3, 1.155), false, width, ink);
            [&[(12.5, 2.7), (12.5, 5.5)][..], &[(12.5, 5.5), (9.7, 5.5)]].into_iter().for_each(line);
        }
    }
}

fn write(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(1.0));
    let galley = painter.layout_job(job);
    painter.galley(pos2(at.x, motion::near(painter.ctx(), at.y - galley.size().y / 2.0)), galley, ink);
}

fn press(ui: &egui::Ui, rect: Rect, id: &'static str, says: &str) -> Response {
    let answer = ui.interact(rect, Id::unique(("notice", id)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    answer
}

fn near(ui: &egui::Ui, answer: &Response) -> f32 {
    motion::turn(ui.ctx(), answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// A round button, white or quiet.
fn pill(ui: &egui::Ui, rect: Rect, says: &'static str, white_one: bool) -> bool {
    let answer = press(ui, rect, says, says);
    let down = motion::turn(ui.ctx(), answer.id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let (painter, lit) = (ui.painter(), near(ui, &answer));
    let round = CornerRadius::same((rect.height() / 2.0) as u8);
    let (back, ink) = if white_one { (TEXT.lerp_to_gamma(Color32::from_rgb(0xD8, 0xDB, 0xDE), lit), look::PANEL) } else { (white(24).lerp_to_gamma(white(40), lit), TEXT) };
    painter.rect_filled(rect.shrink(down), round, back);
    if answer.has_focus() {
        painter.rect_stroke(rect.expand(2.0), CornerRadius::same((rect.height() / 2.0) as u8 + 2), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    let galley = painter.layout_no_wrap(says.to_owned(), bold(13.0), ink);
    painter.galley(rect.center() - vec2(galley.size().x / 2.0, motion::near(ui.ctx(), galley.size().y / 2.0)), galley, ink);
    answer.clicked()
}

fn corner(sheet: Rect) -> Pos2 {
    sheet.right_top() + vec2(-4.0, 4.0)
}

/// Whether this place is on the badge. Half of that is outside the popup, where a press otherwise closes it.
pub fn on_badge(updates: &Updates, sheet: Rect, at: Pos2) -> bool {
    updates.stage() != Stage::Quiet && corner(sheet).distance(at) <= BADGE
}

/// On the popup's corner, over everything else there. True if it was pressed: then the page comes.
pub fn badge(ui: &egui::Ui, sheet: Rect, updates: &Updates) -> bool {
    let (ctx, stage) = (ui.ctx(), updates.stage());
    let there = motion::turn(ctx, Id::unique(("notice", "there")), stage != Stage::Quiet, motion::QUICK);
    if there == 0.0 {
        return false;
    }
    let (at, painter) = (corner(sheet), ui.painter());
    let answer = press(ui, Rect::from_center_size(at, Vec2::splat(2.0 * BADGE)), "badge", if stage == Stage::Done { "Up to date" } else { "New version" });
    let lit = near(ui, &answer);
    let radius = (BADGE + lit) * there;
    let (colour, what) = match stage {
        Stage::Done => (LEAF, Mark::Tick),
        Stage::Trouble(_) => (AMBER.lerp_to_gamma(Color32::BLACK, 0.12), Mark::Again),
        _ => (BLUE, Mark::Down),
    };
    for (more, dark) in [(4.0, 16), (2.5, 26), (1.0, 38)] {
        painter.circle_filled(at + vec2(0.0, 1.5), radius + more, Color32::from_black_alpha(dark).gamma_multiply(there));
    }
    painter.circle_filled(at, radius, colour.lerp_to_gamma(Color32::WHITE, 0.12 * lit));
    if let Some(far) = far(ui, &stage) {
        painter.circle_stroke(at, 10.6 * there, Stroke::new(1.8, white(60)));
        if far > 0.0 {
            paint::line(painter, &paint::arc(at, 10.6 * there, 0.0, far), false, 1.8, Color32::WHITE);
        }
        mark(painter, at, what, 10.5 * there, Color32::WHITE);
    } else {
        mark(painter, at, what, 15.0 * there, Color32::WHITE);
    }
    if answer.has_focus() {
        painter.circle_stroke(at, radius + 2.0, Stroke::new(1.5, TEXT));
    }
    if answer.clicked() {
        motion::begin(ctx, coming());
    }
    answer.clicked()
}

/// The page comes in.
fn coming() -> Id {
    Id::unique(("notice", "coming"))
}

/// The popup's page about the new version. `logo` draws the app's own, this big. False once it's over, and the popup shows what it
/// always does.
pub fn page(ui: &egui::Ui, sheet: Rect, updates: &Updates, name: &str, logo: impl FnOnce(&Painter, Pos2, f32)) -> bool {
    let come = motion::run(ui.ctx(), coming(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH));
    let (mut painter, stage) = (ui.painter().clone(), updates.stage());
    painter.multiply_opacity(come);
    let painter = &painter;
    let (version, news) = words(updates);
    if version.is_empty() && stage != Stage::Done {
        // It was switched off, or the newest is this one after all.
        return false;
    }
    let (over, under) = match &stage {
        // Someone who said Later can still have a look.
        Stage::Found | Stage::Quiet => (format!("{name} {version}"), if news.is_empty() { vec!["A new version".into()] } else { news }),
        Stage::Getting(percent) => (format!("Getting {version}"), vec![format!("{percent}%")]),
        Stage::Ready => (format!("Got {version}"), vec!["Waits until it’s free".into()]),
        Stage::Starting => (format!("Starting {version}"), vec!["One moment".into()]),
        Stage::Trouble(why) => ("Didn’t update".into(), vec![why.clone()]),
        Stage::Done => (format!("{name} is up to date"), vec!["This is the new version".into()]),
    };
    let at = pos2(sheet.center().x, sheet.top());
    let place = Rect::from_center_size(at + vec2(0.0, 50.0), Vec2::splat(56.0 * (0.8 + 0.2 * come)));
    logo(painter, place.center(), place.width());
    // The lower half of a logo is as dark as the popup.
    painter.rect_stroke(place, CornerRadius::same(13), Stroke::new(1.0, white(24)), StrokeKind::Inside);
    let middle = |down: f32, words: &str, font: egui::FontId, ink: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(sheet.width() - 32.0);
        let galley = painter.layout_job(job);
        painter.galley(pos2(at.x - galley.size().x / 2.0, motion::near(ui.ctx(), at.y + down - galley.size().y / 2.0)), galley, ink);
    };
    middle(98.0, &over, bold(16.0), TEXT);
    for (line, words) in under.iter().take(2).enumerate() {
        middle(124.0 + 20.0 * line as f32, words, medium(13.0), QUIET);
    }
    if let Some(far) = far(ui, &stage) {
        let track = Rect::from_center_size(at + vec2(0.0, 150.0), vec2(168.0, 5.0));
        painter.rect_filled(track, CornerRadius::same(2), white(26));
        painter.rect_filled(track.with_max_x(track.left() + track.width() * far.max(0.03)), CornerRadius::same(2), BLUE);
    }
    let row = Rect::from_min_max(sheet.left_bottom() + vec2(11.0, -47.0), sheet.right_bottom() - vec2(11.0, 11.0));
    let (left, right) = (row.with_max_x(row.center().x - 4.0), row.with_min_x(row.center().x + 4.0));
    match stage {
        Stage::Found | Stage::Quiet | Stage::Trouble(_) => {
            if pill(ui, left, "Later", false) {
                updates.not_now();
                return false;
            }
            if pill(ui, right, if matches!(stage, Stage::Trouble(_)) { "Again" } else { "Update" }, true) {
                updates.get();
            }
        }
        Stage::Getting(_) | Stage::Ready => {
            if pill(ui, row, "Stop", false) {
                updates.stop();
            }
        }
        Stage::Starting => {}
        Stage::Done => {
            if pill(ui, row, "OK", true) {
                updates.seen();
                return false;
            }
        }
    }
    true
}

/// How far the blue has come, while something is on its way.
fn far(ui: &egui::Ui, stage: &Stage) -> Option<f32> {
    let id = Id::unique(("notice", "far"));
    let to = match stage {
        Stage::Getting(percent) => f32::from(*percent) / 100.0,
        Stage::Ready | Stage::Starting => 1.0,
        _ => {
            motion::jump(ui.ctx(), id, 0.0);
            return None;
        }
    };
    Some(motion::follow(ui.ctx(), id, to, motion::QUICK))
}

/// On the About page, where the numbers are otherwise. Only for when there's something to say.
pub fn card(ui: &egui::Ui, rect: Rect, updates: &Updates, name: &str) {
    let (version, news) = words(updates);
    let (painter, stage) = (ui.painter(), updates.stage());
    painter.add(RectShape::filled(rect, CornerRadius::same(14), Color32::WHITE).with_texture(tint(ui.ctx()).id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    if let Some(far) = far(ui, &stage) {
        let part = painter.with_clip_rect(Rect::from_min_size(rect.min, vec2(rect.width() * far, rect.height())).intersect(ui.clip_rect()));
        part.rect_filled(rect, CornerRadius::same(14), BLUE.gamma_multiply(0.26));
    }
    painter.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, white(23)), StrokeKind::Inside);
    let (over, under, says) = match &stage {
        Stage::Getting(percent) => (format!("Getting {version}"), vec![format!("{percent}%")], Some("Stop")),
        Stage::Ready => (format!("Got {version}"), vec!["Waits until it’s free".into()], None),
        Stage::Starting => (format!("Starting {version}"), vec!["One moment".into()], None),
        Stage::Trouble(why) => ("Didn’t update".into(), vec![why.clone()], Some("Again")),
        _ => (format!("{name} {version}"), if news.is_empty() { vec!["A new version".into()] } else { news }, Some("Update")),
    };
    let mut right = rect.right() - 20.0;
    if let Some(says) = says {
        let wide = painter.layout_no_wrap(says.to_owned(), bold(13.0), TEXT).size().x.ceil() + 32.0;
        let place = Rect::from_center_size(pos2(right - wide / 2.0, rect.center().y), vec2(wide, 34.0));
        let pressed = pill(ui, place, says, true);
        right = place.left() - 14.0;
        if pressed && says == "Stop" {
            updates.stop();
        } else if pressed {
            updates.get();
        }
    }
    let lines = under.len().min(3);
    let top = rect.center().y - (22.0 + 18.0 * lines as f32) / 2.0 + 10.0;
    write(painter, pos2(rect.left() + 20.0, top), &over, bold(17.0), right - rect.left() - 20.0, TEXT);
    for (at, line) in under.iter().take(lines).enumerate() {
        write(painter, pos2(rect.left() + 20.0, top + 22.0 + 18.0 * at as f32), line, medium(13.0), right - rect.left() - 20.0, white(176));
    }
}

/// Blue at its top left, running out towards the other corner.
fn tint(ctx: &egui::Context) -> egui::TextureHandle {
    let id = Id::unique(("notice", "tint"));
    if let Some(made) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return made;
    }
    const WIDE: usize = 96;
    const HIGH: usize = 48;
    let dots = (0..WIDE * HIGH).map(|i| {
        let far = ((i % WIDE) as f32 / WIDE as f32).hypot((i / WIDE) as f32 / HIGH as f32 * 0.6);
        look::PANEL.lerp_to_gamma(BLUE, egui::lerp(0.46..=0.14, motion::ease(far / 1.1)))
    });
    let made = ctx.load_texture("notice", egui::ColorImage::new([WIDE, HIGH], dots.collect()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// Whether the card has anything to say.
pub fn has_card(updates: &Updates) -> bool {
    updates.release().is_some()
}

/// The switch. True if it was pressed; it has been turned by then.
pub fn switch(ui: &egui::Ui, rect: Rect, updates: &Updates) -> bool {
    let on = updates.on();
    const SAYS: &str = "Tell me about new versions";
    let answer = ui.interact(rect, Id::unique(("notice", "switch")), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, SAYS));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    painter.rect_filled(rect, CornerRadius::same(13), CARD);
    let (lit, inner) = (near(ui, &answer), rect.shrink(4.0));
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(inner.center(), inner.size() * vec2(0.94 + 0.06 * lit, 0.84 + 0.16 * lit)), CornerRadius::same(9), white(12).gamma_multiply(lit));
    }
    if answer.has_focus() {
        painter.rect_stroke(inner, CornerRadius::same(9), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    let tile = Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(26.0));
    painter.rect_filled(tile, CornerRadius::same(7), BLUE);
    mark(painter, tile.center(), Mark::Down, 16.0, Color32::WHITE);
    let left = rect.left_center() + vec2(51.0, 0.0);
    write(painter, left - vec2(0.0, 9.5), SAYS, medium(14.0), rect.width() - 110.0, TEXT);
    let under = match updates.looked() {
        _ if !on => "Asks GitHub once a day when it’s on".to_owned(),
        None if updates.failed() => "Couldn’t reach GitHub. Tries again every hour".into(),
        None => "Looking".into(),
        Some(_) if updates.release().is_some() => "There’s a new one".into(),
        Some(ago) if ago < 3600 => "You have the newest. Checked just now".into(),
        Some(ago) if ago < 48 * 3600 => format!("You have the newest. Checked {} h ago", ago / 3600),
        Some(_) => "Couldn’t reach GitHub for days".into(),
    };
    write(painter, left + vec2(0.0, 9.5), &under, medium(12.0), rect.width() - 110.0, QUIET);
    let at = motion::turn(ctx, answer.id.with("on"), on, motion::QUICK);
    let track = Rect::from_center_size(rect.right_center() - vec2(30.0, 0.0), vec2(34.0, 20.0));
    painter.rect_filled(track, CornerRadius::same(10), white(38).lerp_to_gamma(BLUE, at));
    painter.circle_filled(pos2(egui::lerp(track.min.x + 10.0..=track.max.x - 10.0, at), track.center().y), 8.0, Color32::WHITE);
    if answer.clicked() {
        updates.turn(!on);
    }
    answer.clicked()
}

/// How high the switch's card is.
pub const SWITCH: f32 = 58.0;

/// A small blue one, for the end of a row in the sidebar.
pub fn spot(painter: &Painter, at: Pos2, there: f32) {
    if there > 0.0 {
        painter.circle_filled(at, 4.0 * there, BLUE);
    }
}

/// The dot on the icon, at its top right, with a gap around it so that it stands out from whatever is under it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn dot(picture: &mut Picture) {
    let size = picture.size as f32;
    let (radius, gap) = (size * 0.19, size * 0.065);
    let middle = (size - radius - 0.5, radius + 0.5);
    for (at, dot) in picture.dots.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((at % picture.size) as f32 + 0.5, (at / picture.size) as f32 + 0.5);
        let far = (x - middle.0).hypot(y - middle.1);
        // What's left of the icon, and how much of the dot there is, softened over one dot of the screen.
        let (rest, blue) = ((far - radius - gap + 0.5).clamp(0.0, 1.0), (radius - far + 0.5).clamp(0.0, 1.0));
        dot[3] = (f32::from(dot[3]) * rest) as u8;
        if blue > 0.0 {
            dot.copy_from_slice(&[BLUE.r(), BLUE.g(), BLUE.b(), (255.0 * blue) as u8]);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_in_its_corner_with_nothing_right_beside_it() {
        for size in [16, 20, 32, 48] {
            let mut picture = Picture { size, dots: vec![255; size * size * 4] };
            dot(&mut picture);
            let at = |x: f32, y: f32| { let i = ((y * size as f32) as usize * size + (x * size as f32) as usize) * 4; picture.dots[i..i + 4].to_vec() };
            assert_eq!(at(0.8, 0.2), [BLUE.r(), BLUE.g(), BLUE.b(), 255]);
            assert_eq!(at(0.2, 0.8), [255; 4]);
            assert_eq!(at(0.1, 0.1), [255; 4]);
            let edge = (size as f32 * (1.0 - 0.19 * 2.0 - 0.03) - 0.5) / size as f32;
            assert!(at(edge, 0.2)[3] < 200, "{size}: {:?}", at(edge, 0.2));
        }
    }
}
