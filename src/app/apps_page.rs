//! The apps that are installed, uninstalling one, and what it left behind.

use super::*;
use closer_page::{plural, type_in};
use tidy::apps::{self, Ended, Kind as Sort, Left, Trace};
use window::{EDGE, REMOVE, Section, TOP, UNINSTALL, hero_with, rolled, title};

const STRIP: f32 = 62.0;
const GAP: f32 = 10.0;
const HIGH: f32 = 119.0;
const ACROSS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order { #[default] Size, Newest, Name }

/// An app that's gone, and what it left.
pub struct Gone {
    trace: Box<Trace>,
    left: Vec<Left>,
    pub picked: HashSet<Sort>,
    /// On its way to the Recycle Bin.
    moving: bool,
    /// How much went there, once nothing's asked any more.
    ended: Option<u64>,
}

#[derive(Default)]
pub struct Installed {
    pub list: Vec<apps::App>,
    pub known: bool,
    asking: bool,
    /// Something changed while it was on its way.
    again: bool,
    pub typed: String,
    pub order: Order,
    pub chosen: Option<String>,
    /// How big each one's folder really is, on the drives that were looked at.
    sizes: HashMap<String, u64>,
    /// What's shown, in its order.
    rows: Option<(String, Order, bool, Vec<usize>)>,
    faces: HashMap<String, (TextureHandle, Color32)>,
    /// The one that's being uninstalled.
    pub going: Option<apps::App>,
    /// Its uninstaller ended and it was still there. Some go on by themselves.
    waiting: Option<Box<Trace>>,
    pub gone: Option<Gone>,
}

impl Installed {
    /// For the sidebar.
    pub fn many(&self) -> String {
        let many = self.list.iter().filter(|app| !app.part).count();
        if many > 0 { many.to_string() } else { String::new() }
    }

    pub fn put_away(&mut self) {
        self.typed.clear();
        self.chosen = None;
        self.rows = None;
        // What's still to be answered stays until it is.
        if self.gone.as_ref().is_some_and(|gone| gone.ended.is_some()) { self.gone = None }
    }

    fn size(&self, app: &apps::App) -> u64 { self.sizes.get(&app.id()).copied().unwrap_or(app.size) }
}

fn sized(size: u64) -> String { if size > 0 { kinds::size(size) } else { "Small".into() } }

/// When it was installed, in words.
fn installed(since: u64, now: u64) -> String {
    let (year, month, _) = tidy::backup::date((since / 86_400) as i64);
    let (this, _, _) = tidy::backup::date((now / 86_400) as i64);
    match now.saturating_sub(since) / 86_400 {
        _ if since == 0 => String::new(),
        0 => "installed today".into(),
        1..=6 => "installed this week".into(),
        _ if year == this => format!("installed in {}", window::MONTHS[month as usize - 1]),
        _ => format!("installed in {year}"),
    }
}

fn sort_look(kind: Sort) -> (Icon, Color32) {
    match kind {
        Sort::Program => (Icon::Apps, BLUE),
        Sort::Updater => (Icon::Again, VIOLET),
        Sort::Shortcuts => (Icon::Screen, ORANGE),
        Sort::Data => (Icon::Sliders, TEAL),
    }
}

/// Where that is, in a few words.
fn whereabouts(left: &Left) -> String {
    let low: Vec<String> = left.places.iter().map(|path| path.to_string_lossy().replace('\\', "/").to_lowercase()).collect();
    if left.kind == Sort::Shortcuts {
        let menu = low.iter().any(|path| path.contains("/start menu/"));
        let desk = low.iter().any(|path| !path.contains("/start menu/"));
        return match (menu, desk) { (true, true) => "Start menu and desktop", (true, false) => "Start menu", _ => "Desktop" }.into();
    }
    let of = |path: &str| {
        for (part, words) in [("/appdata/roaming/", "AppData / Roaming"), ("/appdata/local/programs/", "AppData / Local / Programs"), ("/appdata/local/", "AppData / Local"), ("/appdata/locallow/", "AppData / LocalLow"), ("/programdata/", "ProgramData"), ("/program files (x86)/", "Program Files (x86)"), ("/program files/", "Program Files")] {
            if path.contains(part) { return words.to_owned() }
        }
        path.get(..2).unwrap_or_default().to_uppercase()
    };
    match &low[..] {
        [one] => of(one),
        all if all.iter().all(|path| path.contains("/appdata/")) => format!("{} folders in AppData", all.len()),
        all => format!("{} folders", all.len()),
    }
}

/// The colour a logo mostly has, dark enough to write on. Grey ones get the colour of the name.
fn colour_of(picture: &image::RgbaImage, name: &str) -> Color32 {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0);
    for dot in picture.pixels() {
        let [r, g, b, a] = dot.0.map(f32::from);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        // Strong colours count, white letters and black edges don't.
        let much = a / 255.0 * (most - least) / 255.0;
        for (sum, part) in sum.iter_mut().zip([r, g, b]) { *sum += part * much }
        all += much;
    }
    if all < picture.pixels().len() as f32 * 0.03 { return own_colour(name) }
    let [r, g, b] = sum.map(|part| part / all);
    let scale = (200.0 / r.max(g).max(b)).min(1.4);
    Color32::from_rgb((r * scale) as u8, (g * scale) as u8, (b * scale) as u8)
}

