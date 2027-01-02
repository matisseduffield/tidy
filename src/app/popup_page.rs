//! The popup: a ring for each drive, what can go, and what starts along. Its menu, and the question before anything is cleared.

use super::*;
use popup::pull::Limits;

/// The line under the question, on whether it can be had back.
const SAYS: f32 = 16.0;
const RINGS: f32 = 156.0;
/// How much higher a ring's card gets, and how wide it is at least, in a popup that's pulled to another size.
const TALLER: f32 = 64.0;
const RING_WIDE: f32 = 136.0;
pub(super) const WIDEST: f32 = 600.0;
/// Clean up and Startup, and the long one below them.
const TILE: f32 = 62.0;
const LONG: f32 = 48.0;
const GAP: f32 = 8.0;
const LINE: f32 = 42.0;

const MENU: [Choice; 2] = [Choice::Settings, Choice::Quit];

/// How many rings are beside each other.
fn across(many: usize) -> usize {
    let itself = match many {
        0 | 1 => 1,
        3 | 5.. => 3,
        _ => 2,
    };
    let fit = ((pull::wide() - 2.0 * MARGIN + GAP) / (RING_WIDE + GAP)) as usize;
    itself.max(fit.min(many))
}

/// How high the popup's first page is by itself, and how many lines of rings are on it.
fn itself(many: usize) -> (f32, usize) {
    let lines = many.div_ceil(across(many));
    (lines as f32 * (RINGS + GAP) + TILE + GAP + LONG + 2.0 * MARGIN, lines)
}

/// The colours of the drives' rings. A drive that's nearly full is red whatever its own colour is.
pub(super) fn drive_colour(at: usize, space: &Space) -> Color32 {
    let left = space.free as f32 / space.total.max(1) as f32;
    if left < 0.06 { RED } else { [BLUE, VIOLET, TEAL, ORANGE, PINK, LEAF][at % 6] }
}

impl App {
    /// Whether what's there now goes by the size someone pulled the popup to.
    pub(super) fn is_pulled(&self) -> bool {
        self.page == Page::Main && self.panel.is_none()
    }

    pub(super) fn limits(&self) -> Option<Limits> {
        let many = self.spaces.len().clamp(1, 6);
        let (itself, lines) = itself(many);
        // Two rings in more than this would be lost in it.
        let wide = if many > 2 { WIDEST } else { 480.0 };
        self.is_pulled().then(|| Limits { least: vec2(WIDTH, itself), most: vec2(wide, itself + lines as f32 * TALLER) })
    }

    pub(super) fn whole(&self) -> Vec2 {
        let inside = match self.page {
            Page::Menu => return menu::size(&MENU, &self.updates) + Vec2::splat(2.0 * ROOM),
            Page::News => notice::PAGE - 2.0 * MARGIN,
            Page::Main => {
                let (itself, lines) = itself(self.spaces.len().clamp(1, 6));
                pull::high(itself, itself + lines as f32 * TALLER) - 2.0 * MARGIN
            }
            Page::Find => find_page::high(),
            Page::Ask => 104.0 + SAYS + self.asked_about().len().max(1) as f32 * LINE + 8.0 + 14.0 + 38.0 + 4.0,
        };
        vec2(pull::wide(), inside + 2.0 * MARGIN) + Vec2::splat(2.0 * ROOM)
    }

    /// What's worth asking about here. The rest is in the window.
    fn asked_about(&self) -> Vec<Junk> {
        Junk::ALL.into_iter().filter(|junk| self.is_picked(*junk) || self.heap(*junk) > 0 && junk.safe()).collect()
    }

