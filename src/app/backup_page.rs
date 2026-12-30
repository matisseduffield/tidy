//! Backup: what's kept safe as covers, the older copies of each, and picking what to add.

use super::*;
use std::{collections::VecDeque, sync::Mutex};
use kinds::size as sized;
use tidy::{backup::{self, Copy, Done, Item, Offer, To, Trouble}, find::Target, prefs::Often};
use window::{EDGE, TOP, hero, rolled, title, two};

const GAP: f32 = 12.0;
const TILE: f32 = 191.0;
const ROW: f32 = 50.0;
const DAY: u64 = 86_400;
/// Without a copy for this long, something's wrong.
const LONG: u64 = 3 * DAY;

/// Which part of the page is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    All,
    Add,
    /// The copies of the one with this folder.
    One(String),
}

#[derive(Default)]
pub struct Keeping {
    pub kept: backup::Kept,
    pub offers: Option<Vec<Offer>>,
    pub asked: bool,
    pub picked: HashSet<usize>,
    /// What's being copied right now, and how to stop it.
    pub copying: Option<(String, Arc<Progress>)>,
    /// What's copied after that one.
    pub left: Arc<Mutex<VecDeque<Item>>>,
    /// The copies of one of them.
    pub copies: Option<(String, Vec<Copy>)>,
    pub chosen: usize,
    pub going_back: bool,
    /// The place that's chosen in Kit now.
    pub kit: Option<To>,
    /// How much can still go where copies go. None if that's not there.
    pub room: Option<u64>,
}

/// A picture for something without one of its own.
fn look_of(name: &str, game: bool) -> (Icon, Color32) {
    match name {
        _ if game => (Icon::Game, VIOLET),
        "Documents" => (Icon::Text, BLUE),
        "Pictures" => (Icon::Photo, LEAF),
        "Desktop" => (Icon::Screen, GREY),
        "Videos" => (Icon::Video, Color32::from_rgb(0xF2, 0x74, 0x50)),
        "Music" => (Icon::Music, PINK),
        _ => (Icon::Folder, ORANGE),
    }
}

pub(super) fn ago(at: u64, now: u64) -> String {
    let some = |many: u64, what: &str| format!("{many} {what}{} ago", if many == 1 { "" } else { "s" });
    match now.saturating_sub(at) {
        0..=119 => "just now".into(),
        gone @ 120..=3_599 => some(gone / 60, "minute"),
        gone @ 3_600..=86_399 => some(gone / 3_600, "hour"),
        gone => some(gone / DAY, "day"),
    }
}

/// `Yesterday, 11:02 pm`. Both are by the clock on the wall.
pub(super) fn when(at: i64, now: i64) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let (day, today) = (at.div_euclid(86_400), now.div_euclid(86_400));
    let (hour, minute) = (at.rem_euclid(86_400) / 3600, at.rem_euclid(3600) / 60);
    let time = format!("{}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "am" } else { "pm" });
    let (year, month, date) = backup::date(day);
    let name = match today - day {
        0 => "Today".to_owned(),
        1 => "Yesterday".into(),
        2..=6 => DAYS[(day + 4).rem_euclid(7) as usize].into(),
        _ if year == backup::date(today).0 => format!("{date} {}", window::MONTHS[month as usize - 1]),
        _ => format!("{date} {} {year}", window::MONTHS[month as usize - 1]),
    };
    format!("{name}, {time}")
}

fn lock(left: &Mutex<VecDeque<Item>>) -> std::sync::MutexGuard<'_, VecDeque<Item>> { left.lock().unwrap_or_else(|broken| broken.into_inner()) }

fn versions(many: usize) -> String {
    format!("{many} version{}", if many == 1 { "" } else { "s" })
}

impl App {
    /// The place for the copies: what was picked, or else the one from Kit, or else the drive with the most room that Windows isn't on.
    pub(super) fn copies_to(&self) -> Option<To> {
        let own = self.machine.own_drive();
        let picked = self.prefs.copy_kit.clone().or(self.prefs.copy_to.map(To::Drive)).or_else(|| self.keeping.kit.clone());
        picked.or_else(|| self.spaces.iter().filter(|space| space.letter != own && !space.loose).max_by_key(|space| space.free).map(|space| To::Drive(space.letter)))
    }

    /// The same, for words about it.
    fn place(&self) -> To {
        self.copies_to().unwrap_or(To::Drive('D'))
    }

    /// Looks up what's chosen in Kit. Copies that go there move along. If nothing's chosen any more they go on where they were.
    pub(super) fn see_kit(&mut self) {
        self.keeping.kit = self.machine.kit_place();
        if let (Some(before), Some(now)) = (&self.prefs.copy_kit, self.keeping.kit.clone())
            && *before != now
        {
            self.move_copies(now);
        }
        self.keeping.room = self.copies_to().and_then(|to| self.machine.room(&to));
    }

    fn keep_kept(&mut self) {
        if platform::is_aside() {
            return;
        }
        if let Err(why) = self.keeping.kept.save(&self.folder.join("backup.json")) {
            self.say_bad(format!("Not saved. {why}"));
        }
    }