impl App {
    /// Asks which apps there are now. The older list is shown until then.
    pub(super) fn see_apps(&mut self) {
        if std::mem::replace(&mut self.installed.asking, true) { self.installed.again = true; return }
        self.aside(|machine| News::Apps(machine.apps()));
    }

    pub(super) fn seen_apps(&mut self, apps: Vec<apps::App>) {
        let installed = &mut self.installed;
        (installed.asking, installed.known) = (false, true);
        installed.list = apps;
        installed.faces.clear();
        let is_there = |installed: &Installed, id: &str| installed.list.iter().any(|app| app.id() == id);
        if installed.chosen.as_ref().is_some_and(|id| !is_there(installed, id)) { installed.chosen = None }
        let went = installed.waiting.take_if(|trace| !installed.list.iter().any(|app| app.id() == trace.app.id()));
        self.size_apps();
        if let Some(trace) = went {
            self.aside(move |machine| { let left = machine.left_of(&trace); News::Ended(trace.app.clone(), Ended::Gone(trace, left)) });
        }
        if std::mem::take(&mut self.installed.again) { self.see_apps() }
    }

    /// What Windows has written down as an app's size is often wrong or missing. The map knows it.
    pub(super) fn size_apps(&mut self) {
        let sizes = self.installed.list.iter().filter_map(|app| {
            let home = app.home.as_ref()?.to_string_lossy().replace('\\', "/");
            let look = self.looks.get(&home.chars().next()?.to_ascii_uppercase())?;
            let mut at = 0;
            for name in home.split('/').skip(1).filter(|name| !name.is_empty()) {
                at = look.drive.folders[at].inside.iter().copied().find(|&i| look.drive.folders[i].name.eq_ignore_ascii_case(name))?;
            }
            Some((app.id(), look.drive.folders[at].total())).filter(|(_, size)| at > 0 && *size > 0)
        });
        self.installed.sizes = sizes.collect();
        self.installed.rows = None;
    }

    /// Whether a better number than Windows' own is about to come. Until then none is shown, so that it doesn't jump.
    fn is_measuring(&self, app: &apps::App) -> bool {
        let Some(letter) = app.home.as_ref().and_then(|home| home.to_string_lossy().chars().next()).map(|c| c.to_ascii_uppercase()) else { return false };
        let Some(now) = self.looking.as_ref().map(|(letter, _)| *letter).or(self.readying.as_ref().map(|(letter, ..)| *letter)) else { return false };
        let is_next = || self.prefs.keep_maps && !self.looked.contains_key(&letter) && self.spaces.iter().any(|space| space.letter == letter && !space.loose);
        !self.looks.contains_key(&letter) && (now == letter || is_next())
    }

