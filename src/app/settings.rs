//! The page with the settings, and what's looked out for while nobody's looking.

use super::*;
use tidy::{backup::To, find::Part, prefs::{Keys, Often, Shown}};
use panes::{End, Panes, Rows, across, keys, keys_width};
use window::{EDGE, TOP, rolled, title};

/// How far the wheel goes.
const STEP: f32 = 48.0;
/// What can go is only added up once a day for this, as that means going through every temporary file.
const DAY: u64 = 86_400;

/// What a look round found, as far as it was wanted.
pub struct Found {
    pub spaces: Vec<Space>,
    pub starts: Option<Vec<Start>>,
    /// How much of what nobody misses can go.
    pub can_go: Option<u64>,
}

/// Two days, a week, three months.
pub(super) fn days(many: u32) -> String {
    let (many, what) = match many {
        365.. => (many / 365, "year"),
        30.. => (many / 30, "month"),
        7 | 14 | 21 | 28 => (many / 7, "week"),
        _ => (many, "day"),
    };
    format!("{many} {what}{}", if many == 1 { "" } else { "s" })
}

pub(super) trait Viewed { fn view(self) -> closer_page::View; }
impl Viewed for Shown {
    fn view(self) -> closer_page::View { closer_page::View::WHOLE[self as usize] }
}

/// Which of these was pressed, unless it already was the one.
fn choose<T: Copy + PartialEq>(rows: &mut Rows, icon: Icon, words: &str, all: &[(T, &str)], now: T) -> Option<T> {
    let names: Vec<&str> = all.iter().map(|(_, name)| *name).collect();
    // Something else can only come from a file that was changed by hand. Then none is lit.
    let on = all.iter().position(|(value, _)| *value == now);
    rows.choose(icon, words, &names, on).filter(|at| Some(*at) != on).map(|at| all[at].0)
}

/// Which button of a row was pressed. They're next to each other, beside its words or below them.
fn buttons(rows: &mut Rows, icon: Icon, words: &str, does: &[&str]) -> Option<usize> {
    let wides: Vec<f32> = does.iter().map(|name| button_width(rows.ui(), name, false)).collect();
    let all = wides.iter().sum::<f32>() + 8.0 * (does.len() - 1) as f32;
    let (place, ui) = (rows.action(icon, words, all), rows.ui());
    // Below the words they're all as wide.
    let below = across(place, does.len());
    let is_below = place.width() > all + 1.0;
    let (mut left, mut pressed) = (place.left(), None);
    for (at, (name, wide)) in does.iter().zip(wides).enumerate() {
        let rect = if is_below { below(at) } else { Rect::from_min_size(pos2(left, place.top()), vec2(wide, place.height())) };
        left += wide + 8.0;
        if button(ui, rect, Id::unique(("setting", words, at)), name, None, Kind::Quiet, true) {
            pressed = Some(at);
        }
    }
    pressed
}

/// A folder can have any name, and there are others beside it. This is as much of each as there's room for.
fn short(painter: &Painter, names: Vec<String>) -> Vec<String> {
    const ROOM: f32 = 268.0;
    let cut = |name: &String, most: usize| if name.chars().count() <= most { name.clone() } else { name.chars().take(most - 1).chain(['…']).collect() };
    for most in (4..=20).rev() {
        let all: Vec<String> = names.iter().map(|name| cut(name, most)).collect();
        if all.iter().map(|name| layout(painter, name, bold(12.5), f32::INFINITY, TEXT).size().x.ceil() + 10.0).sum::<f32>() <= ROOM {
            return all;
        }
    }
    names.iter().map(|name| cut(name, 3)).collect()
}