    fn why(&self, trouble: &Trouble) -> String {
        let to = self.place();
        match trouble {
            Trouble::Away => to.away(),
            Trouble::Gone => "Its folder is gone or empty".into(),
            Trouble::Same => format!("It’s {}", to.same()),
            Trouble::Full => format!("{} is full", to.name()),
            Trouble::Missed(1) => "1 file was in use".into(),
            Trouble::Missed(many) => format!("{many} files were in use"),
            Trouble::Failed(why) => why.clone(),
        }
    }

    /// A few words for the popup.
    pub(super) fn backup_words(&self) -> String {
        let items = &self.keeping.kept.items;
        let bad = items.iter().filter(|item| item.trouble.is_some()).count();
        if self.keeping.copying.is_some() { "Copying".into() }
        else if items.is_empty() { "Set up".into() }
        else if items.iter().all(|item| item.trouble == Some(Trouble::Away)) { if let to @ To::Drive(_) = self.place() { format!("Needs {}", to.name()) } else { "Out of reach".into() } }
        else if bad > 0 { format!("{bad} not copied") }
        else if items.iter().any(|item| item.sure == 0) { "Not copied yet".into() }
        else if self.is_late() { ago(items.iter().map(|item| item.sure).min().unwrap_or(0), self.now()) }
        else { "All safe".into() }
    }

    fn is_late(&self) -> bool {
        self.prefs.often != Often::ByHand && self.late().next().is_some()
    }

    /// Those that haven't been copied for too long. One that was never copied only waits since that failed first.
    fn late(&self) -> impl Iterator<Item = &Item> {
        let now = self.now();
        self.keeping.kept.items.iter().filter(move |item| {
            let since = if item.sure > 0 { item.sure } else { item.waits };
            since > 0 && now.saturating_sub(since) > LONG
        })
    }

    // ------------------------------------------------------------ copying

    /// Goes through all of them, or only one, on the side. `sure` if someone asked for it.
    pub(super) fn copy_all(&mut self, only: Option<&str>, sure: bool) {
        self.copy_these(|item| only.is_none_or(|only| item.folder == only), sure);
    }

    fn copy_these(&mut self, which: impl Fn(&Item) -> bool, sure: bool) {
        if self.keeping.copying.is_some() || self.keeping.going_back {
            return;
        }
        let items: VecDeque<Item> = self.keeping.kept.items.iter().filter(|item| which(item)).cloned().collect();
        let Some(first) = items.front().map(|item| item.name.clone()) else { return };
        let Some(to) = self.copies_to() else {
            if sure {
                self.say_bad("Connect another drive first");
            }
            return;
        };
        if self.prefs.copy_to.is_none() && self.prefs.copy_kit.is_none() {
            self.settle_on(to.clone());
            self.keep_prefs();
        }
        let progress = Arc::new(Progress::default());
        self.keeping.copying = Some((first, progress.clone()));
        let days = self.prefs.copy_days;
        let (tell, ctx, left) = (self.tell.clone(), self.ctx.clone(), self.keeping.left.clone());
        *lock(&left) = items;
        self.aside(move |machine| {
            while !progress.stop.load(Ordering::Relaxed) {
                let Some(item) = lock(&left).pop_front() else { break };
                let _ = tell.send(News::Copying(item.name.clone()));
                ctx.request_repaint();
                let end = machine.copy(&item, &to, days, sure, &progress);
                let _ = tell.send(News::Copied(item.folder, to.clone(), end));
                ctx.request_repaint();
            }
            News::CopiedAll(sure)
        });
    }

    pub(super) fn copied(&mut self, folder: &str, end: Result<Done, Trouble>) {
        let now = self.now();
        let Some(item) = self.keeping.kept.items.iter_mut().find(|item| item.folder == folder) else { return };
        match end {
            Ok(done) => {
                (item.sure, item.waits, item.copies, item.size) = (now, 0, done.copies, done.size);
                item.trouble = (done.missed > 0).then_some(Trouble::Missed(done.missed));
            }
            Err(trouble) => {
                item.trouble = Some(trouble);
                if item.sure == 0 && (item.waits == 0 || item.waits > now) { item.waits = now }
            }
        }
    }