    fn uninstall_chosen(&mut self) {
        let Some(app) = self.installed.list.iter().find(|app| Some(app.id()) == self.installed.chosen).cloned() else { return };
        if self.installed.going.is_some() { return }
        self.installed.going = Some(app.clone());
        self.installed.waiting = None;
        self.aside(move |machine| { let end = machine.remove_app(&app); News::Ended(app, end) });
    }

    pub(super) fn app_ended(&mut self, app: apps::App, end: Ended) {
        self.installed.going = None;
        match end {
            Ended::Gone(trace, left) => {
                let picked = left.iter().map(|left| left.kind).filter(|kind| kind.safe()).collect();
                let ended = left.is_empty().then_some(0);
                self.installed.gone = Some(Gone { trace, left, picked, moving: false, ended });
                self.installed.chosen = None;
                self.turn_apps();
                self.sound(if ended.is_some() { Sound::Done } else { Sound::Page });
                if ended.is_some() { motion::begin(&self.ctx, cleared()) }
                self.see_apps();
                self.refresh(true);
                self.look_everywhere_later();
            }
            Ended::Still(trace) => {
                self.installed.waiting = Some(trace);
                self.say_bad(format!("{} is still installed", app.name));
                self.see_apps();
            }
            Ended::Failed(why) => {
                self.say_bad(why);
                self.see_apps();
            }
        }
    }

    /// The page starts over, if it's the one that's seen.
    fn turn_apps(&mut self) {
        let ctx = self.ctx.clone();
        if let Some(panel) = self.panel.as_mut().filter(|panel| panel.section == Section::Apps) { panel.turn(&ctx) }
    }

    fn clear_left(&mut self) {
        let Some(gone) = self.installed.gone.as_mut().filter(|gone| !gone.moving) else { return };
        let agreed: Vec<Left> = gone.left.iter().filter(|left| gone.picked.contains(&left.kind)).cloned().collect();
        if agreed.is_empty() { return }
        gone.moving = true;
        let trace = gone.trace.clone();
        self.aside(move |machine| News::ClearedLeft(machine.clear_left(&trace, &agreed)));
    }

    pub(super) fn cleared_left(&mut self, ends: Vec<(Sort, u64, Result<(), String>)>) {
        let Some(gone) = &mut self.installed.gone else { return };
        gone.moving = false;
        let mut bad = None;
        let mut size = 0;
        for (kind, had, end) in ends {
            match end {
                Ok(()) => {
                    size += had;
                    gone.left.retain(|left| left.kind != kind);
                    gone.picked.remove(&kind);
                }
                Err(why) => bad = Some(why),
            }
        }
        if let Some(why) = bad {
            self.say_bad(why);
        } else {
            gone.ended = Some(size);
            self.turn_apps();
            motion::begin(&self.ctx, cleared());
            self.sound(Sound::Done);
        }
        self.refresh(true);
        self.look_everywhere_later();
    }

    /// Escape and the arrow. False if there was nothing to go back from.
    pub(super) fn leave_app(&mut self) -> bool {
        if self.installed.gone.as_ref().is_some_and(|gone| !gone.moving) {
            self.installed.gone = None;
            self.turn_apps();
            self.sound(Sound::Page);
            return true;
        }
        if !self.installed.typed.is_empty() { self.installed.typed.clear(); return true }
        self.installed.chosen.take().is_some()
    }

