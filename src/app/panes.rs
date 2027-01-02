//! A page of the settings: small groups side by side. This file is the same in every app; what a drawing looks like is up to each app's `parts`.
#![allow(dead_code, unused_imports, reason = "no app needs all of it")]

use super::{parts::*, *};
use egui::{Response, Stroke, StrokeKind, layers::ShapeIdx};

/// Where a page begins below the window's top, and the middle of its title.
pub const TOP: f32 = 66.0;
pub const TITLE: f32 = 33.0;
/// Between two groups.
pub const GAP: f32 = 12.0;
pub const ROW: f32 = 40.0;
/// A row whose choices are below its words, as they wouldn't fit beside them.
const TALL: f32 = 72.0;
/// The name of a group, and what's below its last row. A group without a name has that above its first as well.
const HEAD: f32 = 34.0;
const FOOT: f32 = 5.0;
/// Between a group's edge and what's in it, and where the words begin.
pub const IN: f32 = 14.0;
pub const WORDS: f32 = 41.0;
const RADIUS: f32 = 14.0;

#[derive(Clone, Copy)]
enum Place {
    Left,
    Right,
    Whole,
}

/// The groups of a page, from its top down. Each goes below the last one in its column.
pub struct Panes<'a> {
    ui: &'a egui::Ui,
    room: Rect,
    /// Where the next one begins, left and right.
    next: [f32; 2],
    /// The last card of either column, which may still get higher.
    last: [Option<(ShapeIdx, Rect)>; 2],
}

impl<'a> Panes<'a> {
    pub fn new(ui: &'a egui::Ui, room: Rect, top: f32) -> Self {
        Self { ui, room, next: [top; 2], last: [None; 2] }
    }