    pub(super) fn copied_all(&mut self, sure: bool) {
        let stopped = self.keeping.copying.take().is_some_and(|(_, progress)| progress.stop.load(Ordering::Relaxed));
        self.keep_kept();
        let left: Vec<String> = lock(&self.keeping.left).drain(..).map(|item| item.folder).collect();
        if stopped || !left.is_empty() {
            // For another drive, which couldn't begin before this had ended, or without the one that shouldn't be copied any more.
            let all = stopped && self.prefs.often != Often::ByHand;
            self.copy_these(|item| all || left.contains(&item.folder), true);
            return;
        }
        self.see_drives();
        if let Some((folder, _)) = &self.keeping.copies {
            self.see_copies(&folder.clone());
        }
        let bad = self.keeping.kept.items.iter().any(|item| item.trouble.is_some());
        if sure && self.open {
            self.sound(if bad { Sound::No } else { Sound::Done });
            if !bad {
                motion::begin(&self.ctx, cleared());
            }
        }
        if !self.is_late() {
            if std::mem::take(&mut self.prefs.told_copies) {
                self.keep_prefs();
            }
        } else if self.prefs.tell_copies && !self.prefs.told_copies && !sure {
            self.prefs.told_copies = true;
            self.keep_prefs();
            let late: Vec<&Item> = self.late().collect();
            let title = match late[..] {
                [one] => format!("{} isn’t being copied", one.name),
                _ => format!("{} folders aren’t being copied", late.len()),
            };
            let why = late[0].trouble.as_ref().map_or_else(|| "Open Tidy to see why".into(), |trouble| self.why(trouble));
            platform::notify(tray_picture(), title, why);
        }
    }

    /// The one from Kit is remembered as that, also when it's a drive.
    fn settle_on(&mut self, to: To) {
        (self.prefs.copy_to, self.prefs.copy_kit) = match to {
            To::Drive(letter) if self.keeping.kit.as_ref() != Some(&to) => (Some(letter), None),
            _ => (None, Some(to)),
        };
    }

    /// Other copies are in another place, so nothing's known about them yet. Those that were made stay where they are.
    pub(super) fn move_copies(&mut self, to: To) {
        if let Some((_, progress)) = &self.keeping.copying {
            progress.stop.store(true, Ordering::Relaxed);
        }
        lock(&self.keeping.left).clear();
        self.settle_on(to);
        self.keep_prefs();
        self.keeping.room = self.copies_to().and_then(|to| self.machine.room(&to));
        for item in &mut self.keeping.kept.items {
            (item.sure, item.waits, item.copies, item.trouble) = (0, 0, 0, None);
        }
        self.keep_kept();
        if self.prefs.often != Often::ByHand {
            self.copy_all(None, true);
        }
    }

    pub(super) fn copies_by_itself(&self) -> bool {
        self.prefs.often != Often::ByHand && !self.keeping.kept.items.is_empty()
    }

    /// A time that's still to come is from a clock that was wrong, and says nothing about the copies.
    pub(super) fn doubt(&mut self) {
        let now = self.now();
        for item in self.keeping.kept.items.iter_mut().filter(|item| item.sure > now + 3600) {
            item.sure = 0;
        }
    }

    /// If it's been long enough.
    pub(super) fn copy_if_due(&mut self) {
        self.doubt();
        let hourly = self.prefs.often == Often::Hourly;
        let long = if hourly { 50 * 60 } else { 23 * 3600 };
        let now = self.now();
        let due = |item: &Item| now.saturating_sub(item.sure) >= long;
        if self.copies_by_itself() && self.keeping.kept.items.iter().any(due) {
            self.see_drives();
            // One that can't be copied is tried again every hour, which is no reason to copy the others that often.
            self.copy_these(|item| hourly || due(item), false);
        }
    }

    fn see_copies(&mut self, folder: &str) {
        // Without a place for them it still has to hear that there are none, or it'd go on looking.
        let (to, Some(item)) = (self.place(), self.keeping.kept.items.iter().find(|item| item.folder == folder).cloned()) else { return };
        self.aside(move |machine| {
            let copies = machine.copies(&item, &to);
            News::Copies(item.folder, copies)
        });
    }

    /// Only for the one that's open: someone may have gone on to another.
    pub(super) fn seen_copies(&mut self, folder: String, copies: Vec<Copy>) {
        let Some(panel) = self.panel.as_mut().filter(|panel| panel.view == View::One(folder.clone())) else { return };
        // A new one comes on top, and the one that was chosen stays that.
        if let Some(at) = self.keeping.copies.as_ref().and_then(|(_, before)| before.get(self.keeping.chosen)).map(|copy| copy.at) {
            let place = copies.iter().position(|copy| copy.at == at);
            panel.sure &= place.is_some();
            self.keeping.chosen = place.unwrap_or(0);
        }
        self.keeping.copies = Some((folder, copies));
    }

    /// What was found, and below it the folders someone picked meanwhile.
    pub(super) fn offered(&mut self, mut offers: Vec<Offer>) {
        offers.retain(|offer| !self.keeping.kept.has(offer));
        let before = self.keeping.offers.take().unwrap_or_default();
        let place = |offers: &[Offer], one: &Offer| offers.iter().position(|offer| offer.from == one.from);
        for own in &before {
            if place(&offers, own).is_none() {
                offers.push(own.clone());
            }
        }
        self.keeping.picked = self.keeping.picked.iter().filter_map(|at| place(&offers, before.get(*at)?)).collect();
        self.keeping.offers = Some(offers);
    }

    pub(super) fn went_back(&mut self, end: Result<(), String>) {
        self.keeping.going_back = false;
        match end {
            Ok(()) => {
                self.say("It’s back");
                self.sound(Sound::Done);
            }
            Err(why) => self.say_bad(why),
        }
        if let Some((folder, _)) = &self.keeping.copies {
            self.see_copies(&folder.clone());
        }
    }

