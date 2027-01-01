//! The popup: a ring for each drive, what can go, and what starts along. Its menu, and the question before anything is cleared.

use super::*;

/// The line under the question, on whether it can be had back.
const SAYS: f32 = 16.0;
const RINGS: f32 = 156.0;
const ROW: f32 = 54.0;
const GAP: f32 = 8.0;
const OPTION: f32 = 42.0;
const BREAK: f32 = 13.0;
const LINE: f32 = 42.0;

#[derive(Clone, Copy)]
enum Choice {
    Update,
    Again,
    Window,
    Settings,
    Along,
    Quit,
}

const CHOICES: [Option<Choice>; 6] = [Some(Choice::Again), Some(Choice::Window), Some(Choice::Settings), None, Some(Choice::Along), Some(Choice::Quit)];

/// How many rings are beside each other.
fn across(many: usize) -> usize {
    match many {
        0 | 1 => 1,
        3 | 5.. => 3,
        _ => 2,
    }
}

/// The colours of the drives' rings. A drive that's nearly full is red whatever its own colour is.
pub(super) fn drive_colour(at: usize, space: &Space) -> Color32 {
    let left = space.free as f32 / space.total.max(1) as f32;
    if left < 0.06 { RED } else { [BLUE, VIOLET, TEAL, ORANGE, PINK, LEAF][at % 6] }
}

impl App {
    pub(super) fn whole(&self) -> Vec2 {
        let inside = match self.page {
            Page::Menu => {
                let offer = if notice::offer(&self.updates).is_some() { OPTION } else { 0.0 };
                offer + CHOICES.iter().map(|choice| if choice.is_some() { OPTION } else { BREAK }).sum::<f32>()
            }
            Page::News => notice::PAGE - 2.0 * MARGIN,
            Page::Main => {
                let many = self.spaces.len().clamp(1, 6);
                many.div_ceil(across(many)) as f32 * (RINGS + GAP) + 2.0 * ROW + GAP
            }
            Page::Find => find_page::high(),
            Page::Ask => 104.0 + SAYS + self.asked_about().len().max(1) as f32 * LINE + 8.0 + 14.0 + 38.0 + 4.0,
        };
        vec2(WIDTH, inside + 2.0 * MARGIN) + Vec2::splat(2.0 * ROOM)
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
        for (at, space) in spaces.iter().enumerate() {
            let corner = area.min + vec2((at % columns) as f32 * (wide + GAP), (at / columns) as f32 * (RINGS + GAP));
            let rect = Rect::from_min_size(corner, vec2(wide, RINGS));
            let name = format!("{}:", space.letter);
            let answer = press(ui, rect, Id::unique(("ring", space.letter)), &name);
            let painter = ui.painter();
            card(painter, rect);
            glow(painter, rect, 13.0, 13, near(&ctx, &answer));
            focused(painter, rect, 13.0, &answer);
            let middle = pos2(rect.center().x, rect.top() + 57.0);
            let part = space.used() as f32 / space.total.max(1) as f32;
            // Fills up each time the popup opens. There's no time to run back first.
            if self.unseen {
                motion::jump(&ctx, answer.id.with("full"), 0.0);
            }
            let opening = motion::follow(&ctx, answer.id.with("full"), if self.unseen { 0.0 } else { part }, 0.5);
            gauge(painter, middle, 36.5, 9.0, opening, drive_colour(at, space));
            write_mid(painter, middle, &name, bold(18.0), 60.0, TEXT);
            write_mid(painter, pos2(middle.x, rect.bottom() - 38.0), &kinds::size(if self.prefs.used { space.used() } else { space.free }), bold(14.5), wide - 12.0, TEXT);
            write_mid(painter, pos2(middle.x, rect.bottom() - 19.5), if self.prefs.used { "used" } else { "free" }, medium(12.5), wide - 12.0, QUIET);
            if answer.clicked() {
                self.open_window(window::Section::Drives, Some(space.letter));
            }
        }
        let wide = (area.width() - GAP) / 2.0;
        let row = |at: usize| Rect::from_min_size(pos2(area.left() + (at % 2) as f32 * (wide + GAP), area.bottom() - if at < 2 { 2.0 * ROW + GAP } else { ROW }), vec2(wide, ROW));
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
            sparks(ui.painter(), row(0).left_center() + vec2(24.0, 0.0), gone / 0.75);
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
        let keys = if works { self.prefs.keys.name().replace(" + ", " ") } else { "Apps and files".into() };
        if tile(ui, row(2), Icon::Search, BLUE, "Find", &keys) {
            self.begin_find();
        }
        if tile(ui, row(3), Icon::Shield, TEAL, "Backup", &self.backup_words()) {
            self.open_window(window::Section::Backup, None);
        }
    }