/// Words below a row that can each be on or off. Gives back what was pressed.
fn chips(rows: &mut Rows, icon: Icon, words: &str, all: &[(&str, bool)]) -> Option<usize> {
    rows.bare(icon, words);
    let (room, ui) = (rows.room(38.0), rows.ui());
    let place = across(room.with_max_y(room.top() + 30.0), all.len());
    let mut pressed = None;
    for (at, (word, on)) in all.iter().enumerate() {
        let rect = place(at);
        let answer = press(ui, rect, Id::unique(("chip", words, at)), word);
        let there = motion::turn(ui.ctx(), answer.id.with("on"), *on, motion::QUICK);
        ui.painter().rect_filled(rect, round(15.0), Color32::from_black_alpha(90).lerp_to_gamma(BLUE, there));
        glow(ui.painter(), rect, 15.0, 18, near(ui.ctx(), &answer));
        focused(ui.painter(), rect, 15.0, &answer);
        write_mid(ui.painter(), rect.center(), word, bold(12.5), rect.width(), QUIET.lerp_to_gamma(TEXT, there));
        if answer.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}

/// Each way to open Find on a tile of its own, drawn as the keys it is. Gives back what was pressed.
fn key_tiles(rows: &mut Rows, now: Keys) -> Option<Keys> {
    let (room, ui) = (rows.room(92.0), rows.ui());
    let mut pressed = None;
    for (at, which) in [Keys::None, Keys::AltSpace, Keys::CtrlSpace, Keys::WinAltSpace].into_iter().enumerate() {
        let line = Rect::from_min_size(room.min + vec2(0.0, (at / 2) as f32 * 44.0), vec2(room.width(), 36.0));
        let rect = across(line, 2)(at % 2);
        let answer = press(ui, rect, Id::unique(("find with", at)), which.name());
        let on = motion::turn(ui.ctx(), answer.id.with("on"), which == now, motion::QUICK);
        let painter = ui.painter();
        painter.rect_filled(rect, round(10.0), Color32::from_rgb(0x2A, 0x2E, 0x31).lerp_to_gamma(Color32::from_rgb(0x1F, 0x2B, 0x40), on));
        glow(painter, rect, 10.0, 10, near(ui.ctx(), &answer) * (1.0 - on));
        painter.rect_stroke(rect, round(10.0), Stroke::new(1.5, BLUE.gamma_multiply(on)), egui::StrokeKind::Inside);
        focused(painter, rect, 10.0, &answer);
        if which == Keys::None {
            write_mid(painter, rect.center(), which.name(), bold(12.5), rect.width(), TEXT);
        } else {
            keys(painter, rect.center() + vec2(keys_width(painter, which.name()) / 2.0, 0.0), which.name(), TEXT);
        }
        if answer.clicked() && which != now {
            pressed = Some(which);
        }
    }
    pressed
}

/// At the right of a group's name.
fn by_itself(rows: &mut Rows) {
    let room = rows.room(0.0);
    write_to(rows.ui().painter(), pos2(room.right() - 2.0, room.top() - 15.0), "Nothing goes by itself", medium(12.5), 200.0, GREEN);
}

/// A row that says what something is, and can't be pressed.
fn under(rows: &mut Rows, icon: Icon, words: &str, under: &str) {
    let mut ui = part(rows.ui(), rows.ui().clip_rect());
    ui.disable();
    rows.line(icon, words, Some((under, QUIET)), End::Own("", 0.0));
}

/// Words to choose from, below a row and as wide as the group.
fn below<T: Copy + PartialEq>(rows: &mut Rows, name: &str, all: &[(T, &str)], now: T) -> Option<T> {
    let (room, ui) = (rows.room(38.0), rows.ui());
    let track = Rect::from_min_max(room.min + vec2(1.0, 0.0), pos2(room.right() - 1.0, room.top() + 28.0));
    ui.painter().rect_filled(track, round(9.0), Color32::from_black_alpha(90));
    let sizes: Vec<f32> = all.iter().map(|(_, word)| layout(ui.painter(), word, bold(12.5), f32::INFINITY, TEXT).size().x.ceil()).collect();
    let around = (track.width() - 6.0 - sizes.iter().sum::<f32>()) / all.len() as f32;
    let (mut left, mut pressed) = (track.left() + 3.0, None);
    for ((value, word), size) in all.iter().zip(sizes) {
        let rect = Rect::from_min_size(pos2(left, track.top() + 3.0), vec2(size + around, 22.0));
        left += size + around;
        let answer = ui.interact(rect, Id::unique(("below", name, *word)), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *value == now, format!("{name} {word}")));
        let on = motion::turn(ui.ctx(), answer.id.with("on"), *value == now, motion::QUICK);
        if on > 0.0 { ui.painter().rect_filled(Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * on)), round(7.0), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(on)); }
        focused(ui.painter(), rect, 7.0, &answer);
        write_mid(ui.painter(), rect.center(), word, bold(12.5), rect.width(), QUIET.lerp_to_gamma(TEXT, on.max(near(ui.ctx(), &answer))));
        if answer.clicked() && *value != now { pressed = Some(*value) }
    }
    pressed
}