    pub(super) fn picked_folder(&mut self, picked: Option<(PathBuf, u64)>) {
        let Some((path, size)) = picked else { return };
        let to = self.copies_to();
        if path.parent().is_none() || path.file_name().is_none() {
            return self.say_bad("A whole drive is too much");
        }
        if let Some(to) = to.filter(|to| to.has(&path)) {
            return self.say_bad(format!("That’s {}", to.same()));
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let offer = Offer { name, app: None, game: false, from: vec![path], size };
        if self.keeping.kept.has(&offer) {
            return self.say("That’s kept safe already");
        }
        let offers = self.keeping.offers.get_or_insert_default();
        offers.push(offer);
        self.keeping.picked.insert(offers.len() - 1);
        if let Some(panel) = &mut self.panel {
            panel.scroll = f32::MAX;
        }
    }

    // ------------------------------------------------------------ the page

    fn turn_to(&mut self, view: View) {
        self.keeping.picked.clear();
        if view == View::Add {
            // What's in those folders may have changed since.
            (self.keeping.offers, self.keeping.asked) = (None, false);
        }
        if let View::One(folder) = &view {
            (self.keeping.copies, self.keeping.chosen) = (None, 0);
            self.see_copies(&folder.clone());
        }
        let ctx = self.ctx.clone();
        if let Some(panel) = &mut self.panel {
            panel.view = view;
            panel.turn(&ctx);
        }
        self.sound(Sound::Page);
    }

    /// False if there was nothing to go back from.
    pub(super) fn leave_view(&mut self) -> bool {
        let inside = self.panel.as_ref().is_some_and(|panel| panel.section == window::Section::Backup && panel.view != View::All) && !self.keeping.kept.items.is_empty();
        if inside {
            self.turn_to(View::All);
        }
        inside
    }

    pub(super) fn backup_page(&mut self, ui: &egui::Ui, room: Rect) {
        let view = self.panel.as_ref().map(|panel| panel.view.clone()).unwrap_or_default();
        match view {
            // An empty page would be of no use, so there it starts with picking something.
            _ if self.keeping.kept.items.is_empty() => self.add_page(ui, room, true),
            View::Add => self.add_page(ui, room, false),
            View::One(folder) => match self.keeping.kept.items.iter().find(|item| item.folder == folder).cloned() {
                Some(item) => self.copies_page(ui, room, item),
                None => self.turn_to(View::All),
            },
            View::All => self.covers_page(ui, room),
        }
    }

    fn back_title(&mut self, ui: &egui::Ui, room: Rect, words: &str) {
        let back = icon_button(ui, pos2(room.left() + 10.0, 33.0), 30.0, Icon::Left, "Back").clicked();
        write(ui.painter(), pos2(room.left() + 34.0, 33.0), words, bold(20.0), 400.0, TEXT);
        if back {
            self.turn_to(View::All);
        }
    }

    fn covers_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Backup");
        let items = self.keeping.kept.items.clone();
        let to = self.copies_to();
        let name = self.place().name();
        let bad: Vec<&Item> = items.iter().filter(|item| item.trouble.is_some()).collect();
        let oldest = items.iter().map(|item| item.sure).min().unwrap_or(0);
        let last = || format!("Copied to {name} {}", ago(oldest, self.now()));
        let (icon, colour, words, below) = match (&self.keeping.copying, &to) {
            (Some((name, _)), _) => (Icon::Shield, TEAL, format!("Copying {name}"), "You can go on meanwhile".to_owned()),
            (_, None) => (Icon::Drive, ORANGE, "This needs another drive".into(), "Copies on the same one could go with it".into()),
            _ if items.iter().all(|item| item.trouble == Some(Trouble::Away)) => (Icon::Drive, ORANGE, self.why(&Trouble::Away), if matches!(self.place(), To::Drive(_)) { "The older copies are on it" } else { "The older copies are in there" }.into()),
            _ if bad.len() == 1 => (Icon::Warn, ORANGE, format!("{} needs a look", bad[0].name), bad[0].trouble.as_ref().map(|why| self.why(why)).unwrap_or_default()),
            _ if bad.len() > 1 => (Icon::Warn, ORANGE, format!("{} need a look", bad.len()), bad[0].trouble.as_ref().map(|why| self.why(why)).unwrap_or_default()),
            _ if oldest == 0 => (Icon::Shield, TEAL, "Not everything’s copied yet".into(), format!("Copies go to {name}")),
            _ if self.is_late() => (Icon::Warn, ORANGE, "The copies are old".into(), last()),
            _ => (Icon::Shield, TEAL, "Everything is safe".into(), last()),
        };
        let card = hero(ui, room, icon, colour, &words, &below);
        if let Some(gone) = motion::run(&ctx, cleared(), 0.75) {
            sparks(ui.painter(), pos2(card.left() + 42.0, card.center().y), gone / 0.75);
        }
        let end = card.right_center() - vec2(18.0, 0.0);
        if self.keeping.copying.is_some() {
            spinner(ui, end - vec2(12.0, 0.0), 24.0, TEXT);
        } else {
            let wide = button_width(ui, "Copy now", false).max(78.0);
            if button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("copy now"), "Copy now", None, Kind::Main, to.is_some()) {
                self.copy_all(None, true);
            }
        }
        let wide = (room.width() - 2.0 * GAP) / 3.0;
        let (list, inside, at) = self.grid(ui, room, card.bottom() + GAP, items.len() + 1);
        for (n, item) in items.iter().enumerate() {
            let answer = tile_at(&inside, list, at, wide, n, &item.name);
            let Some((rect, painter)) = self.tile_in(&inside, &answer, n) else { continue };
            self.picture(&painter, rect, item.app, &item.name, item.game, near(&ctx, &answer));
            glow(&painter, rect, 14.0, 14, near(&ctx, &answer));
            focused(&painter, rect, 14.0, &answer);
            let foot = rect.left_bottom() + vec2(15.0, 0.0);
            write(&painter, foot - vec2(0.0, 38.0), &item.name, bold(14.5), wide - 30.0, TEXT);
            let words = if item.game || item.copies < 2 { if item.copies == 0 { sized(item.size) } else { versions(item.copies) } } else { format!("{}, {}", sized(item.size), versions(item.copies)) };
            write(&painter, foot - vec2(0.0, 18.0), &words, medium(12.5), wide - 30.0, white(205));
            let middle = pos2(rect.right() - 23.0, rect.top() + 23.0);
            let busy = self.keeping.copying.as_ref().is_some_and(|(name, _)| *name == item.name);
            if busy {
                painter.circle_filled(middle, 13.0, Color32::from_black_alpha(130));
                spinner(&inside, middle, 18.0, TEXT);
            } else if item.trouble.is_some() {
                painter.circle_filled(middle, 10.0, ORANGE);
                painter.text(middle, egui::Align2::CENTER_CENTER, "!", bold(14.0), look::PANEL);
            } else if item.sure > 0 {
                painter.circle_filled(middle, 10.0, GREEN);
                draw(&painter, middle, Icon::Tick, 12.5, 2.4, Color32::WHITE);
            }
            if answer.clicked() {
                self.turn_to(View::One(item.folder.clone()));
            }
        }
        let answer = tile_at(&inside, list, at, wide, items.len(), "Add");
        if let Some((rect, painter)) = self.tile_in(&inside, &answer, items.len()) {
            plus(&painter, rect, near(&ctx, &answer), "Add", &answer);
        }
        if answer.clicked() {
            self.turn_to(View::Add);
        }
    }

    /// The room for the tiles, a part to draw them in, and how far they're scrolled.
    fn grid(&mut self, ui: &egui::Ui, room: Rect, top: f32, many: usize) -> (Rect, egui::Ui, f32) {
        let rows = many.div_ceil(3) as f32;
        let all = rows * (TILE + GAP) - GAP;
        let list = Rect::from_min_max(pos2(room.left(), top), pos2(room.right(), WINDOW.y - EDGE));
        let Some(panel) = &mut self.panel else { return (list, part(ui, list), 0.0) };
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, 70.0);
        scroll_bar(ui.painter(), list.translate(vec2(12.0, 0.0)), all, at);
        (list, part(ui, list), at)
    }

    /// Where a tile is while the page is still coming in. None if it's out of sight.
    fn tile_in(&self, ui: &egui::Ui, answer: &egui::Response, n: usize) -> Option<(Rect, Painter)> {
        let there = enter(self.entering, n + 1);
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let rect = answer.rect;
        rect.intersects(ui.clip_rect()).then(|| (Rect::from_center_size(rect.center(), rect.size() * (0.93 + 0.07 * there)), painter))
    }

    fn picture(&mut self, painter: &Painter, rect: Rect, app: Option<u32>, name: &str, game: bool, pointed: f32) {
        match app.and_then(|app| self.face(&Target::Game(app))) {
            Some(face) => {
                game_cover(painter, rect, rect.size(), round(14.0), &face, 1.0 + 0.06 * pointed, 46.0);
                darken(painter, rect, 14.0);
            }
            None => {
                let (icon, colour) = look_of(name, game);
                painter.rect_filled(rect, round(14.0), CARD);
                let mut light = painter.clone();
                light.multiply_opacity(0.5);
                coloured(&light, rect, 14.0, colour);
                badge(painter, rect.min + vec2(35.0, 35.0), icon, colour, 40.0);
            }
        }
    }

    // ------------------------------------------------------------ adding

    fn add_page(&mut self, ui: &egui::Ui, room: Rect, first: bool) {
        let ctx = ui.ctx().clone();
        if first { title(ui, room, "Backup") } else { self.back_title(ui, room, "Add") }
        if !std::mem::replace(&mut self.keeping.asked, true) {
            self.aside(|machine| News::Offers(machine.offers()));
        }
        let to = self.copies_to();
        let offers = self.keeping.offers.clone();
        let picked: u64 = offers.iter().flatten().enumerate().filter(|(at, _)| self.keeping.picked.contains(at)).map(|(_, offer)| offer.size).sum();
        let many = self.keeping.picked.len();
        let free = self.keeping.room;
        let fits = free.is_some_and(|free| picked + (1 << 30) < free);
        let (colour, words, below) = match (&offers, &to) {
            (_, None) => (ORANGE, "This needs another drive".to_owned(), "Copies on the same one could go with it".to_owned()),
            (None, _) => (TEAL, "Looking for saves".into(), "In the usual places of your games".into()),
            (_, Some(to)) if many > 0 && !fits => (ORANGE, format!("{} picked", sized(picked)), if free.is_none() { to.away() } else { format!("That doesn’t fit {}", to.at()) }),
            (_, Some(to)) if many > 0 => (TEAL, format!("{} picked", sized(picked)), format!("Copied to {}, and older versions kept", to.name())),
            (_, Some(to)) => (TEAL, if first { "Keep it safe" } else { "Pick what to keep safe" }.into(), format!("Press what should be copied to {}", to.name())),
        };
        let card = hero(ui, room, Icon::Shield, colour, &words, &below);
        let end = card.right_center() - vec2(18.0, 0.0);
        if offers.is_none() && to.is_some() {
            spinner(ui, end - vec2(12.0, 0.0), 24.0, TEXT);
        } else if many > 0 {
            let words = if first { "Start" } else { "Add" };
            let wide = button_width(ui, words, false).max(78.0);
            if button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("start keeping"), words, None, Kind::Main, fits) {
                let mut new: Vec<usize> = self.keeping.picked.drain().collect();
                new.sort_unstable();
                let before = self.keeping.kept.items.len();
                for at in new {
                    if let Some(offer) = offers.as_ref().and_then(|offers| offers.get(at)) {
                        let taken = |folder: &str| to.as_ref().is_some_and(|to| self.machine.has_anothers(folder, to, &offer.from));
                        self.keeping.kept.add_beside(offer, taken);
                    }
                }
                self.keep_kept();
                self.turn_to(View::All);
                if self.keeping.copying.is_some() {
                    lock(&self.keeping.left).extend(self.keeping.kept.items[before..].iter().cloned());
                }
                self.copy_all(None, true);
                self.watch();
                return;
            }
        }
        let offers = offers.unwrap_or_default();
        let wide = (room.width() - 2.0 * GAP) / 3.0;
        let (list, inside, at) = self.grid(ui, room, card.bottom() + GAP, offers.len() + 1);
        for (n, offer) in offers.iter().enumerate() {
            let answer = tile_at(&inside, list, at, wide, n, &offer.name);
            let Some((rect, painter)) = self.tile_in(&inside, &answer, n) else { continue };
            self.picture(&painter, rect, offer.app, &offer.name, offer.game, near(&ctx, &answer));
            glow(&painter, rect, 14.0, 14, near(&ctx, &answer));
            focused(&painter, rect, 14.0, &answer);
            let foot = rect.left_bottom() + vec2(15.0, 0.0);
            write(&painter, foot - vec2(0.0, 38.0), &offer.name, bold(14.5), wide - 30.0, TEXT);
            write(&painter, foot - vec2(0.0, 18.0), &if offer.size < 1 << 20 { "Under 1 MB".into() } else { sized(offer.size) }, medium(12.5), wide - 30.0, white(205));
            // The ring has to be seen on a bright picture too.
            painter.circle(pos2(rect.right() - 25.0, rect.top() + 25.0), 11.0, Color32::from_black_alpha(150), Stroke::new(1.5, white(170)));
            tick(&ctx, &painter, pos2(rect.right() - 25.0, rect.top() + 25.0), 22.0, answer.id, self.keeping.picked.contains(&n));
            if answer.clicked() {
                if !self.keeping.picked.remove(&n) {
                    self.keeping.picked.insert(n);
                }
                self.sound(Sound::Tick);
            }
        }
        let answer = tile_at(&inside, list, at, wide, offers.len(), "Another folder");
        if let Some((rect, painter)) = self.tile_in(&inside, &answer, offers.len()) {
            plus(&painter, rect, near(&ctx, &answer), "Another folder", &answer);
        }
        if answer.clicked() {
            // A whole drive is refused, and adding it up first would take minutes.
            self.aside(|machine| News::Picked(machine.pick_folder().map(|path| { let size = if path.parent().is_some() { backup::size(&path) } else { 0 }; (path, size) })));
        }
    }

    // ------------------------------------------------------------ the copies of one

    fn copies_page(&mut self, ui: &egui::Ui, room: Rect, item: Item) {
        let ctx = ui.ctx().clone();
        self.back_title(ui, room, &item.name);
        let to = self.place();
        let copies = self.keeping.copies.as_ref().filter(|(folder, _)| *folder == item.folder).map(|(_, copies)| copies.clone());
        let all = copies.clone().unwrap_or_default();
        let Some(panel) = &self.panel else { return };
        // While something's copied nothing can go back, also if it was asked about already.
        let (sure, stopping) = (panel.sure && self.keeping.copying.is_none(), panel.switching.is_some());

        let top = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width(), 116.0));
        match item.app.and_then(|app| self.face(&Target::Game(app))) {
            Some(face) => {
                game_cover(ui.painter(), top, top.size(), round(14.0), &face, 1.0, 46.0);
                darken(ui.painter(), top, 14.0);
                ui.painter().rect_filled(top, round(14.0), Color32::from_black_alpha(70));
            }
            None => {
                let (icon, colour) = look_of(&item.name, item.game);
                coloured(ui.painter(), top, 14.0, colour);
                badge(ui.painter(), top.min + vec2(35.0, 33.0), icon, colour, 36.0);
            }
        }
        let foot = top.left_bottom() + vec2(17.0, 0.0);
        let (words, below) = if stopping {
            (format!("Stop copying {}?", item.name), format!("The copies {} stay", to.at()))
        } else if sure {
            ("How it is now is copied first".to_owned(), if item.app.is_some() { "Close the game. Steam may ask which saves to keep" } else if item.game { "Close the game" } else { "Newer files stay where they are" }.to_owned())
        } else if let Some(why) = &item.trouble {
            (self.why(why), if item.sure > 0 { format!("Last copied {}", ago(item.sure, self.now())) } else { "Not copied yet".into() })
        } else {
            (versions(all.len().max(item.copies)), if item.sure > 0 { format!("Checked {}", ago(item.sure, self.now())) } else { "Not copied yet".into() })
        };
        write(ui.painter(), foot - vec2(0.0, 38.0), &words, bold(17.0), 400.0, TEXT);
        write(ui.painter(), foot - vec2(0.0, 17.0), &below, medium(13.0), 400.0, white(205));
        let end = top.right_bottom() - vec2(16.0, 31.0);
        if stopping {
            let (no, yes) = two(ui, end, "Cancel", "Stop", Kind::Main);
            if (no || yes) && let Some(panel) = &mut self.panel {
                panel.switching = None;
            }
            if yes {
                self.keeping.kept.items.retain(|other| other.folder != item.folder);
                lock(&self.keeping.left).retain(|other| other.folder != item.folder);
                if let Some((name, progress)) = &self.keeping.copying && *name == item.name {
                    progress.stop.store(true, Ordering::Relaxed);
                }
                self.keep_kept();
                self.turn_to(View::All);
                return;
            }
        } else if !sure {
            let mut x = end.x;
            for words in ["Stop copying", "Show"] {
                let wide = button_width(ui, words, false);
                x -= wide;
                let rect = Rect::from_min_size(pos2(x, end.y - 17.0), vec2(wide, 34.0));
                x -= 8.0;
                // Something bright may be behind it.
                ui.painter().rect_filled(rect, round(17.0), Color32::from_black_alpha(110));
                if button(ui, rect, Id::unique(("copies", words)), words, None, Kind::Quiet, true) {
                    if words == "Show" {
                        self.machine.show(&all.first().map_or_else(|| self.machine.copies_folder(&item, &to), |copy| copy.path.clone()));
                    } else if let Some(panel) = &mut self.panel {
                        panel.switching = Some(item.folder.clone());
                    }
                }
            }
        }

        let place = Rect::from_min_max(pos2(room.left(), top.bottom() + GAP), pos2(room.right(), WINDOW.y - EDGE));
        if copies.is_none() || self.keeping.going_back {
            card(ui.painter(), place);
            spinner(ui, place.center() - vec2(0.0, 12.0), 32.0, TEXT);
            write_mid(ui.painter(), place.center() + vec2(0.0, 24.0), if copies.is_none() { "Looking" } else { "Putting it back" }, medium(13.0), 200.0, QUIET);
            return;
        }
        if all.is_empty() {
            card(ui.painter(), place);
            let (icon, words) = if item.trouble == Some(Trouble::Away) { (Icon::Drive, format!("The copies are {}", to.at())) } else { (Icon::Clock, "No copies yet".into()) };
            badge(ui.painter(), place.center() - vec2(0.0, 40.0), icon, GREY, 48.0);
            write_mid(ui.painter(), place.center() + vec2(0.0, 6.0), &words, bold(15.0), 300.0, TEXT);
            let wide = button_width(ui, "Copy now", false);
            if button(ui, Rect::from_center_size(place.center() + vec2(0.0, 42.0), vec2(wide, 34.0)), Id::unique("copy one"), "Copy now", None, Kind::Main, self.keeping.copying.is_none()) {
                self.copy_all(Some(&item.folder), true);
            }
            return;
        }
        let long = all.len() as f32 * ROW + 12.0;
        let list = Rect::from_min_size(place.min, vec2(place.width(), long.min(place.height())));
        card(ui.painter(), list);
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, list, long, ROW);
        let inside = part(ui, list.shrink2(vec2(0.0, 1.0)));
        let rows: Vec<Rect> = (0..all.len()).map(|n| Rect::from_min_size(pos2(list.left() + 6.0, list.top() + 6.0 + n as f32 * ROW - at), vec2(list.width() - if long > list.height() { 20.0 } else { 12.0 }, ROW))).collect();
        let line = rows[0].left() + 21.0;
        let now = self.now();
        let now = now as i64 + self.machine.ahead(now);
        let chosen = self.keeping.chosen.min(all.len() - 1);
        let mut wanted = None;
        for (n, (copy, rect)) in all.iter().zip(&rows).enumerate() {
            if !rect.intersects(list) {
                continue;
            }
            let answer = press(&inside, *rect, Id::unique(("copy", copy.at)), &when(copy.at, now));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(enter(self.entering, n.saturating_sub((at / ROW) as usize) + 1));
            let on = motion::turn(&ctx, answer.id.with("on"), n == chosen, motion::QUICK);
            glow(&painter, rect.shrink2(vec2(0.0, 1.0)), 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(&painter, rect.shrink2(vec2(0.0, 1.0)), 9.0, &answer);
            // One line through all the dots.
            let (up, down) = (if n == 0 { rect.center().y } else { rect.top() }, if n + 1 == all.len() { rect.center().y } else { rect.bottom() });
            painter.vline(line, up..=down, Stroke::new(2.0, Color32::from_rgb(0x3B, 0x40, 0x43)));
            painter.circle_filled(pos2(line, rect.center().y), 5.0, Color32::from_rgb(0x5B, 0x61, 0x65).lerp_to_gamma(TEAL, on));
            let end = rect.right_center() - vec2(12.0, 0.0);
            let name = when(copy.at, now);
            let asked = n == chosen && sure;
            write(&painter, rect.left_center() + vec2(44.0, 0.0), &if asked { format!("Go back to {}?", name.replace("Today", "today").replace("Yesterday", "yesterday")) } else { name }, bold(14.0), 330.0, TEXT);
            let mut x = end.x;
            if asked {
                let (no, yes) = two(&inside, end, "Cancel", "Go back", Kind::Main);
                if no || yes {
                    wanted = Some(yes);
                }
            } else {
                if n == chosen {
                    let wide = button_width(ui, "Go back", false);
                    if button(&inside, Rect::from_min_size(end - vec2(wide, 16.0), vec2(wide, 32.0)), Id::unique("go back"), "Go back", None, Kind::Main, self.keeping.copying.is_none()) && let Some(panel) = &mut self.panel {
                        panel.sure = true;
                        panel.switching = None;
                    }
                    x -= wide + 14.0;
                }
                if copy.size > 0 {
                    write_to(&painter, pos2(x, end.y), &if copy.size < 1 << 20 { "Under 1 MB".into() } else { sized(copy.size) }, medium(13.0), 100.0, QUIET);
                }
            }
            if answer.clicked() && n != chosen {
                self.keeping.chosen = n;
                self.sound(Sound::Tick);
                if let Some(panel) = &mut self.panel {
                    panel.sure = false;
                }
            }
        }
        scroll_bar(ui.painter(), list, long, at);
        if let Some(yes) = wanted {
            if let Some(panel) = &mut self.panel {
                panel.sure = false;
            }
            if yes && let Some(copy) = all.get(chosen).cloned() {
                self.keeping.going_back = true;
                self.aside(move |machine| {
                    // Tidy doesn't stop halfway through this.
                    let Some(_on) = popup::ending::under_way() else { return News::WentBack(Err("Tidy is closing".into())) };
                    News::WentBack(machine.go_back(&item, &copy, &to))
                });
            }
        }
    }
}

