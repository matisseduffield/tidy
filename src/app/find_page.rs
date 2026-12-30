//! Find: a field, the apps that fit as tiles, and everything else below.

use super::*;
use tidy::find::{self, Hit, Index, Look as Sort, Target};

const FIELD: f32 = 42.0;
const TILES: f32 = 94.0;
const ROW: f32 = 50.0;
const GAP: f32 = 8.0;
/// After this long the names are gathered again. In seconds.
const STALE: u64 = 600;
const MARKED: Color32 = Color32::from_rgb(0x7D, 0xB0, 0xFF);

#[derive(Default)]
pub struct Finder {
    pub typed: String,
    /// What the hits are for. None if they have to be looked up.
    shown: Option<String>,
    /// The apps, and the rest.
    pub hits: (Vec<Hit>, Vec<Hit>),
    pub at: usize,
    /// What wasn't there a moment ago, and whether that's because it has only just opened.
    new: (HashSet<String>, bool),
    pub index: Option<Box<Index>>,
    played: HashMap<u32, u64>,
    since: Option<Instant>,
    making: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// What's being opened. Some take a while, and may be pressed again meanwhile.
    opening: Option<String>,
}

impl Finder {
    fn hit(&self, at: usize) -> Option<&Hit> {
        self.hits.0.iter().chain(&self.hits.1).nth(at)
    }

    /// Something about it was changed in the settings.
    pub fn forget(&mut self) {
        if let Some(stop) = self.making.take() {
            stop.store(true, Ordering::Relaxed);
        }
        (self.index, self.since, self.shown) = (None, None, None);
    }
}

pub(super) fn high() -> f32 {
    FIELD + GAP + 6.0 * ROW
}

fn look_of(hit: &Hit) -> (Icon, Color32) {
    match &hit.target {
        Target::Page(_) => (Icon::Gear, GREY),
        Target::Folder(_) => (Icon::Folder, ORANGE),
        Target::File(_) => match find::look(&hit.name) {
            Sort::Pdf => (Icon::Text, RED),
            Sort::Text => (Icon::Text, BLUE),
            Sort::Sheet => (Icon::Text, GREEN),
            Sort::Picture => (Icon::Photo, LEAF),
            Sort::Video => (Icon::Video, Color32::from_rgb(0xF2, 0x74, 0x50)),
            Sort::Music => (Icon::Music, PINK),
            Sort::Zip => (Icon::Zip, ORANGE),
            Sort::Program => (Icon::Apps, VIOLET),
            Sort::Other => (Icon::File, GREY),
        },
        _ => (Icon::Apps, BLUE),
    }
}

fn arrived() -> Id {
    Id::unique("found arrived")
}

/// A part of a name, with the letters that were asked for in another colour.
fn inked(letters: &[char], marks: &[(usize, usize)], part: std::ops::Range<usize>, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut put = |from: usize, to: usize, ink: Color32| {
        if from < to {
            job.append(&letters[from..to].iter().collect::<String>(), 0.0, egui::TextFormat::simple(bold(size), ink));
        }
    };
    let mut done = part.start;
    for &(from, to) in marks {
        let (from, to) = (from.clamp(done, part.end), to.clamp(done, part.end));
        put(done, from, TEXT);
        put(from, to, MARKED);
        done = to;
    }
    put(done, part.end, TEXT);
    job
}

/// Where the last words of a name begin, as many of them as fit on a line. That's where names that start the same differ.
pub(super) fn last_words(letters: &[char], fits: impl Fn(&str) -> bool) -> Option<usize> {
    (1..letters.len()).filter(|&at| letters[at - 1] == ' ' && letters[at].is_alphanumeric()).find(|&at| fits(&letters[at..].iter().collect::<String>()))
}