/// How high the page was the last time.
fn tall() -> Id {
    Id::unique("settings tall")
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &egui::Ui, room: Rect) {
        title(ui, room, "Settings");
        let before = self.prefs.clone();
        let list = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.right(), WINDOW.y - EDGE));
        let high = ui.data(|data| data.get_temp::<f32>(tall())).unwrap_or(0.0);
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, list, high, STEP);
        let inside = part(ui, list);
        // It comes up to its place.
        let late = motion::near(ui.ctx(), 16.0 * (1.0 - enter(self.entering, 1)));
        let mut panes = Panes::new(&inside, room, TOP - at + late);
        self.own_groups(&mut panes);
        self.find_group(&mut panes);
        self.clean_groups(&mut panes);
        self.copies_group(&mut panes);
        self.last_groups(&mut panes);
        let now = panes.bottom() - (TOP - at + late);
        ui.data_mut(|data| data.insert_temp(tall(), now));
        if now != high {
            // What's asked about resetting comes at the very end, and is gone along with.
            if now > high && high > 0.0
                && let Some(panel) = self.panel.as_mut().filter(|panel| panel.sure)
            {
                panel.scroll += now - high;
            }
            ui.ctx().request_repaint();
        }
        // Beside the cards, so not a part of the list.
        scroll_bar(ui.painter(), list.translate(vec2(12.0, 0.0)), now, at);

        if self.prefs != before {
            self.sound(Sound::Tick);
            self.keep_prefs();
            self.watch();
            if self.prefs.twins_from != before.twins_from {
                self.closer.stop();
                self.closer.twins.clear();
            }
            if self.prefs.untouched_days != before.untouched_days || self.prefs.twins_from != before.twins_from {
                for letter in self.looks.keys().copied().collect::<Vec<_>>() { self.add_up(letter) }
            }
            let counts = |prefs: &Prefs| (prefs.usb, prefs.rest_days, prefs.old_days, prefs.bin_days);
            if counts(&self.prefs) != counts(&before) {
                if self.prefs.rules() != before.rules() {
                    // Until it's known, nothing can be cleared that the new ones would leave alone.
                    self.forget_heaps();
                    self.weigh_up();
                    self.known.0 = false;
                }
                self.recount();
            }
        }
    }

    fn own_groups(&mut self, panes: &mut Panes) {
        panes.left("Tidy", |rows| {
            if rows.switch(if cfg!(windows) { Icon::Windows } else { Icon::Power }, popup::here("Start with Windows", "Start when I sign in"), &mut { self.along }) {
                self.flip_along();
            }
            if let Some(loud) = choose(rows, Icon::Speaker, "Sounds", &[(0, "Off"), (35, "Soft"), (80, "Normal")], self.prefs.sounds) {
                self.prefs.sounds = loud;
            }
            if rows.switch(Icon::Video, "Animations", &mut { !self.prefs.still }) {
                self.prefs.still = !self.prefs.still;
                motion::settle(self.prefs.still);
            }
        });
        panes.right("Drives", |rows| {
            if let Some(shown) = choose(rows, Icon::Drive, "Show as", &[(Shown::Map, "Map"), (Shown::Folders, "Folders"), (Shown::Kinds, "Kinds")], self.prefs.drives_on) {
                self.prefs.drives_on = shown;
            }
            if let Some(used) = choose(rows, Icon::Drive, "Rings show", &[(false, "Free"), (true, "Used")], self.prefs.used) {
                self.prefs.used = used;
            }
            rows.switch(Icon::Stick, "USB drives", &mut self.prefs.usb);
            if rows.switch(Icon::Photo, "Keep maps ready", &mut self.prefs.keep_maps) {
                self.get_ready();
            }
            if let Some(speed) = choose(rows, Icon::Apps, "Map speed", &[(Speed::Gentle, "Gently"), (Speed::Normal, "Normal"), (Speed::Fast, "Fast")], self.prefs.speed) {
                self.prefs.speed = speed;
            }
        });
    }

    fn find_group(&mut self, panes: &mut Panes) {
        panes.left("Find", |rows| {
            let taken = self.prefs.keys != Keys::None && platform::keys_taken();
            rows.bare(Icon::Search, if taken { "Those keys are taken" } else { "Open Find with" });
            if let Some(keys) = key_tiles(rows, self.prefs.keys) {
                self.prefs.keys = keys;
                platform::listen_for(keys.codes());
                // Whether they were free is known in a moment.
                rows.ui().ctx().request_repaint_after(Duration::from_millis(150));
            }
            let parts = [(Part::Apps, "Apps"), (Part::Files, "Files"), (Part::Settings, "Settings")];
            if let Some(at) = chips(rows, Icon::Apps, "Look for", &parts.map(|(part, name)| (name, !self.prefs.unfound.contains(&part)))) {
                let part = parts[at].0;
                if self.prefs.unfound.contains(&part) {
                    self.prefs.unfound.retain(|other| *other != part);
                } else if self.prefs.unfound.len() < 2 {
                    self.prefs.unfound.push(part);
                } else {
                    self.say("One has to stay");
                }
            }
            if let Some(everywhere) = choose(rows, Icon::Folder, "Look in", &[(false, "My folders"), (true, "All drives")], self.prefs.everywhere) {
                self.prefs.everywhere = everywhere;
                self.finder.forget();
            }
            if let Some(only) = choose(rows, Icon::Clock, "Before you type, show", &[(false, "Apps and files"), (true, "Only apps")], self.prefs.only_apps) {
                self.prefs.only_apps = only;
            }
            if buttons(rows, Icon::Search, "What you opened", &["Forget"]).is_some() {
                self.prefs.opened.clear();
                self.say("Forgotten");
            }
        });
    }

    /// Whether one of those that nobody misses is ticked from the start.
    fn flip_safe(&mut self, junk: Junk) {
        if self.prefs.picks(junk) {
            self.prefs.unpicked.push(junk);
            self.picked.remove(&junk);
        } else {
            self.prefs.unpicked.retain(|other| *other != junk);
            self.picked.insert(junk);
        }
        self.weigh_up();
    }

    fn forget_sizes(&mut self, rows: &mut Rows) {
        if buttons(rows, Icon::Grew, "Remembered sizes", &["Forget"]).is_some() {
            tidy::grew::forget(&self.folder);
            self.looks.values_mut().for_each(|look| look.days.clear());
            self.say("Forgotten");
        }
    }

    /// A row for each thing, called what it's called on its own page. Someone read these as what Tidy deletes by itself, so they say what's
    /// only offered, and which files that is.
    fn clean_groups(&mut self, panes: &mut Panes) {
        panes.right("Clean up", |rows| {
            by_itself(rows);
            let ticked = |app: &mut Self, rows: &mut Rows, junk: Junk, under: Option<&str>| {
                let on = app.prefs.picks(junk);
                let (answer, rect) = rows.line(junk_look(junk).0, junk.name(), under.map(|under| (under, QUIET)), End::Own(if on { "ticked for you" } else { "not ticked" }, 22.0));
                tick(rows.ui().ctx(), rows.ui().painter(), rect.right_center() - vec2(24.0, 0.0), 21.0, answer.id, on);
                if answer.clicked() { app.flip_safe(junk) }
            };
            ticked(self, rows, Junk::Bin, Some(&if self.prefs.bin_days == 0 { "All of it".into() } else { format!("Deleted over {} ago", days(self.prefs.bin_days)) }));
            if let Some(days) = below(rows, popup::here("Recycle Bin", "Trash"), &[(0, "Any time"), (7, "1 week"), (30, "1 month"), (90, "3 months")], self.prefs.bin_days) { self.prefs.bin_days = days }
            ticked(self, rows, Junk::Temporary, Some(&format!("Older than {}", days(self.prefs.rest_days))));
            if let Some(days) = below(rows, "Temporary files", &[(2, "2 days"), (7, "1 week"), (30, "1 month")], self.prefs.rest_days) { self.prefs.rest_days = days }
            ticked(self, rows, Junk::Reports, None);
            under(rows, Icon::Down, "Old downloads", &format!("Older than {}, you tick them", days(self.prefs.old_days)));
            if let Some(days) = below(rows, "Old downloads", &[(30, "1 month"), (90, "3 months"), (180, "6 months"), (365, "1 year")], self.prefs.old_days) { self.prefs.old_days = days }
        });
        panes.right("Lists in Drives", |rows| {
            by_itself(rows);
            under(rows, Icon::Hourglass, "Untouched", "Your photos, videos and documents");
            if let Some(days) = below(rows, "Untouched", &[(180, "6 months"), (365, "1 year"), (730, "2 years"), (1825, "5 years")], self.prefs.untouched_days) { self.prefs.untouched_days = days }
            under(rows, Icon::Twins, "Saved twice", &format!("The same file in two places, from {} MB", self.prefs.twins_from));
            if let Some(size) = below(rows, "Saved twice", &[(1, "1 MB"), (10, "10 MB"), (100, "100 MB")], self.prefs.twins_from) { self.prefs.twins_from = size }
            under(rows, Icon::Grew, "Grew", "Folders that got bigger");
            if let Some(days) = below(rows, "Grew", &[(0, "When I look"), (1, "Every day"), (7, "Every week")], self.prefs.remember_days) { self.prefs.remember_days = days }
            self.forget_sizes(rows);
        });
    }

    fn copies_group(&mut self, panes: &mut Panes) {
        panes.left("Backup", |rows| {
            if let Some(often) = choose(rows, Icon::Shield, "Copy what’s kept safe", &[(Often::ByHand, "By hand"), (Often::Hourly, "Every hour"), (Often::Daily, "Every day")], self.prefs.often) {
                self.prefs.often = often;
            }
            let own = self.machine.own_drive();
            let to = self.copies_to();
            // The place from Kit comes first, and may be one of the drives.
            let mut places: Vec<To> = self.keeping.kit.iter().cloned().collect();
            for place in self.spaces.iter().filter(|space| space.letter != own).map(|space| To::Drive(space.letter)).chain(to.clone()) {
                if !places.contains(&place) { places.push(place) }
            }
            if places.is_empty() {
                let row = rows.bare(Icon::Drive, "Copy to");
                write_to(rows.ui().painter(), row.right_center() - vec2(13.0, 0.0), "Needs another drive", medium(13.0), 160.0, QUIET);
            } else {
                let names = short(rows.ui().painter(), places.iter().map(To::name).collect());
                let all: Vec<(usize, &str)> = names.iter().map(String::as_str).enumerate().collect();
                let now = places.iter().position(|place| Some(place) == to.as_ref()).unwrap_or(usize::MAX);
                if let Some(at) = choose(rows, Icon::Drive, "Copy to", &all, now) {
                    self.move_copies(places.swap_remove(at));
                }
            }
            if let Some(days) = choose(rows, Icon::Clock, "Keep older versions for", &[(30, "1 month"), (90, "3 months"), (365, "1 year"), (0, "Always")], self.prefs.copy_days) {
                self.prefs.copy_days = days;
            }
            rows.switch(Icon::Bell, "Tell me when copying stops", &mut self.prefs.tell_copies);
        });
    }

    fn last_groups(&mut self, panes: &mut Panes) {
        panes.left("Tell me when", |rows| {
            if let Some(part) = choose(rows, Icon::Bell, "Free space is under", &[(0, "Off"), (5, "5%"), (10, "10%"), (20, "20%")], self.prefs.full_at) {
                self.prefs.full_at = part;
                self.prefs.told.clear();
            }
            if let Some(size) = choose(rows, Icon::Sparkles, "Clean up finds", &[(0, "Off"), (5, "5 GB"), (20, "20 GB"), (50, "50 GB")], self.prefs.clear_at) {
                self.prefs.clear_at = size;
                (self.prefs.told_clear, self.prefs.counted) = (false, 0);
            }
            if rows.switch(Icon::Rocket, popup::here("An app starts with Windows", "An app starts by itself"), &mut self.prefs.tell_starts) {
                // What's there now isn't new.
                self.prefs.seen = self.known.1.then(|| self.starts.iter().map(Start::id).collect());
            }
        });
        panes.right("Startup and apps", |rows| {
            if let Some(by_name) = choose(rows, Icon::Rocket, "Sort startup by", &[(false, "Weight"), (true, "Name")], self.prefs.by_name) {
                self.prefs.by_name = by_name;
                self.sort_starts();
            }
            if buttons(rows, Icon::Again, "Startup weights", &["Measure again"]).is_some() {
                self.prefs.weights.clear();
                self.fresh = None;
                self.say(if self.along { "Measured at the next start" } else { popup::here("Needs Start with Windows", "Needs Start when I sign in") });
            }
            rows.switch(Icon::Gear, "Show drivers and shared parts", &mut self.prefs.parts);
        });
        panes.right("", |rows| match buttons(rows, if cfg!(windows) { Icon::Windows } else { Icon::Screen }, popup::here("Windows’ own settings", "The desktop’s own settings"), &["Storage", "Startup"]) {
            Some(0) => self.machine.windows_page("ms-settings:storagesense"),
            Some(_) => self.machine.windows_page("ms-settings:startupapps"),
            None => {}
        });
        panes.left("", |rows| {
            if !self.panel.as_ref().is_some_and(|panel| panel.sure) {
                if rows.more(Icon::Again, "Reset settings", "")
                    && let Some(panel) = &mut self.panel
                {
                    // Its two buttons come below.
                    (panel.sure, panel.scroll) = (true, panel.scroll + 40.0);
                }
                return;
            }
            rows.bare(Icon::Again, "Reset all settings?");
            let (room, ui) = (rows.room(38.0), rows.ui());
            let place = across(room.with_max_y(room.top() + 32.0), 2);
            let no = button(ui, place(0), Id::unique("no"), "Cancel", None, Kind::Quiet, true);
            let yes = button(ui, place(1), Id::unique("yes"), "Reset", None, Kind::Danger, true);
            if (no || yes)
                && let Some(panel) = &mut self.panel
            {
                panel.sure = false;
            }
            if yes {
                self.prefs.reset();
                self.updates.reset();
                platform::listen_for(self.prefs.keys.codes());
                self.finder.forget();
                self.picked = Junk::ALL.into_iter().filter(|junk| self.prefs.picks(*junk)).collect();
                self.weigh_up();
                self.sort_starts();
                motion::settle(false);
                self.say("As it came");
            }
        });
    }

    /// The numbers are for other rules, so they're found out again.
    fn recount(&mut self) {
        if self.asked == 0 {
            self.refresh(true);
        } else {
            // What's still on its way was asked for with the old rules. It's asked again once it's here.
            self.fresh = None;
            self.see_drives();
        }
        if let Some(first) = self.spaces.first().map(|space| space.letter)
            && let Some(panel) = &mut self.panel
            && !self.spaces.iter().any(|space| space.letter == panel.letter)
        {
            panel.letter = first;
        }
    }

    pub(super) fn sort_starts(&mut self) {
        if self.prefs.by_name {
            self.starts.sort_by_key(|start| (!start.on, start.name.to_lowercase()));
        } else {
            tidy::startup::sort(&mut self.starts);
        }
    }

    // ------------------------------------------------------------ looking out

    /// Wakes up once an hour, but only if there's something to look out for.
    pub(super) fn watch(&self) {
        if !self.to_weigh && (self.prefs.watches() || self.copies_by_itself()) {
            platform::wake_in(HOUR);
        }
    }

    pub(super) fn check(&mut self) {
        if !self.prefs.watches() {
            return;
        }
        let (usb, rules, starts) = (self.prefs.usb, self.prefs.rules(), self.prefs.tell_starts);
        // Counted at a time that's still to come: the clock was wrong then.
        let (now, counted) = (self.now(), self.prefs.counted);
        let count = self.prefs.clear_at > 0 && (counted > now || now - counted >= DAY);
        if count {
            self.prefs.counted = now;
        }
        let stays = if count { self.prefs.stays.clone() } else { HashSet::new() };
        self.aside(move |machine| {
            News::Checked(Found {
                spaces: machine.drives(usb),
                starts: starts.then(|| machine.starts(&HashMap::new())),
                can_go: count.then(|| machine.heaps(rules).iter().filter(|heap| heap.junk.safe()).flat_map(Heap::items).filter(|(item, fresh)| !fresh && !stays.contains(&item.path)).map(|(item, _)| item.size).sum()),
            })
        });
    }

    /// What's worth telling about that, each thing once.
    pub(super) fn judge(&mut self, found: Found) -> Vec<(String, String)> {
        let before = self.prefs.clone();
        let mut news = Vec::new();
        if self.prefs.full_at > 0 {
            for space in &found.spaces {
                let part = space.free as f64 * 100.0 / space.total.max(1) as f64;
                let at = f64::from(self.prefs.full_at);
                if part < at {
                    if self.prefs.told.insert(space.letter) {
                        news.push((format!("{} is nearly full", space.called()), format!("{} free", kinds::size(space.free))));
                    }
                } else if part > at + 2.0 {
                    self.prefs.told.remove(&space.letter);
                }
            }
        }
        if self.prefs.tell_starts
            && let Some(starts) = found.starts
        {
            let ids = starts.iter().map(Start::id).collect();
            if let Some(seen) = self.prefs.seen.replace(ids) {
                let new: Vec<&Start> = starts.iter().filter(|start| start.on && !seen.contains(&start.id())).collect();
                match new[..] {
                    [] => {}
                    [one] => news.push((format!("{} {}", one.name, popup::here("starts with Windows now", "starts by itself now")), "Tidy can turn that off".into())),
                    _ => news.push((format!("{} {}", new.len(), popup::here("new apps start with Windows", "new apps start by themselves")), "Tidy can turn them off".into())),
                }
            }
        }
        if let Some(size) = found.can_go.filter(|_| self.prefs.clear_at > 0) {
            let much = size >= u64::from(self.prefs.clear_at) << 30;
            if much && !self.prefs.told_clear {
                news.push((format!("{} can be cleared", kinds::size(size)), "Nothing goes until you say so".into()));
            }
            self.prefs.told_clear = much;
        }
        if self.prefs != before {
            self.keep_prefs();
        }
        news
    }
}