fn tile_at(ui: &egui::Ui, list: Rect, at: f32, wide: f32, n: usize, name: &str) -> egui::Response {
    let rect = Rect::from_min_size(list.min + vec2((n % 3) as f32 * (wide + GAP), (n / 3) as f32 * (TILE + GAP) - at), vec2(wide, TILE));
    press(ui, rect, Id::unique(("cover", n)), name)
}

/// The empty one at the end, for another.
fn plus(painter: &Painter, rect: Rect, lit: f32, words: &str, answer: &egui::Response) {
    glow(painter, rect, 14.0, 10, lit);
    let edge = rect.shrink(0.75);
    let mut points = vec![];
    for (corner, from) in [(edge.right_top() + vec2(-14.0, 14.0), 0.0), (edge.right_bottom() - vec2(14.0, 14.0), 0.25), (edge.left_bottom() + vec2(14.0, -14.0), 0.5), (edge.left_top() + vec2(14.0, 14.0), 0.75)] {
        points.extend(paint::arc(corner, 14.0, from, from + 0.25));
    }
    points.push(points[0]);
    painter.extend(egui::Shape::dashed_line(&points, Stroke::new(1.5, white(46 + (40.0 * lit) as u8)), 5.0, 4.0));
    focused(painter, rect, 14.0, answer);
    let middle = rect.center() - vec2(0.0, 14.0);
    painter.circle_filled(middle, 20.0, white(22 + (14.0 * lit) as u8));
    draw(painter, middle, Icon::Plus, 20.0, 1.8, TEXT);
    write_mid(painter, middle + vec2(0.0, 39.0), words, bold(14.0), rect.width() - 20.0, TEXT);
}