/// A name with the letters that were asked for in another colour.
fn marked(painter: &Painter, at: Pos2, hit: &Hit, typed: &str, size: f32, wide: f32, middle: bool) {
    let letters: Vec<char> = hit.name.chars().collect();
    let marks: Vec<(usize, usize)> = find::marks(&hit.name, typed).into_iter().collect();
    let near = |x: f32| motion::near(painter.ctx(), x);
    let line = |part: std::ops::Range<usize>, size: f32| {
        let mut job = inked(&letters, &marks, part, size);
        job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
        painter.layout_job(job)
    };
    let galley = line(0..letters.len(), size);
    if !middle || !galley.elided {
        let left = if middle { at.x - galley.size().x / 2.0 } else { at.x };
        painter.galley(pos2(near(left), near(at.y - galley.size().y / 2.0)), galley, TEXT);
        return;
    }
    // Too long for a tile: smaller, and on two lines.
    const HIGH: f32 = 13.5;
    let small = size - 1.0;
    let mut job = inked(&letters, &marks, 0..letters.len(), small);
    for section in &mut job.sections {
        section.format.line_height = Some(HIGH);
    }
    job.wrap = egui::text::TextWrapping { max_width: wide, max_rows: 2, break_anywhere: false, ..Default::default() };
    job.halign = egui::Align::Center;
    let both = painter.layout_job(job);
    if both.elided
        && let Some(last) = last_words(&letters, |words| layout(painter, words, bold(small), f32::INFINITY, TEXT).size().x <= wide)
    {
        // Still too long: its end matters more than its middle.
        for (row, part) in [0..last - 1, last..letters.len()].into_iter().enumerate() {
            let galley = line(part, small);
            painter.galley(pos2(near(at.x - galley.size().x / 2.0), near(at.y - 1.0 + (row as f32 - 0.5) * HIGH - galley.size().y / 2.0)), galley, TEXT);
        }
        return;
    }
    let top = near(at.y - both.size().y / 2.0 - 1.0);
    painter.galley(pos2(near(at.x), top), both, TEXT);
}

impl App {
    /// Empty, and with everything that can be found as it is now.
    pub(super) fn begin_find(&mut self) {
        self.page = Page::Find;
        (self.finder.typed, self.finder.shown, self.finder.at) = (String::new(), None, 0);
        self.finder.hits = Default::default();
        self.finder.opening = None;
        self.gather();
    }

    /// Gathers the names, unless that was done a moment ago. Until it's done the ones from before are used.
    pub(super) fn gather(&mut self) {
        if self.finder.making.is_some() || self.finder.since.is_some_and(|at| at.elapsed().as_secs() < STALE) {
            return;
        }
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.finder.making = Some(stop.clone());
        let everywhere = self.prefs.everywhere;
        self.aside(move |machine| {
            let index = Box::new(machine.index(everywhere, &stop));
            let played = machine.games().into_iter().map(|game| (game.app, game.last)).collect();
            News::Gathered(stop, (index, played))
        });
    }

    pub(super) fn gathered(&mut self, stop: &std::sync::atomic::AtomicBool, (index, played): (Box<Index>, HashMap<u32, u64>)) {
        // One that was stopped belongs to a choice that isn't there any more, also if it was done just before.
        if stop.load(Ordering::Relaxed) { return }
        (self.finder.index, self.finder.played, self.finder.making, self.finder.since, self.finder.shown) = (Some(index), played, None, Some(Instant::now()), None);
        self.machine.rest();
    }

    fn look_up(&mut self) {
        if self.finder.shown.as_ref() == Some(&self.finder.typed) {
            return;
        }
        let (parts, now) = (self.prefs.finds(), self.now());
        let only_apps = self.prefs.only_apps || !parts.contains(&find::Part::Files);
        let ctx = self.ctx.clone();
        let finder = &mut self.finder;
        let opening = finder.hits.0.is_empty() && finder.typed.is_empty();
        let before: HashSet<String> = finder.hits.0.iter().chain(&finder.hits.1).map(|hit| hit.target.id()).collect();
        if let Some(index) = &finder.index {
            // Without a tile there's room for two more rows.
            let trim = |(apps, mut rest): (Vec<Hit>, Vec<Hit>)| {
                rest.truncate(if apps.is_empty() { 6 } else { 4 });
                (apps, rest)
            };
            finder.hits = trim(if finder.typed.trim().is_empty() {
                index.first(&parts, &self.prefs.opened, &finder.played, if only_apps { (9, 0) } else { (3, 6) })
            } else {
                index.search(&finder.typed, &parts, &self.prefs.opened, now, (3, 6))
            });
            finder.new = (finder.hits.0.iter().chain(&finder.hits.1).map(|hit| hit.target.id()).filter(|id| !before.contains(id)).collect(), opening);
            if !finder.new.0.is_empty() {
                motion::begin(&ctx, arrived());
            }
        }
        if finder.shown.is_none() {
            finder.at = finder.at.min((finder.hits.0.len() + finder.hits.1.len()).saturating_sub(1));
        } else {
            finder.at = 0;
        }
        finder.shown = Some(finder.typed.clone());
    }

    pub(super) fn open_hit(&mut self, at: usize) {
        let Some(hit) = self.finder.hit(at).cloned() else { return };
        let id = hit.target.id();
        if self.finder.opening.replace(id.clone()) == Some(id) { return }
        self.aside(move |machine| {
            let end = machine.open(&hit.target);
            News::Opened(hit.target.id(), end)
        });
    }