    /// An app's own logo and its colour, or its first letter.
    fn app_face(&mut self, painter: &Painter, rect: Rect, app: &apps::App) -> Color32 {
        let Some(picture) = &app.picture else {
            letter(painter, rect, rect.width() * 0.25, &app.name, own_colour(&app.name));
            return own_colour(&app.name);
        };
        let (texture, colour) = self.installed.faces.entry(app.id()).or_insert_with(|| {
            let dots = egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw());
            (painter.ctx().load_texture("app", dots, egui::TextureOptions::LINEAR), colour_of(picture, &app.name))
        });
        cover(painter, rect, egui::CornerRadius::ZERO, texture, Color32::WHITE);
        *colour
    }

    // ------------------------------------------------------------ what's seen

    pub(super) fn apps_page(&mut self, ui: &egui::Ui, room: Rect) {
        // Back from the uninstaller's own window.
        if self.installed.waiting.is_some() && ui.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::WindowFocused(true)))) { self.see_apps() }
        match self.installed.gone.take() {
            Some(gone) if gone.ended.is_some() => self.all_gone(ui, room, gone),
            Some(gone) => self.left_page(ui, room, gone),
            None => self.app_grid(ui, room),
        }
    }

    #[cfg(test)]
    pub(super) fn installed_rows(&mut self) -> Vec<usize> { self.sift() }

    fn sift(&mut self) -> Vec<usize> {
        let installed = &mut self.installed;
        if let Some((typed, order, with, rows)) = &installed.rows && (typed, *order, *with) == (&installed.typed, installed.order, self.prefs.parts) { return rows.clone() }
        let wanted = installed.typed.trim().to_lowercase();
        let parts = self.prefs.parts;
        let mut rows: Vec<usize> = (0..installed.list.len()).filter(|&at| {
            let app = &installed.list[at];
            (parts || !app.part) && (wanted.is_empty() || app.name.to_lowercase().contains(&wanted) || app.maker.to_lowercase().contains(&wanted))
        }).collect();
        match installed.order {
            Order::Size => rows.sort_by_key(|&at| std::cmp::Reverse(installed.size(&installed.list[at]))),
            Order::Newest => rows.sort_by_key(|&at| std::cmp::Reverse(installed.list[at].since)),
            Order::Name => {}
        }
        installed.rows = Some((installed.typed.clone(), installed.order, parts, rows.clone()));
        rows
    }

    fn app_grid(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Apps");
        // A message is shown in the same spot.
        let free = 1.0 - self.toasting();
        if free > 0.0 { self.app_top(ui, room, free) }

        let area = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.right(), WINDOW.y - EDGE - STRIP - 12.0));
        let rows = self.sift();
        if !self.installed.known {
            spinner(ui, area.center(), 34.0, TEXT);
            return;
        }
        if rows.is_empty() {
            // Store apps are only in Windows' own list.
            write_mid(ui.painter(), area.center() - vec2(0.0, 26.0), "No app like that here", bold(16.0), 400.0, TEXT);
            let wide = button_width(ui, "Look in Windows", false);
            if button(ui, Rect::from_center_size(area.center() + vec2(0.0, 16.0), vec2(wide, 34.0)), Id::unique("in windows"), "Look in Windows", None, Kind::Quiet, true) { self.machine.uninstall(None) }
        }
        let wide = (area.width() - (ACROSS - 1) as f32 * GAP) / ACROSS as f32;
        let lines = rows.len().div_ceil(ACROSS);
        let all = lines as f32 * (HIGH + GAP) - GAP;
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, area, all, HIGH + GAP);
        scroll_bar(ui.painter(), area.translate(vec2(12.0, 0.0)), all, at);
        let inside = part(ui, area);
        let first = (at / (HIGH + GAP)) as usize;
        let mut select = None;
        for (nth, &which) in rows.iter().enumerate().skip(first * ACROSS).take(5 * ACROSS) {
            let rest = Rect::from_min_size(pos2(area.left() + (nth % ACROSS) as f32 * (wide + GAP), area.top() + (nth / ACROSS) as f32 * (HIGH + GAP) - at), vec2(wide, HIGH));
            if !rest.intersects(area) { continue }
            let app = self.installed.list[which].clone();
            let id = app.id();
            let answer = press(&inside, rest, Id::unique(("app", &id)), &app.name);
            let there = enter(self.entering, nth - first * ACROSS);
            let rect = Rect::from_center_size(rest.center(), rest.size() * (0.93 + 0.07 * there));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            let on = self.installed.chosen.as_ref() == Some(&id);
            let lit = near(&ctx, &answer);
            painter.rect_filled(rect, round(13.0), CARD);
            glow(&painter, rect, 13.0, 14, lit);
            let chosen = motion::turn(&ctx, answer.id.with("on"), on, motion::QUICK);
            if chosen > 0.0 { painter.rect_stroke(rect.shrink(1.5 * (1.0 - chosen)), round(13.0), Stroke::new(2.0, Color32::WHITE.gamma_multiply(chosen)), egui::StrokeKind::Inside); }
            focused(&painter, rect, 13.0, &answer);
            self.app_face(&painter, Rect::from_center_size(pos2(rect.center().x, rect.top() + 39.0), Vec2::splat(44.0 + 2.0 * lit)), &app);
            write_mid(&painter, pos2(rect.center().x, rect.top() + 79.0), &app.name, bold(13.5), wide - 22.0, TEXT);
            let line = pos2(rect.center().x, rect.top() + 98.0);
            if self.is_measuring(&app) {
                painter.rect_filled(Rect::from_center_size(line, vec2(38.0, 7.0)), round(3.5), Color32::from_white_alpha(16));
            } else {
                write_mid(&painter, line, &app.within.as_ref().map_or_else(|| sized(self.installed.size(&app)), |whole| format!("In {whole}")), medium(12.5), wide - 22.0, QUIET);
            }
            if answer.clicked() { select = Some(if on { None } else { Some(id) }) }
        }
        if let Some(select) = select {
            self.installed.chosen = select;
            self.sound(Sound::Tick);
        }
        self.app_strip(ui, room, &rows);
    }

    /// What to look for, and in which order.
    fn app_top(&mut self, ui: &egui::Ui, room: Rect, free: f32) {
        let ctx = ui.ctx().clone();
        let mut ui = egui::Ui::new(ctx.clone(), Id::unique("app top"), egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(room));
        ui.set_opacity(free);
        let ui = &ui;
        const ORDERS: [(Order, &str); 3] = [(Order::Size, "Size"), (Order::Newest, "Newest"), (Order::Name, "Name")];
        let end = pos2(room.right() - 32.0, 33.0);
        let on = ORDERS.iter().position(|(order, _)| *order == self.installed.order).unwrap_or(0);
        if let Some(at) = segments(ui, end, "app order", &ORDERS.map(|(_, name)| name), on).filter(|at| *at != on) {
            self.installed.order = ORDERS[at].0;
            self.to_top(&ctx);
            self.sound(Sound::Tick);
        }
        let right = end.x - closer_page::segments_width(ui, &ORDERS.map(|(_, name)| name)) - 10.0;
        let before = self.installed.typed.clone();
        type_in(ui, Rect::from_min_max(pos2(right - 184.0, 18.0), pos2(right, 48.0)), Id::unique("app typed"), &mut self.installed.typed, "Search");
        if self.installed.typed != before { self.to_top(&ctx) }
    }

    fn to_top(&mut self, ctx: &egui::Context) {
        if let Some(panel) = &mut self.panel { panel.scroll = 0.0 }
        motion::jump(ctx, rolled(), 0.0);
    }

    /// What's known about the one that's chosen, and the button that uninstalls it.
    fn app_strip(&mut self, ui: &egui::Ui, room: Rect, rows: &[usize]) {
        let rect = Rect::from_min_size(pos2(room.left(), WINDOW.y - EDGE - STRIP), vec2(room.width(), STRIP));
        card(ui.painter(), rect);
        let end = rect.right_center() - vec2(14.0, 0.0);
        let chosen = self.installed.going.clone().or_else(|| self.installed.list.iter().find(|app| Some(app.id()) == self.installed.chosen).cloned());
        let Some(app) = chosen else {
            // With nothing found the button is in the middle of the page.
            let none = rows.is_empty();
            let everything: Vec<usize>;
            let rows = if none { everything = (0..self.installed.list.len()).filter(|&at| !self.installed.list[at].part).collect(); &everything } else { rows };
            let all: u64 = rows.iter().map(|&at| self.installed.size(&self.installed.list[at])).sum();
            let left = rect.left_center() + vec2(18.0, 0.0);
            write(ui.painter(), left - vec2(0.0, 9.5), &plural(rows.len() as u64, "app"), bold(14.5), 300.0, TEXT);
            write(ui.painter(), left + vec2(0.0, 10.0), &if rows.iter().any(|&at| self.is_measuring(&self.installed.list[at])) { "Measuring".into() } else { format!("{} together", kinds::size(all)) }, medium(12.5), 300.0, QUIET);
            let wide = button_width(ui, "Store apps", false);
            if !none && button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("store apps"), "Store apps", None, Kind::Quiet, true) { self.machine.uninstall(None) }
            return;
        };
        self.app_face(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(33.0, 0.0), Vec2::splat(38.0)), &app);
        let left = rect.left_center() + vec2(64.0, 0.0);
        if self.installed.going.is_some() {
            write(ui.painter(), left - vec2(0.0, 9.5), &format!("Uninstalling {}", app.name), bold(14.5), 420.0, TEXT);
            write(ui.painter(), left + vec2(0.0, 10.0), "Its own window may ask you something", medium(12.5), 420.0, QUIET);
            spinner(ui, end - vec2(14.0, 0.0), 22.0, TEXT);
            return;
        }
        let wide = button_width(ui, UNINSTALL, false);
        let place = Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0));
        let (done, near) = hold(ui, place, Id::unique("uninstall"), UNINSTALL, Kind::Danger, held_for(app.id()), true);
        let mut x = place.left() - 8.0;
        if let Some(home) = &app.home {
            let wide = button_width(ui, "Show", false);
            x -= wide;
            if button(ui, Rect::from_min_size(pos2(x, end.y - 17.0), vec2(wide, 34.0)), Id::unique("show app"), "Show", None, Kind::Quiet, true) { self.machine.show(home) }
        }
        let room = x - left.x - 8.0;
        write(ui.painter(), left - vec2(0.0, 9.5), &app.name, bold(14.5), room, TEXT);
        let about = [Some(self.installed.size(&app)).filter(|size| *size > 0 && !self.is_measuring(&app)).map(kinds::size), Some(installed(app.since, self.now())).filter(|words| !words.is_empty())];
        let about = about.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let mut about = if near { "Runs its own uninstaller".to_owned() } else if let Some(whole) = &app.within { format!("A part of {whole}") } else if app.part { "Other apps may need this one".into() } else { about };
        if let Some(first) = about.get(..1).map(str::to_uppercase) { about.replace_range(..1, &first) }
        write(ui.painter(), left + vec2(0.0, 10.0), &about, medium(12.5), room, QUIET);
        if done { self.uninstall_chosen() }
    }

    fn left_page(&mut self, ui: &egui::Ui, room: Rect, mut gone: Gone) {
        let ctx = ui.ctx().clone();
        let app = gone.trace.app.clone();
        let back = !gone.moving && icon_button(ui, pos2(room.left() + 10.0, 33.0), 30.0, Icon::Left, "Back").clicked();
        write(ui.painter(), pos2(room.left() + 34.0, 33.0), &app.name, bold(20.0), 330.0, TEXT);
        let all: u64 = gone.left.iter().map(|left| left.size).sum();
        // Its colour is only known once its logo has been drawn.
        let colour = app.picture.as_ref().map_or_else(|| own_colour(&app.name), |picture| self.installed.faces.get(&app.id()).map_or_else(|| colour_of(picture, &app.name), |face| face.1));
        let hero = hero_with(ui, room, colour, &format!("{} is gone", app.name), &if all > 0 { format!("{} stayed behind", kinds::size(all)) } else { "A little stayed behind".into() }, |painter, tile| {
            self.app_face(painter, tile, &app);
        });
        let foot = Rect::from_min_size(pos2(room.left(), WINDOW.y - EDGE - STRIP), vec2(room.width(), STRIP));
        const GAP: f32 = 12.0;
        let area = Rect::from_min_max(pos2(room.left(), hero.bottom() + GAP), pos2(room.right(), foot.top() - GAP));
        let many = gone.left.len();
        // Three go beside each other, four in two rows.
        let across = if many == 4 { 2 } else { many };
        let size = vec2((area.width() - (across - 1) as f32 * GAP) / across as f32, if many == 4 { (area.height() - GAP) / 2.0 } else { area.height() });
        for (at, left) in gone.left.iter().enumerate() {
            let rest = Rect::from_min_size(area.min + vec2((at % across) as f32 * (size.x + GAP), (at / across) as f32 * (size.y + GAP)), size);
            let answer = press(ui, rest, Id::unique(("left", left.kind)), left.kind.name());
            let there = enter(self.entering, at + 1);
            let rect = Rect::from_center_size(rest.center(), rest.size() * (0.93 + 0.07 * there));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            painter.rect_filled(rect, round(14.0), CARD);
            let on = gone.picked.contains(&left.kind);
            let (icon, colour) = sort_look(left.kind);
            let mut light = painter.clone();
            light.multiply_opacity(0.42 * motion::turn(&ctx, answer.id.with("light"), on, motion::SMOOTH));
            coloured(&light, rect, 14.0, colour);
            glow(&painter, rect, 14.0, 13, near(&ctx, &answer));
            focused(&painter, rect, 14.0, &answer);
            // The high ones have room for a big one.
            if many < 4 { badge(&painter, rect.center() - vec2(0.0, 12.0), icon, colour, 88.0) } else { badge(&painter, rect.min + vec2(37.0, 37.0), icon, colour, 42.0) }
            let much = if left.kind == Sort::Shortcuts { left.places.len().to_string() } else if left.size > 0 { kinds::size(left.size) } else { "Empty".into() };
            let much = write_to(&painter, rect.right_bottom() - vec2(16.0, 22.0), &much, bold(14.0), 90.0, TEXT);
            write(&painter, rect.left_bottom() + vec2(16.0, -43.0), left.kind.name(), bold(14.5), size.x - 30.0, TEXT);
            write(&painter, rect.left_bottom() + vec2(16.0, -22.0), &if size.x < 230.0 { whereabouts(left).split(" / ").next().unwrap_or_default().to_owned() } else { whereabouts(left) }, medium(13.0), much.left() - rect.left() - 24.0, QUIET);
            tick(&ctx, &painter, pos2(rect.right() - 26.0, rect.top() + 27.0), 22.0, answer.id, on);
            let shown = Rect::from_center_size(pos2(rect.right() - 58.0, rect.top() + 27.0), Vec2::splat(28.0));
            let show = press(ui, shown, Id::unique(("show left", left.kind)), "Show");
            let lit = near(&ctx, &show);
            glow(&painter, shown, 8.0, 24, lit);
            focused(&painter, shown, 8.0, &show);
            draw(&painter, shown.center(), Icon::Folder, 15.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
            if show.clicked() {
                left.places.iter().take(4).for_each(|path| self.machine.show(path));
            } else if answer.clicked() && !gone.moving {
                if !gone.picked.remove(&left.kind) { gone.picked.insert(left.kind); }
                self.sound(Sound::Tick);
            }
        }

        card(ui.painter(), foot);
        let size: u64 = gone.left.iter().filter(|left| gone.picked.contains(&left.kind)).map(|left| left.size).sum();
        let (first, second) = match () {
            () if gone.moving => ("Moving".to_owned(), "This can take a moment"),
            () if gone.picked.is_empty() => ("Nothing picked".into(), "All of it stays"),
            () => (if size > 0 { format!("{} picked", kinds::size(counting(&ctx, "left", size))) } else { "Picked".into() }, if gone.picked.contains(&Sort::Data) { "Your settings go to the Recycle Bin too" } else { "Goes to the Recycle Bin" }),
        };
        let left = foot.left_center() + vec2(18.0, 0.0);
        write(ui.painter(), left - vec2(0.0, 9.5), &first, bold(14.5), 300.0, TEXT);
        write(ui.painter(), left + vec2(0.0, 10.0), second, medium(12.5), 300.0, QUIET);
        let mut end = foot.right_center() - vec2(14.0, 0.0);
        let (mut keep, mut done) = (false, false);
        if gone.moving {
            spinner(ui, end - vec2(14.0, 0.0), 22.0, TEXT);
        } else {
            if !gone.picked.is_empty() {
                let wide = button_width(ui, REMOVE, false);
                let mut what: Vec<(Sort, u64)> = gone.left.iter().filter(|left| gone.picked.contains(&left.kind)).map(|left| (left.kind, left.size)).collect();
                what.sort_by_key(|(kind, _)| *kind as usize);
                done = hold(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("remove left"), REMOVE, Kind::Danger, held_for((app.id(), what)), true).0;
                end.x -= wide + 8.0;
            }
            let wide = button_width(ui, "Keep all", false);
            keep = button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("keep all"), "Keep all", None, Kind::Quiet, true);
        }
        self.installed.gone = Some(gone);
        if done { self.clear_left() }
        if keep || back { self.leave_app(); }
    }

    /// Nothing's asked any more.
    fn all_gone(&mut self, ui: &egui::Ui, room: Rect, gone: Gone) {
        let ctx = ui.ctx().clone();
        let app = gone.trace.app.clone();
        let middle = pos2(room.center().x, 208.0);
        let there = enter(self.entering, 1);
        let face = Rect::from_center_size(middle, Vec2::splat(92.0 * (0.9 + 0.1 * there)));
        if let Some(gone) = motion::run(&ctx, cleared(), 0.75) { sparks(ui.painter(), middle, gone / 0.75 * 1.0) }
        self.app_face(ui.painter(), face, &app);
        let spot = face.right_bottom() - vec2(5.0, 5.0);
        ui.painter().circle_filled(spot, 18.0, look::PANEL);
        ui.painter().circle_filled(spot, 14.0 * there, GREEN);
        draw(ui.painter(), spot, Icon::Tick, 17.0, 2.3, Color32::WHITE);
        write_mid(ui.painter(), middle + vec2(0.0, 84.0), &format!("{} is gone", app.name), bold(20.0), 520.0, TEXT);
        let kept = gone.left.iter().map(|left| left.kind.name()).collect::<Vec<_>>();
        let words = match (gone.ended.unwrap_or(0), &kept[..]) {
            (0, []) if gone.left.is_empty() => "Nothing stayed behind".to_owned(),
            (0, _) => "What you picked is in the Recycle Bin".into(),
            (size, []) => format!("{} more in the Recycle Bin", kinds::size(size)),
            (size, [one]) => format!("{} more in the Recycle Bin. {one} stayed", kinds::size(size)),
            (size, _) => format!("{} more in the Recycle Bin", kinds::size(size)),
        };
        write_mid(ui.painter(), middle + vec2(0.0, 110.0), &words, medium(14.0), 520.0, QUIET);
        let wide = button_width(ui, "All apps", false).max(96.0);
        let done = button(ui, Rect::from_center_size(middle + vec2(0.0, 156.0), vec2(wide, 36.0)), Id::unique("all apps"), "All apps", None, Kind::Main, true);
        self.installed.gone = Some(gone);
        if done { self.leave_app(); }
    }
}
