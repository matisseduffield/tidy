//! The page with the settings, and what's looked out for while nobody's looking.

use super::*;
use tidy::{backup::To, find::Part, prefs::{Keys, Often, Shown}};
use window::{EDGE, TOP, rolled, title, two};

const ROW: f32 = 48.0;
const GAP: f32 = 12.0;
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

/// One of the rows of a card, from its top.
struct Rows<'a> {
    ui: &'a egui::Ui,
    rect: Rect,
    first: bool,
}

impl<'a> Rows<'a> {
    fn on(ui: &'a egui::Ui, left: f32, top: f32, wide: f32) -> Self {
        Self { ui, rect: Rect::from_min_size(pos2(left, top + 4.0), vec2(wide, ROW)), first: true }
    }

    /// The drawing and the words of the next row. Gives back the middle of its right end.
    fn next(&mut self, icon: Icon, colour: Color32, words: &str) -> (Rect, Pos2) {
        let rect = self.rect;
        let painter = self.ui.painter();
        if !std::mem::take(&mut self.first) {
            painter.hline(rect.left() + 52.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
        }
        badge(painter, rect.left_center() + vec2(27.0, 0.0), icon, colour, 26.0);
        write(painter, rect.left_center() + vec2(52.0, 0.0), words, medium(14.0), 290.0, TEXT);
        self.rect = rect.translate(vec2(0.0, ROW));
        (rect, rect.right_center() - vec2(13.0, 0.0))
    }

    /// True if it was pressed.
    fn switch(&mut self, icon: Icon, colour: Color32, words: &str, on: bool) -> bool {
        let answer = press(self.ui, self.rect, Id::unique(("setting", words)), words);
        glow(self.ui.painter(), self.rect.shrink2(vec2(4.0, 2.0)), 9.0, 12, near(self.ui.ctx(), &answer));
        focused(self.ui.painter(), self.rect.shrink2(vec2(4.0, 2.0)), 9.0, &answer);
        let (_, end) = self.next(icon, colour, words);
        toggle(self.ui, end - vec2(17.0, 0.0), answer.id, on);
        answer.clicked()
    }

    /// Which of these was pressed, unless it already was the one.
    fn choose<T: Copy + PartialEq>(&mut self, icon: Icon, colour: Color32, words: &str, all: &[(T, &str)], now: T) -> Option<T> {
        let (_, end) = self.next(icon, colour, words);
        let names: Vec<&str> = all.iter().map(|(_, name)| *name).collect();
        // Something else can only come from a file that was changed by hand. Then none is lit.
        let on = all.iter().position(|(value, _)| *value == now).unwrap_or(usize::MAX);
        segments(self.ui, end, words, &names, on).filter(|at| *at != on).map(|at| all[at].0)
    }

    /// Whether a button at the end was pressed.
    fn button(&mut self, icon: Icon, colour: Color32, words: &str, does: &[&str]) -> Option<usize> {
        let (_, mut end) = self.next(icon, colour, words);
        let mut pressed = None;
        for (at, name) in does.iter().enumerate().rev() {
            let wide = button_width(self.ui, name, false);
            let rect = Rect::from_min_size(end - vec2(wide, 15.0), vec2(wide, 30.0));
            end.x -= wide + 8.0;
            if button(self.ui, rect, Id::unique(("setting", words, at)), name, None, Kind::Quiet, true) {
                pressed = Some(at);
            }
        }
        pressed
    }
}

/// A folder can have any name, and there are others beside it.
fn short(name: &str) -> String {
    if name.chars().count() <= 20 { name.into() } else { name.chars().take(19).chain(['…']).collect() }
}

/// Words that can each be on or off. Gives back what was pressed.
fn chips(ui: &egui::Ui, end: Pos2, name: &str, all: &[(&str, bool)]) -> Option<usize> {
    let (mut x, mut pressed) = (end.x, None);
    for (at, (word, on)) in all.iter().enumerate().rev() {
        let wide = layout(ui.painter(), word, bold(12.5), 200.0, TEXT).size().x.ceil() + 24.0;
        let rect = Rect::from_min_size(pos2(x - wide, end.y - 15.0), vec2(wide, 30.0));
        x -= wide + 6.0;
        let answer = press(ui, rect, Id::unique(("chip", name, at)), word);
        let there = motion::turn(ui.ctx(), answer.id.with("on"), *on, motion::QUICK);
        ui.painter().rect_filled(rect, round(15.0), Color32::from_black_alpha(90).lerp_to_gamma(BLUE, there));
        glow(ui.painter(), rect, 15.0, 18, near(ui.ctx(), &answer));
        focused(ui.painter(), rect, 15.0, &answer);
        write_mid(ui.painter(), rect.center(), word, bold(12.5), wide, QUIET.lerp_to_gamma(TEXT, there));
        if answer.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Settings");
        let before = self.prefs.clone();
        let sure = self.panel.as_ref().is_some_and(|panel| panel.sure);
        const MORE: f32 = 10.0;
        let shown = motion::turn(&ctx, Id::unique("advanced shown"), self.prefs.advanced, motion::SMOOTH);
        let highs = [5.0, 4.0, 4.0, 4.0, 4.0, 3.0].map(|rows| rows * ROW + 8.0);
        let last = ROW + 8.0 + MORE * ROW * shown;
        let all = highs.iter().sum::<f32>() + 6.0 * GAP + last;
        let list = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.right(), WINDOW.y - EDGE));
        let Some(panel) = &mut self.panel else { return };
        // Goes along with the advanced options while they open below, or nobody would see them.
        if self.prefs.advanced && shown < 1.0 {
            panel.scroll = f32::MAX;
        }
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, ROW);
        let inside = part(ui, list);
        let page = ui;
        let ui = &inside;
        let mut top = list.top() - at;
        let (entering, mut many) = (self.entering, 0);
        let mut next = |high: f32| {
            // One after the other they come up to their places.
            let late = motion::near(&ctx, 16.0 * (1.0 - enter(entering, many * 2)));
            many += 1;
            let rect = Rect::from_min_size(pos2(list.left(), top + late), vec2(list.width(), high));
            card(ui.painter(), rect);
            top += high + GAP;
            Rows::on(ui, rect.left(), rect.top(), rect.width())
        };

        let mut rows = next(highs[0]);
        if rows.switch(Icon::Windows, BLUE, "Start with Windows", self.along) {
            self.flip_along();
        }
        if let Some(first) = rows.choose(Icon::Screen, VIOLET, "Open on", &[(First::Drives, "Drives"), (First::Clean, "Clean up"), (First::Apps, "Apps"), (First::Startup, "Startup"), (First::Backup, "Backup")], self.prefs.first) {
            self.prefs.first = first;
        }
        if let Some(used) = rows.choose(Icon::Drive, TEAL, "Rings show", &[(false, "Free"), (true, "Used")], self.prefs.used) {
            self.prefs.used = used;
        }
        if rows.switch(Icon::Stick, ORANGE, "USB drives", self.prefs.usb) {
            self.prefs.usb = !self.prefs.usb;
        }
        if let Some(loud) = rows.choose(Icon::Speaker, PINK, "Sounds", &[(0, "Off"), (35, "Soft"), (80, "Normal")], self.prefs.sounds) {
            self.prefs.sounds = loud;
        }

        let mut rows = next(highs[1]);
        if let Some(shown) = rows.choose(Icon::Drive, VIOLET, "Show drives as", &[(Shown::Map, "Map"), (Shown::Folders, "Folders"), (Shown::Kinds, "Kinds")], self.prefs.drives_on) {
            self.prefs.drives_on = shown;
        }
        if let Some(days) = rows.choose(Icon::Hourglass, ORANGE, "Files are untouched after", &[(180, "6 months"), (365, "1 year"), (730, "2 years"), (1825, "5 years")], self.prefs.untouched_days) {
            self.prefs.untouched_days = days;
        }
        if let Some(size) = rows.choose(Icon::Twins, PINK, "Look for doubles from", &[(1, "1 MB"), (10, "10 MB"), (100, "100 MB")], self.prefs.twins_from) {
            self.prefs.twins_from = size;
        }
        if let Some(days) = rows.choose(Icon::Grew, RED, "Check what grew", &[(0, "When I look"), (1, "Every day"), (7, "Every week")], self.prefs.remember_days) {
            self.prefs.remember_days = days;
        }

        let mut rows = next(highs[2]);
        let taken = self.prefs.keys != Keys::None && platform::keys_taken();
        let words = if taken { "Those keys are taken" } else { "Open Find with" };
        if let Some(keys) = rows.choose(Icon::Search, BLUE, words, &[Keys::None, Keys::AltSpace, Keys::CtrlSpace, Keys::WinAltSpace].map(|keys| (keys, keys.name())), self.prefs.keys) {
            self.prefs.keys = keys;
            platform::listen_for(keys.codes());
            // Whether they were free is known in a moment.
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        let parts = [(Part::Apps, "Apps"), (Part::Files, "Files"), (Part::Settings, "Settings")];
        let (_, end) = rows.next(Icon::Apps, VIOLET, "Look for");
        if let Some(at) = chips(ui, end, "part", &parts.map(|(part, name)| (name, !self.prefs.unfound.contains(&part)))) {
            let part = parts[at].0;
            if self.prefs.unfound.contains(&part) {
                self.prefs.unfound.retain(|other| *other != part);
            } else if self.prefs.unfound.len() < 2 {
                self.prefs.unfound.push(part);
            } else {
                self.say("One has to stay");
            }
        }
        if let Some(everywhere) = rows.choose(Icon::Folder, ORANGE, "Look in", &[(false, "My folders"), (true, "All drives")], self.prefs.everywhere) {
            self.prefs.everywhere = everywhere;
            self.finder.forget();
        }
        if let Some(only) = rows.choose(Icon::Clock, TEAL, "Before you type", &[(false, "Apps and files"), (true, "Only apps")], self.prefs.only_apps) {
            self.prefs.only_apps = only;
        }

        let mut rows = next(highs[3]);
        if let Some(often) = rows.choose(Icon::Shield, TEAL, "Copy what’s kept safe", &[(Often::ByHand, "By hand"), (Often::Hourly, "Every hour"), (Often::Daily, "Every day")], self.prefs.often) {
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
            let (_, end) = rows.next(Icon::Drive, BLUE, "Copy to");
            write_to(ui.painter(), end, "Needs another drive", medium(13.0), 200.0, QUIET);
        } else {
            let names: Vec<String> = places.iter().map(|place| short(&place.name())).collect();
            let all: Vec<(usize, &str)> = names.iter().map(String::as_str).enumerate().collect();
            let now = places.iter().position(|place| Some(place) == to.as_ref()).unwrap_or(usize::MAX);
            if let Some(at) = rows.choose(Icon::Drive, BLUE, "Copy to", &all, now) {
                self.move_copies(places.swap_remove(at));
            }
        }
        if let Some(days) = rows.choose(Icon::Clock, VIOLET, "Keep older versions for", &[(30, "1 month"), (90, "3 months"), (365, "1 year"), (0, "Always")], self.prefs.copy_days) {
            self.prefs.copy_days = days;
        }
        if rows.switch(Icon::Bell, RED, "Tell me when copying stops", self.prefs.tell_copies) {
            self.prefs.tell_copies = !self.prefs.tell_copies;
        }

        let mut rows = next(highs[4]);
        let safe = [(Junk::Bin, "Bin"), (Junk::Temporary, "Temporary"), (Junk::Reports, "Reports")];
        let (_, end) = rows.next(Icon::Tick, LEAF, "Picked for me");
        if let Some(at) = chips(ui, end, "safe", &safe.map(|(junk, name)| (name, self.prefs.picks(junk)))) {
            let junk = safe[at].0;
            if self.prefs.picks(junk) {
                self.prefs.unpicked.push(junk);
                self.picked.remove(&junk);
            } else {
                self.prefs.unpicked.retain(|other| *other != junk);
                self.picked.insert(junk);
            }
            self.weigh_up();
        }
        if let Some(days) = rows.choose(Icon::Trash, GREY, "Keep deleted things for", &[(0, "Not at all"), (7, "1 week"), (30, "1 month"), (90, "3 months")], self.prefs.bin_days) {
            self.prefs.bin_days = days;
        }
        if let Some(days) = rows.choose(Icon::Clock, BLUE, "Leave temporary files for", &[(2, "2 days"), (7, "1 week"), (30, "1 month")], self.prefs.rest_days) {
            self.prefs.rest_days = days;
        }
        if let Some(days) = rows.choose(Icon::Down, PINK, "Downloads are old after", &[(30, "1 month"), (90, "3 months"), (180, "6 months"), (365, "1 year")], self.prefs.old_days) {
            self.prefs.old_days = days;
        }

        let mut rows = next(highs[5]);
        if let Some(part) = rows.choose(Icon::Bell, RED, "Tell me when free space is under", &[(0, "Off"), (5, "5%"), (10, "10%"), (20, "20%")], self.prefs.full_at) {
            self.prefs.full_at = part;
            self.prefs.told.clear();
        }
        if let Some(size) = rows.choose(Icon::Sparkles, LEAF, "Tell me when this much can go", &[(0, "Off"), (5, "5 GB"), (20, "20 GB"), (50, "50 GB")], self.prefs.clear_at) {
            self.prefs.clear_at = size;
            (self.prefs.told_clear, self.prefs.counted) = (false, 0);
        }
        if rows.switch(Icon::Rocket, ORANGE, "Tell me about new startup apps", self.prefs.tell_starts) {
            self.prefs.tell_starts = !self.prefs.tell_starts;
            // What's there now isn't new.
            self.prefs.seen = self.known.1.then(|| self.starts.iter().map(Start::id).collect());
        }

        let mut rows = next(last);
        if rows.switch(Icon::Sliders, GREY, "Advanced options", self.prefs.advanced) {
            self.prefs.advanced = !self.prefs.advanced;
            if self.prefs.advanced
                && let Some(panel) = &mut self.panel
            {
                panel.scroll = f32::MAX;
            }
        }
        if shown > 0.0 {
            // Only as much of them as the card has room for by now.
            let card = Rect::from_min_size(rows.rect.min, vec2(list.width(), MORE * ROW * shown));
            let more = part(ui, card.intersect(list));
            let mut rows = Rows { ui: &more, rect: rows.rect, first: false };
            if let Some(speed) = rows.choose(Icon::Apps, VIOLET, "Map drives", &[(Speed::Gentle, "Gently"), (Speed::Normal, "Normal"), (Speed::Fast, "Fast")], self.prefs.speed) {
                self.prefs.speed = speed;
            }
            if rows.switch(Icon::Photo, TEAL, "Drives always ready", self.prefs.keep_maps) {
                self.prefs.keep_maps = !self.prefs.keep_maps;
                self.get_ready();
            }
            if let Some(by_name) = rows.choose(Icon::Rocket, ORANGE, "Sort startup by", &[(false, "Weight"), (true, "Name")], self.prefs.by_name) {
                self.prefs.by_name = by_name;
                self.sort_starts();
            }
            if rows.switch(Icon::Gear, GREY, "Show drivers and runtimes in Apps", self.prefs.parts) {
                self.prefs.parts = !self.prefs.parts;
            }
            if rows.switch(Icon::Video, PINK, "Animations", !self.prefs.still) {
                self.prefs.still = !self.prefs.still;
                motion::settle(self.prefs.still);
            }
            if rows.button(Icon::Again, LEAF, "Startup weights", &["Measure again"]).is_some() {
                self.prefs.weights.clear();
                self.fresh = None;
                self.say(if self.along { "Measured at the next start" } else { "Needs Start with Windows" });
            }
            if rows.button(Icon::Search, BLUE, "What you opened with Find", &["Forget"]).is_some() {
                self.prefs.opened.clear();
                self.say("Forgotten");
            }
            if rows.button(Icon::Grew, RED, "Remembered folder sizes", &["Forget"]).is_some() {
                tidy::grew::forget(&self.folder);
                self.looks.values_mut().for_each(|look| look.days.clear());
                self.say("Forgotten");
            }
            match rows.button(Icon::Windows, BLUE, "Windows’ own settings", &["Storage", "Startup"]) {
                Some(0) => self.machine.windows_page("ms-settings:storagesense"),
                Some(_) => self.machine.windows_page("ms-settings:startupapps"),
                None => {}
            }
            if sure {
                let (_, end) = rows.next(Icon::Again, RED, "Reset all settings?");
                let (no, yes) = two(&more, end, "Cancel", "Reset", Kind::Danger);
                if (no || yes)
                    && let Some(panel) = &mut self.panel
                {
                    panel.sure = false;
                }
                if yes {
                    self.prefs.reset();
                    self.updates.turn(false);
                    platform::listen_for(self.prefs.keys.codes());
                    self.finder.forget();
                    self.picked = Junk::ALL.into_iter().filter(|junk| self.prefs.picks(*junk)).collect();
                    self.weigh_up();
                    self.sort_starts();
                    motion::settle(false);
                    self.say("As it came");
                }
            } else if rows.button(Icon::Again, RED, "Reset settings", &["Reset"]).is_some()
                && let Some(panel) = &mut self.panel
            {
                panel.sure = true;
            }
        }
        // Beside the cards, so not a part of the list.
        scroll_bar(page.painter(), list.translate(vec2(12.0, 0.0)), all, at);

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
                    self.heaps.clear();
                    self.weigh_up();
                    self.known.0 = false;
                }
                self.recount();
            }
        }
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
                        news.push((format!("{}: is nearly full", space.letter), format!("{} free", kinds::size(space.free))));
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
                    [one] => news.push((format!("{} starts with Windows now", one.name), "Tidy can turn that off".into())),
                    _ => news.push((format!("{} new apps start with Windows", new.len()), "Tidy can turn them off".into())),
                }
            }
        }
        if let Some(size) = found.can_go.filter(|_| self.prefs.clear_at > 0) {
            let much = size >= u64::from(self.prefs.clear_at) << 30;
            if much && !self.prefs.told_clear {
                news.push((format!("{} can go", kinds::size(size)), "Nothing goes until you say so".into()));
            }
            self.prefs.told_clear = much;
        }
        if self.prefs != before {
            self.keep_prefs();
        }
        news
    }
}