    pub(super) fn opened_hit(&mut self, id: String, end: Result<(), String>) {
        self.finder.opening.take_if(|opening| *opening == id);
        match end {
            Ok(()) => {
                let now = self.now();
                self.prefs.count_opened(id, now);
                self.keep_prefs();
                self.sound(Sound::Done);
                if self.panel.is_none() && self.page == Page::Find {
                    self.close();
                }
            }
            Err(why) => {
                self.say_bad(why);
                // What isn't there any more shouldn't be found again.
                self.finder.since = None;
            }
        }
    }

    /// Another line, or another tile in the same one. The keys are taken before the field sees them.
    fn walk(&mut self, ctx: &egui::Context) -> bool {
        let (tiles, all) = (self.finder.hits.0.len(), self.finder.hits.0.len() + self.finder.hits.1.len());
        let pressed = |key: Key| ctx.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, key)) > 0;
        let at = self.finder.at;
        let on_tile = at < tiles;
        if pressed(Key::ArrowDown) {
            self.finder.at = if at + 3 < tiles { at + 3 } else if on_tile && all > tiles { tiles } else if on_tile { at } else { (at + 1).min(all.saturating_sub(1)) };
        }
        if pressed(Key::ArrowUp) {
            self.finder.at = if on_tile && at >= 3 { at - 3 } else if on_tile { at } else if at == tiles { 0 } else { at - 1 };
        }
        if pressed(Key::Tab) {
            self.finder.at = if at + 1 < all { at + 1 } else { 0 };
        }
        if on_tile && tiles > 1 {
            if pressed(Key::ArrowRight) {
                self.finder.at = (at + 1).min(tiles - 1);
            }
            if pressed(Key::ArrowLeft) {
                self.finder.at = at.saturating_sub(1);
            }
        }
        if self.finder.at != at {
            self.sound(Sound::Tick);
        }
        pressed(Key::Enter)
    }

    pub(super) fn find(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        let ctx = ui.ctx().clone();
        let area = sheet.shrink(MARGIN);
        let field = Rect::from_min_size(area.min, vec2(area.width(), FIELD));
        self.look_up();
        let enter_pressed = self.walk(&ctx);
        card(ui.painter(), field);
        draw(ui.painter(), field.left_center() + vec2(21.0, 0.0), Icon::Search, 17.0, 1.7, QUIET);
        let typing = !self.finder.typed.is_empty();
        let room = Rect::from_min_max(pos2(field.left() + 40.0, field.top()), pos2(field.right() - if typing { 38.0 } else { 12.0 }, field.bottom()));
        // It doesn't blink: that would draw everything again twice a second.
        ui.visuals_mut().text_cursor.blink = false;
        ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0, BLUE);
        // Before it's drawn, or what was typed until then would be lost.
        let id = Id::unique("find field");
        ui.memory_mut(|m| if m.focused() != Some(id) { m.request_focus(id) });
        let edit = egui::TextEdit::singleline(&mut self.finder.typed)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(medium(15.0))
            .text_color(TEXT)
            .char_limit(100)
            .desired_width(room.width())
            .align(egui::Align2::LEFT_CENTER);
        ui.put(room, edit);
        if !typing {
            write(ui.painter(), room.left_center() + vec2(4.0, 0.0), "Find anything", medium(15.0), room.width(), white(110));
        }
        if typing && icon_button(ui, field.right_center() - vec2(20.0, 0.0), 26.0, Icon::Cross, "Clear what’s typed").clicked() {
            self.finder.typed.clear();
        }
        self.look_up();

        let place = Rect::from_min_max(pos2(area.left(), field.bottom() + GAP), area.max);
        if self.finder.index.is_none() {
            spinner(ui, place.center() - vec2(0.0, 14.0), 30.0, TEXT);
            write_mid(ui.painter(), place.center() + vec2(0.0, 22.0), "Looking", medium(13.0), 200.0, QUIET);
            return;
        }
        let (apps, rest) = self.finder.hits.clone();
        if apps.is_empty() && rest.is_empty() {
            badge(ui.painter(), place.center() - vec2(0.0, 26.0), Icon::Search, GREY, 48.0);
            write_mid(ui.painter(), place.center() + vec2(0.0, 18.0), "Nothing found", bold(15.0), 250.0, TEXT);
            write_mid(ui.painter(), place.center() + vec2(0.0, 38.0), "Try a part of the name", medium(13.0), 250.0, QUIET);
            return;
        }
        let typed = self.finder.typed.clone();
        let mut pressed = enter_pressed.then_some(self.finder.at);
        // Fewer than three share the whole line, so that one doesn't stand there by itself.
        let across = apps.len().clamp(1, 3) as f32;
        let wide = (area.width() - (across - 1.0) * GAP) / across;
        // What's new comes in, and what was there already stays as it is, so typing doesn't make everything flicker.
        let gone = motion::run(&ctx, arrived(), 0.5);
        let new = self.finder.new.clone();
        let there = |n: usize, hit: &Hit| match gone {
            Some(gone) if new.0.contains(&hit.target.id()) => motion::ease(if new.1 { (gone - n as f32 * 0.02) / motion::SMOOTH } else { gone / motion::QUICK }),
            _ => 1.0,
        };
        for (at, hit) in apps.iter().enumerate() {
            let rect = Rect::from_min_size(place.min + vec2((at % 3) as f32 * (wide + GAP), (at / 3) as f32 * (TILES + GAP)), vec2(wide, TILES));
            let answer = press(ui, rect, Id::unique(("found app", at)), &hit.name);
            let come = there(at, hit);
            let rect = Rect::from_center_size(rect.center(), rect.size() * (0.92 + 0.08 * come));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(come);
            painter.rect_filled(rect, round(12.0), CARD);
            let on = motion::turn(&ctx, answer.id.with("on"), at == self.finder.at, motion::QUICK);
            glow(&painter, rect, 12.0, 30, on.max(0.45 * near(&ctx, &answer)));
            let logo = Rect::from_center_size(pos2(rect.center().x, rect.top() + 35.0), Vec2::splat(44.0));
            match self.face(&hit.target) {
                Some(face) if matches!(hit.target, Target::Game(_)) => game_cover(&painter, logo, logo.size(), round(12.0), &face, 1.0, 0.0),
                Some(face) => cover(&painter, logo.shrink(1.0), egui::CornerRadius::ZERO, &face.picture, Color32::WHITE),
                None => letter(&painter, logo, 12.0, &hit.name, own_colour(&hit.name)),
            }
            marked(&painter, pos2(rect.center().x, rect.bottom() - 19.0), hit, &typed, 12.5, wide - 12.0, true);
            if answer.clicked() {
                pressed = Some(at);
            }
        }
        let top = place.top() + if apps.is_empty() { 0.0 } else { TILES + 6.0 };
        let mut show = None;
        for (n, hit) in rest.iter().enumerate() {
            let at = apps.len() + n;
            let rect = Rect::from_min_size(pos2(area.left(), top + n as f32 * ROW), vec2(area.width(), ROW));
            let answer = press(ui, rect, Id::unique(("found", n)), &hit.name);
            let come = there(at, hit);
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(come);
            let painter = &painter;
            let on = motion::turn(&ctx, answer.id.with("on"), at == self.finder.at, motion::QUICK);
            // The button at its end lies over it, and takes the pointer from it.
            let over = ui.rect_contains_pointer(rect);
            glow(painter, rect.shrink2(vec2(0.0, 1.0)), 10.0, 26, on.max(if over { 0.45 } else { 0.45 * near(&ctx, &answer) }));
            let rect = rect.translate(vec2(0.0, motion::near(&ctx, 8.0 * (1.0 - come))));
            let (icon, colour) = look_of(hit);
            badge(painter, rect.left_center() + vec2(26.0, 0.0), icon, colour, 32.0);
            let path = hit.target.path().filter(|_| over || at == self.finder.at);
            let wide = rect.width() - 54.0 - if path.is_some() { 40.0 } else { 12.0 };
            marked(painter, rect.left_center() + vec2(54.0, -8.5), hit, &typed, 13.5, wide, false);
            write(painter, rect.left_center() + vec2(54.0, 9.5), &hit.below, medium(12.0), wide, QUIET);
            if let Some(path) = path {
                let middle = rect.right_center() - vec2(22.0, 0.0);
                let button = press(ui, Rect::from_center_size(middle, Vec2::splat(30.0)), Id::unique(("show found", n)), "Show in its folder");
                let lit = near(&ctx, &button);
                glow(ui.painter(), button.rect, 8.0, 26, lit);
                draw(ui.painter(), middle, Icon::Folder, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
                if button.clicked() {
                    show = Some(path.to_owned());
                }
            }
            if answer.clicked() {
                pressed = Some(at);
            }
        }
        if let Some(path) = show {
            self.machine.show(&path);
            self.close();
        } else if let Some(at) = pressed {
            self.open_hit(at);
        }
    }

    /// The logo of an app or the picture of a game. None until it's been found, or if it has none.
    pub(super) fn face(&mut self, target: &Target) -> Option<Face> {
        let id = target.id();
        if let Some(known) = self.logos.get(&id) {
            return known.clone();
        }
        self.logos.insert(id.clone(), None);
        let target = target.clone();
        // The biggest it's shown is on a tile of Backup.
        let wide = if self.ctx.pixels_per_point() > 1.5 { 1000 } else { 620 };
        self.aside(move |machine| {
            let face = machine.face(&target).map(|face| fitting(face, wide));
            News::Face(id, if let Target::Game(app) = target { Some(app) } else { None }, face)
        });
        None
    }
}