    /// Whether what's picked can be had back.
    pub(super) fn what_goes(&self) -> &'static str {
        let own = Junk::ALL.into_iter().any(|junk| !junk.safe() && self.is_picked(junk));
        if own { "Your own files go to the Recycle Bin" } else { "This can’t be undone" }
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
        let mut top = sheet.top() + MARGIN;
        let offer = notice::offer(&self.updates);
        for choice in offer.is_some().then_some(Some(Choice::Update)).into_iter().chain(CHOICES) {
            let Some(choice) = choice else {
                let y = motion::near(ui.ctx(), top + BREAK / 2.0) + 0.5 / ui.ctx().pixels_per_point();
                ui.painter().hline(sheet.left() + 18.0..=sheet.right() - 18.0, y, Stroke::new(1.0, white(20)));
                top += BREAK;
                continue;
            };
            let rect = Rect::from_min_size(pos2(sheet.left() + MARGIN, top), vec2(WIDTH - 2.0 * MARGIN, OPTION));
            top += OPTION;
            let (icon, words, on) = match choice {
                Choice::Update => (Icon::Get, offer.as_deref().unwrap_or_default(), None),
                Choice::Again => (Icon::Again, "Look again", None),
                Choice::Window => (Icon::Drive, "Open Tidy", None),
                Choice::Settings => (Icon::Sliders, "Settings", None),
                Choice::Along => (Icon::Windows, "Start with Windows", Some(self.along)),
                Choice::Quit => (Icon::Power, "Quit Tidy", None),
            };
            let answer = press(ui, rect, Id::unique(("choice", words)), words);
            glow(ui.painter(), rect, 10.0, 18, near(ui.ctx(), &answer));
            focused(ui.painter(), rect, 10.0, &answer);
            sign(ui.painter(), rect.left_center() + vec2(23.0, 0.0), icon, 18.0, ICON);
            write(ui.painter(), rect.left_center() + vec2(48.0, 0.0), words, bold(14.5), 180.0, TEXT);
            if let Some(on) = on {
                toggle(ui, rect.right_center() - vec2(27.0, 0.0), answer.id, on);
            }
            if !answer.clicked() {
                continue;
            }
            match choice {
                Choice::Update => {
                    self.updates.get();
                    self.page = Page::News;
                    platform::left_menu();
                }
                Choice::Again => {
                    self.looks.clear();
                    self.newer.clear();
                    self.looked.clear();
                    self.stop_readying();
                    self.get_ready();
                    self.closer.twins.clear();
                    self.refresh(true);
                    self.page = Page::Main;
                    platform::left_menu();
                }
                Choice::Window => {
                    let first = match self.prefs.first {
                        First::Drives => window::Section::Drives,
                        First::Clean => window::Section::Clean,
                        First::Apps => window::Section::Apps,
                        First::Startup => window::Section::Startup,
                        First::Backup => window::Section::Backup,
                    };
                    self.open_window(first, None);
                }
                Choice::Settings => self.open_window(window::Section::Settings, None),
                Choice::Along => self.flip_along(),
                Choice::Quit => self.quit(),
            }
        }
    }
}

/// One of the four at the bottom. True if it was pressed.
fn tile(ui: &egui::Ui, rect: Rect, icon: Icon, colour: Color32, name: &str, words: &str) -> bool {
    let answer = press(ui, rect, Id::unique(("tile", name)), name);
    let painter = ui.painter();
    painter.rect_filled(rect, round(12.0), CARD);
    glow(painter, rect, 12.0, 13, near(ui.ctx(), &answer));
    focused(painter, rect, 12.0, &answer);
    badge(painter, rect.left_center() + vec2(24.0, 0.0), icon, colour, 28.0);
    let left = rect.left_center() + vec2(47.0, 0.0);
    write(painter, left - vec2(0.0, 8.5), name, bold(13.5), rect.width() - 54.0, TEXT);
    if words.is_empty() {
        spinner(ui, left + vec2(6.0, 9.0), 12.0, QUIET);
    } else {
        write(painter, left + vec2(0.0, 9.0), words, medium(12.0), rect.width() - 54.0, QUIET);
    }
    answer.clicked()
}