    pub fn left(&mut self, name: &str, inside: impl FnOnce(&mut Rows<'_>)) {
        self.group(Place::Left, name, inside);
    }

    pub fn right(&mut self, name: &str, inside: impl FnOnce(&mut Rows<'_>)) {
        self.group(Place::Right, name, inside);
    }

    /// Below everything so far, and as wide as the page.
    pub fn whole(&mut self, name: &str, inside: impl FnOnce(&mut Rows<'_>)) {
        self.level();
        self.group(Place::Whole, name, inside);
    }

    /// Room as wide as the page for something that isn't a group.
    pub fn room(&mut self, high: f32) -> Rect {
        self.level();
        let rect = Rect::from_min_size(pos2(self.room.left(), self.next[0]), vec2(self.room.width(), high));
        self.next = [rect.bottom() + GAP; 2];
        self.last = [None; 2];
        rect
    }

    /// Two groups next to each other end at the same height, and what comes next begins below both.
    pub fn level(&mut self) {
        let low = self.next[0].max(self.next[1]);
        for last in &mut self.last {
            if let Some((at, rect)) = last.take() {
                self.ui.painter().set(at, sheet(rect.with_max_y(low - GAP)));
            }
        }
        self.next = [low; 2];
    }

    /// Where the page ends.
    pub fn bottom(&self) -> f32 {
        self.next[0].max(self.next[1]) - GAP
    }

    fn group(&mut self, place: Place, name: &str, inside: impl FnOnce(&mut Rows<'_>)) {
        let half = (self.room.width() - GAP) / 2.0;
        let (at, left, wide) = match place {
            Place::Left => (0, self.room.left(), half),
            Place::Right => (1, self.room.left() + half + GAP, half),
            Place::Whole => (0, self.room.left(), self.room.width()),
        };
        let top = self.next[at];
        // Behind its rows, though only they know how high it gets.
        let card = self.ui.painter().add(egui::Shape::Noop);
        let first = top + if name.is_empty() { FOOT } else { HEAD };
        let mut rows = Rows { ui: self.ui, left, wide, next: first, many: 0 };
        inside(&mut rows);
        // A group with nothing in it isn't there.
        if rows.next == first {
            return;
        }
        if !name.is_empty() {
            write(self.ui.painter(), pos2(left + IN, top + 19.0), name, bold(13.0), wide - 2.0 * IN, QUIET);
        }
        let rect = Rect::from_min_max(pos2(left, top), pos2(left + wide, rows.next + FOOT));
        self.ui.painter().set(card, sheet(rect));
        self.next[at] = rect.bottom() + GAP;
        self.last[at] = Some((card, rect));
        if matches!(place, Place::Whole) {
            (self.next[1], self.last) = (self.next[0], [None; 2]);
        }
    }
}

fn sheet(rect: Rect) -> egui::Shape {
    egui::Shape::rect_filled(rect, round(RADIUS), CARD)
}

/// What's at the right of a row.
#[derive(Clone, Copy)]
pub enum End<'a> {
    Switch(bool),
    /// It opens something. What it is now, if that says anything.
    More(&'a str),
    /// How it is now.
    Says(&'a str),
    /// Whoever asked for the row draws it. This is what it says, and how wide it is.
    Own(&'a str, f32),
}

/// The rows of a group.
pub struct Rows<'a> {
    ui: &'a egui::Ui,
    left: f32,
    wide: f32,
    next: f32,
    many: usize,
}

impl<'a> Rows<'a> {
    /// Rows on something else than a group, from this height down.
    pub fn at(ui: &'a egui::Ui, left: f32, wide: f32, top: f32) -> Self {
        Self { ui, left, wide, next: top, many: 0 }
    }

    /// Whatever is drawn on a row goes here.
    pub fn ui(&self) -> &'a egui::Ui {
        self.ui
    }

    /// Takes that much room, for something that isn't a row. It's inside the edges.
    pub fn room(&mut self, high: f32) -> Rect {
        let rect = Rect::from_min_size(pos2(self.left + IN - 2.0, self.next), vec2(self.wide - 2.0 * IN + 4.0, high));
        self.next += high;
        rect
    }

    /// Rows that are only there now and then. They open and close, and can't be pressed on their way out.
    pub fn now_and_then(&mut self, what: &str, there: bool, inside: impl FnOnce(&mut Rows<'_>)) {
        let open = motion::turn(self.ui.ctx(), Id::unique(("rows", what)), there, motion::SMOOTH);
        if open <= 0.0 {
            return;
        }
        let mut ui = part(self.ui, self.ui.clip_rect());
        if !there {
            ui.disable();
        }
        ui.set_opacity(self.ui.opacity() * open * open);
        let mut rows = Rows { ui: &ui, left: self.left, wide: self.wide, next: self.next, many: self.many };
        inside(&mut rows);
        self.next += (rows.next - self.next) * open;
        self.many = rows.many;
    }

    /// Rows that can't be pressed while something else is off, and are fainter then.
    pub fn out_of_reach(&mut self, out: bool, inside: impl FnOnce(&mut Rows<'_>)) {
        if !out {
            return inside(self);
        }
        let mut ui = part(self.ui, self.ui.clip_rect());
        ui.disable();
        let mut rows = Rows { ui: &ui, left: self.left, wide: self.wide, next: self.next, many: self.many };
        inside(&mut rows);
        (self.next, self.many) = (rows.next, rows.many);
    }

    fn row(&mut self, high: f32) -> Rect {
        let rect = Rect::from_min_size(pos2(self.left, self.next), vec2(self.wide, high));
        if self.many > 0 {
            self.ui.painter().hline(rect.left() + IN..=rect.right(), rect.top(), Stroke::new(1.0, white(11)));
        }
        self.next += high;
        self.many += 1;
        rect
    }

    /// A row that's one button from end to end. `under` is a second line, for what went wrong.
    pub fn line(&mut self, drawing: Sign, words: &str, under: Option<(&str, Color32)>, end: End<'_>) -> (Response, Rect) {
        self.line_as(Id::unique(("item", words)), drawing, words, under, end)
    }

    /// The same for one of several that may say the same.
    pub fn line_as(&mut self, id: Id, drawing: Sign, words: &str, under: Option<(&str, Color32)>, end: End<'_>) -> (Response, Rect) {
        let rect = self.row(if under.is_some() { ROW + 14.0 } else { ROW });
        let (ui, ctx, painter) = (self.ui, self.ui.ctx(), self.ui.painter());
        let answer = ui.interact(rect, id, Sense::click());
        answer.widget_info(|| match end {
            End::Switch(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, words),
            End::Says(now) | End::Own(now, _) | End::More(now) if !now.is_empty() => egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{words}: {now}")),
            _ => egui::WidgetInfo::labeled(egui::Role::Button, true, words),
        });
        let lit = near(ctx, &answer);
        glow(painter, rect.shrink2(vec2(4.0, 2.0)), 9.0, 12, lit);
        focused(painter, rect.shrink2(vec2(4.0, 2.0)), 9.0, &answer);
        let right = rect.right_center() - vec2(IN - 1.0, 0.0);
        let taken = match end {
            End::Switch(_) => 34.0,
            End::More(now) => 14.0 + if now.is_empty() { 0.0 } else { self.value(right - vec2(18.0, 0.0), now, lit) + 4.0 },
            End::Says(now) => self.value(right, now, lit),
            End::Own(_, wide) => wide,
        };
        match end {
            End::Switch(on) => toggle(ui, right - vec2(17.0, 0.0), answer.id, on),
            End::More(_) => chevron(painter, right - vec2(5.0, 0.0), QUIET.lerp_to_gamma(TEXT, lit)),
            _ => {}
        }
        self.words(rect, drawing, words, under, rect.width() - WORDS - taken - IN - 6.0);
        (answer, rect)
    }

    /// How something is now, ending there. Gives back how wide that is.
    fn value(&self, end: Pos2, now: &str, lit: f32) -> f32 {
        write_to(self.ui.painter(), end, now, medium(13.5), self.wide * 0.5, QUIET.lerp_to_gamma(TEXT, lit)).width()
    }

    fn words(&self, rect: Rect, drawing: Sign, words: &str, under: Option<(&str, Color32)>, wide: f32) {
        let painter = self.ui.painter();
        sign(painter, rect.left_center() + vec2(IN + 9.0, 0.0), drawing, 18.0, ICON);
        let middle = rect.center().y - if under.is_some() { 8.0 } else { 0.0 };
        write(painter, pos2(rect.left() + WORDS, middle), words, medium(14.0), wide, TEXT);
        if let Some((under, ink)) = under {
            write(painter, pos2(rect.left() + WORDS, middle + 17.5), under, medium(12.0), wide, ink);
        }
    }

    /// Turns it round if it was pressed, and says so.
    pub fn switch(&mut self, drawing: Sign, words: &str, on: &mut bool) -> bool {
        let pressed = self.line(drawing, words, None, End::Switch(*on)).0.clicked();
        *on ^= pressed;
        pressed
    }

    /// A row with nothing to press but what's put at its right.
    pub fn bare(&mut self, drawing: Sign, words: &str) -> Rect {
        let rect = self.row(ROW);
        self.words(rect, drawing, words, None, rect.width() - WORDS - IN);
        rect
    }

    /// A row with a button this wide. It's below the words if it doesn't fit beside them. Gives back where it goes.
    pub fn action(&mut self, drawing: Sign, words: &str, wide: f32) -> Rect {
        let own = layout(self.ui.painter(), words, medium(14.0), f32::INFINITY, TEXT).size().x;
        let rect = self.bare(drawing, words);
        if WORDS + own + 12.0 + wide + IN - 1.0 > self.wide {
            let below = self.room(40.0);
            return below.with_max_y(below.top() + 32.0);
        }
        let end = rect.right_center() - vec2(IN - 1.0, 0.0);
        Rect::from_min_max(end - vec2(wide, 15.0), end + vec2(0.0, 15.0))
    }

    /// It opens something else. Whether it was pressed.
    pub fn more(&mut self, drawing: Sign, words: &str, now: &str) -> bool {
        self.line(drawing, words, None, End::More(now)).0.clicked()
    }

    /// A few words to choose from, one of which counts. They're below its own words if they don't fit beside them.
    pub fn choose(&mut self, drawing: Sign, words: &str, all: &[&str], on: Option<usize>) -> Option<usize> {
        // Around each of them: this much, or a little less if that makes them fit beside.
        const ROOM: f32 = 22.0;
        const LEAST: f32 = 15.0;
        let painter = self.ui.painter();
        let sizes: Vec<f32> = all.iter().map(|word| layout(painter, word, bold(12.5), f32::INFINITY, TEXT).size().x.ceil()).collect();
        let least: f32 = sizes.iter().sum();
        let own = layout(painter, words, medium(14.0), f32::INFINITY, TEXT).size().x;
        let around = ((self.wide - WORDS - own - 12.0 - IN + 1.0 - least - 6.0) / all.len() as f32).min(ROOM).floor();
        let fits = around >= LEAST;
        let beside = least + around * all.len() as f32 + 6.0;
        let rect = self.row(if fits { ROW } else { TALL });
        let first = if fits { rect } else { rect.with_max_y(rect.top() + 38.0) };
        self.words(first, drawing, words, None, rect.width() - WORDS - IN);
        let (track, room) = if fits {
            (Rect::from_min_max(rect.right_center() - vec2(IN - 1.0 + beside, 14.0), rect.right_center() + vec2(1.0 - IN, 14.0)), around)
        } else {
            let track = Rect::from_min_max(pos2(rect.left() + IN - 1.0, rect.bottom() - 36.0), pos2(rect.right() - IN + 1.0, rect.bottom() - 8.0));
            (track, (track.width() - 6.0 - least) / all.len() as f32)
        };
        segments(self.ui, track, words, all, &sizes, room, on)
    }
}

fn chevron(painter: &Painter, at: Pos2, ink: Color32) {
    paint::line(painter, &[at + vec2(-1.8, -4.0), at + vec2(2.2, 0.0), at + vec2(-1.8, 4.0)], false, 1.5, ink);
}

fn segments(ui: &egui::Ui, track: Rect, name: &str, all: &[&str], sizes: &[f32], room: f32, on: Option<usize>) -> Option<usize> {
    let painter = ui.painter();
    painter.rect_filled(track, round(9.0), Color32::from_black_alpha(90));
    let (mut left, mut pressed) = (track.left() + 3.0, None);
    for (at, (word, size)) in all.iter().zip(sizes).enumerate() {
        let rect = Rect::from_min_size(pos2(left, track.top() + 3.0), vec2(size + room, track.height() - 6.0));
        left += size + room;
        let answer = ui.interact(rect, Id::unique((name, at)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on == Some(at), format!("{name} {word}")));
        let there = motion::turn(ui.ctx(), answer.id.with("on"), on == Some(at), motion::QUICK);
        if there > 0.0 {
            painter.rect_filled(Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * there)), round(7.0), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(there));
        }
        focused(painter, rect, 7.0, &answer);
        write_mid(painter, rect.center(), word, bold(12.5), size + room, QUIET.lerp_to_gamma(TEXT, there.max(near(ui.ctx(), &answer))));
        if answer.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}

/// Keys as they are on a keyboard, ending there. Gives back how wide they are.
pub fn keys(painter: &Painter, end: Pos2, says: &str, ink: Color32) -> f32 {
    let mut left = end.x;
    for key in says.split(" + ").collect::<Vec<_>>().into_iter().rev() {
        let galley = layout(painter, key, bold(12.0), 120.0, ink);
        let rect = Rect::from_min_max(pos2(left - (galley.size().x.ceil() + beside(says)).max(22.0), end.y - 11.0), pos2(left, end.y + 11.0));
        painter.rect_filled(rect.translate(vec2(0.0, 1.5)), round(6.0), Color32::from_black_alpha(110));
        painter.rect_filled(rect, round(6.0), KEY);
        painter.galley(pos2(motion::near(painter.ctx(), rect.center().x - galley.size().x / 2.0), motion::near(painter.ctx(), rect.center().y - galley.size().y / 2.0)), galley, ink);
        left = rect.left() - 4.0;
    }
    end.x - left - 4.0
}

/// The room beside a key's name. The key that Linux calls Super needs more letters than Win.
fn beside(says: &str) -> f32 { if says.starts_with("Super") { 9.0 } else { 14.0 } }

const KEY: Color32 = Color32::from_rgb(0x34, 0x39, 0x3D);

/// How wide `keys` draws them.
pub fn keys_width(painter: &Painter, says: &str) -> f32 {
    says.split(" + ").map(|key| (layout(painter, key, bold(12.0), 120.0, TEXT).size().x.ceil() + beside(says)).max(22.0) + 4.0).sum::<f32>() - 4.0
}

/// One of a few big choices on a group, with room for a drawing above its name. Whether it was pressed, and how far it's the one that counts.
pub fn picture(ui: &egui::Ui, rect: Rect, words: &str, on: bool) -> (bool, f32) {
    let ctx = ui.ctx();
    let answer = ui.interact(rect, Id::unique(("tile", words)), Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, words));
    let on = motion::turn(ctx, answer.id.with("on"), on, motion::QUICK);
    let painter = ui.painter();
    painter.rect_filled(rect, round(11.0), Color32::from_rgb(0x2A, 0x2E, 0x31).lerp_to_gamma(Color32::from_rgb(0x1F, 0x2B, 0x40), on));
    glow(painter, rect, 11.0, 10, near(ctx, &answer) * (1.0 - on));
    painter.rect_stroke(rect, round(11.0), Stroke::new(1.5, BLUE.gamma_multiply(on)), StrokeKind::Inside);
    focused(painter, rect, 11.0, &answer);
    write_mid(painter, pos2(rect.center().x, rect.bottom() - 17.0), words, bold(12.5), rect.width() - 12.0, TEXT);
    (answer.clicked(), on)
}

/// `rect` in this many equal parts next to each other.
pub fn across(rect: Rect, many: usize) -> impl Fn(usize) -> Rect {
    let wide = (rect.width() - 8.0 * (many - 1) as f32) / many as f32;
    move |at| Rect::from_min_size(pos2(rect.left() + at as f32 * (wide + 8.0), rect.top()), vec2(wide, rect.height()))
}