    pub(super) fn main(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        let area = sheet.shrink(MARGIN);
        let ctx = ui.ctx().clone();
        let spaces: Vec<Space> = self.spaces.iter().take(6).cloned().collect();
        let columns = across(spaces.len());
        let wide = (area.width() - GAP * (columns - 1) as f32) / columns as f32;
        let (itself, lines) = itself(self.spaces.len().clamp(1, 6));
        let high = RINGS + (sheet.height() - itself).max(0.0) / lines as f32;
        // The ring takes what's there, as long as it's round.
        let big = (1.0 + (high - RINGS) / 73.0).min(((wide - 40.0) / 73.0).max(1.0));
        for (at, space) in spaces.iter().enumerate() {
            let corner = area.min + vec2((at % columns) as f32 * (wide + GAP), (at / columns) as f32 * (high + GAP));
            let rect = Rect::from_min_size(corner, vec2(wide, high));
            let name = space.called();
            let answer = press(ui, rect, Id::unique(("ring", space.letter)), &name);
            let painter = ui.painter();
            card(painter, rect);
            glow(painter, rect, 13.0, 13, near(&ctx, &answer));
            focused(painter, rect, 13.0, &answer);
            let middle = pos2(rect.center().x, rect.top() + 57.0 + (high - RINGS) / 2.0);
            let part = space.used() as f32 / space.total.max(1) as f32;
            // Fills up each time the popup opens. There's no time to run back first.
            if self.unseen {
                motion::jump(&ctx, answer.id.with("full"), 0.0);
            }
            let opening = motion::follow(&ctx, answer.id.with("full"), if self.unseen { 0.0 } else { part }, 0.5);
            gauge(painter, middle, 36.5 * big, 9.0 * big.sqrt(), opening, drive_colour(at, space));
            // On Linux drives have names, not letters.
            let high = match name.chars().count() { ..=3 => 18.0, ..=7 => 14.0, _ => 11.5 };
            write_mid(painter, middle, &name, bold(high * big), 60.0 * big, TEXT);
            write_mid(painter, pos2(middle.x, rect.bottom() - 38.0), &kinds::size(if self.prefs.used { space.used() } else { space.free }), bold(14.5), wide - 12.0, TEXT);
            let words = if self.prefs.used { "used" } else { "free" };
            // Of how much it is, once there's room to say that.
            let words = if wide >= 165.0 { format!("{words} of {}", kinds::size(space.total)) } else { words.to_owned() };
            write_mid(painter, pos2(middle.x, rect.bottom() - 19.5), &words, medium(12.5), wide - 12.0, QUIET);
            if answer.clicked() {
                self.open_window(window::Section::Drives, Some(space.letter));
            }
        }
        let wide = (area.width() - GAP) / 2.0;
        let row = |at: usize| Rect::from_min_size(pos2(area.left() + at as f32 * (wide + GAP), area.bottom() - LONG - GAP - TILE), vec2(wide, TILE));
        let below = Rect::from_min_max(pos2(area.left(), area.bottom() - LONG), area.max);
        let size = self.picked_size();
        let words = match self.known.0 {
            _ if self.clearing => "Clearing".into(),
            false => String::new(),
            true if size == 0 => "All clean".into(),
            true => kinds::size(counting(&ctx, "popup", size)),
        };
        if tile(ui, row(0), Icon::Sparkles, GREEN, "Clean up", &words) && !self.clearing {
            if self.asked_about().is_empty() { self.open_window(window::Section::Clean, None) } else { self.page = Page::Ask }
        }
        if let Some(gone) = motion::run(&ctx, cleared(), 0.75) {
            sparks(ui.painter(), drawn(row(0)), gone / 0.75);
        }
        let on = self.starts.iter().filter(|start| start.on);
        let heavy = on.clone().filter(|start| start.weight == Some(Weight::Heavy)).count();
        let words = match heavy {
            _ if !self.known.1 => String::new(),
            0 => match on.count() {
                1 => "1 app".into(),
                many => format!("{many} apps"),
            },
            1 => "1 heavy app".into(),
            _ => format!("{heavy} heavy apps"),
        };
        if tile(ui, row(1), Icon::Rocket, ORANGE, "Startup", &words) {
            self.open_window(window::Section::Startup, None);
        }
        // Another program may have those keys, and then they'd do nothing here.
        let works = self.prefs.keys != tidy::prefs::Keys::None && !platform::keys_taken();
        let keys: Vec<&str> = if works { self.prefs.keys.name().split(" + ").collect() } else { vec![] };
        if find_tile(ui, below, &keys) {
            self.begin_find();
        }
    }

    /// Whether what's picked can be had back.
    pub(super) fn what_goes(&self) -> &'static str {
        let own = Junk::ALL.into_iter().any(|junk| !junk.safe() && self.is_picked(junk));
        if own { popup::here("Your own files go to the Recycle Bin", "Your own files go to the trash") } else { "This can’t be undone" }
    }

    pub(super) fn ask(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        let ctx = ui.ctx().clone();
        let area = sheet.shrink(MARGIN + 4.0);
        let size = self.picked_size();
        badge(ui.painter(), pos2(area.center().x, area.top() + 32.0), Icon::Sparkles, GREEN, 48.0);
        let words = if size == 0 { "Clear nothing?".into() } else { format!("Clear {}?", kinds::size(counting(&ctx, "ask", size))) };
        write_mid(ui.painter(), pos2(area.center().x, area.top() + 78.0), &words, bold(16.5), area.width(), TEXT);
        write_mid(ui.painter(), pos2(area.center().x, area.top() + 99.0), self.what_goes(), medium(13.0), area.width(), QUIET);
        let about = self.asked_about();
        if icon_button(ui, pos2(area.right() - 13.0, area.top() + 13.0), 30.0, Icon::Files, "See the files").clicked() {
            let first = about.iter().copied().find(|junk| self.is_picked(*junk)).or(about.first().copied());
            self.open_window(window::Section::Clean, None);
            if let Some(panel) = &mut self.panel { panel.junk = first }
            return;
        }
        let list = Rect::from_min_size(area.min + vec2(0.0, 100.0 + SAYS), vec2(area.width(), about.len() as f32 * LINE + 8.0));
        card(ui.painter(), list);
        for (at, junk) in about.into_iter().enumerate() {
            let rect = Rect::from_min_size(list.min + vec2(0.0, 4.0 + at as f32 * LINE), vec2(list.width(), LINE));
            let answer = press(ui, rect, Id::unique(("asked", junk)), junk.name());
            let painter = ui.painter();
            glow(painter, rect.shrink2(vec2(4.0, 1.0)), 9.0, 12, near(&ctx, &answer));
            focused(painter, rect.shrink2(vec2(4.0, 1.0)), 9.0, &answer);
            let (icon, colour) = junk_look(junk);
            badge(painter, rect.left_center() + vec2(24.0, 0.0), icon, colour, 26.0);
            write(painter, rect.left_center() + vec2(48.0, 0.0), junk.name(), bold(14.0), 130.0, TEXT);
            let share = self.share(junk);
            clean_page::some_tick(&ctx, painter, rect.right_center() - vec2(20.0, 0.0), 18.0, answer.id, share.going > 0, share.part);
            write_to(painter, rect.right_center() - vec2(38.0, 0.0), &kinds::size(if share.going > 0 { share.going } else { share.offered }), medium(13.0), 80.0, QUIET);
            if answer.clicked() { self.flip_junk(junk); }
        }
        let wide = (area.width() - GAP) / 2.0;
        let place = |at: usize| Rect::from_min_size(pos2(area.left() + at as f32 * (wide + GAP), area.bottom() - 36.0), vec2(wide, 36.0));
        if button(ui, place(0), Id::unique("no"), "Cancel", None, Kind::Quiet, true) {
            self.page = Page::Main;
        }
        if hold(ui, place(1), Id::unique("yes"), window::CLEAR, Kind::Main, self.held_heaps(), size > 0).0 {
            self.clear();
            self.page = Page::Main;
        }
    }

    pub(super) fn menu(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        match menu::draw(ui, sheet, &MENU, &self.updates) {
            None => {}
            Some(menu::Pressed::Update) => {
                self.page = Page::News;
                platform::left_menu();
            }
            Some(menu::Pressed::Of(Choice::Quit)) => self.quit(),
            Some(menu::Pressed::Of(_)) => self.open_window(window::Section::Settings, None),
        }
    }
}

/// Where the drawing of a tile is.
fn drawn(rect: Rect) -> Pos2 { rect.right_center() - vec2(27.0, 0.0) }

/// A button in a deep colour, lit from the top right like the tiles on the map. Also gives back how much it's pointed at.
fn lit(ui: &egui::Ui, rect: Rect, colour: Color32, name: &str) -> (bool, f32) {
    let answer = press(ui, rect, Id::unique(("tile", name)), name);
    let near = near(ui.ctx(), &answer);
    map_art::ground(ui.painter(), rect, 13.0, colour, 1.0);
    // More of its own colour: white would make it grey.
    let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.94 + 0.06 * near, 0.84 + 0.16 * near));
    ui.painter().rect_filled(grown, round(13.0), colour.gamma_multiply(0.20 * near));
    focused(ui.painter(), rect, 13.0, &answer);
    (answer.clicked(), near)
}

/// One of the two below the rings. True if it was pressed.
fn tile(ui: &egui::Ui, rect: Rect, icon: Icon, colour: Color32, name: &str, words: &str) -> bool {
    let (pressed, near) = lit(ui, rect, colour, name);
    let painter = ui.painter();
    draw(painter, drawn(rect), icon, 29.0 + 2.0 * near, 1.35, bright(colour));
    let (left, wide) = (rect.left_center() + vec2(13.0, 0.0), rect.width() - 57.0);
    write(painter, left - vec2(0.0, 9.0), name, bold(14.0), wide, TEXT);
    if words.is_empty() {
        spinner(ui, left + vec2(6.0, 10.0), 12.0, white(176));
    } else {
        write(painter, left + vec2(0.0, 9.5), words, medium(12.0), wide, white(176));
    }
    pressed
}

/// The long one at the bottom, with the keys that do the same from anywhere.
fn find_tile(ui: &egui::Ui, rect: Rect, keys: &[&str]) -> bool {
    let (pressed, near) = lit(ui, rect, BLUE, "Find");
    let painter = ui.painter();
    draw(painter, rect.left_center() + vec2(24.0, 0.0), Icon::Search, 21.0 + 1.5 * near, 1.6, bright(BLUE));
    let mut right = rect.right() - 12.0;
    for key in keys.iter().rev() {
        let wide = layout(painter, key, medium(11.5), 80.0, TEXT).size().x + 13.0;
        let cap = Rect::from_min_max(pos2(right - wide, rect.center().y - 10.5), pos2(right, rect.center().y + 10.5));
        painter.rect_filled(cap, round(6.0), Color32::from_black_alpha(84));
        write_mid(painter, cap.center(), key, medium(11.5), 80.0, white(190));
        right = cap.left() - 4.0;
    }
    let left = rect.left() + 45.0;
    write(painter, pos2(left, rect.center().y), "Find anything", bold(14.0), right - 4.0 - left, TEXT);
    pressed
}
