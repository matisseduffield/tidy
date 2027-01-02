//! The apps that are installed, uninstalling one, and what it left behind.

use super::*;
use closer_page::{plural, type_in};
use tidy::apps::{self, Ended, Kind as Sort, Left, Trace};
use window::{EDGE, MONTHS, REMOVE, Section, TOP, UNINSTALL, rolled, title};

/// The lines of the table, its two ends, and what opens under a line.
const LINE: f32 = 34.0;
const HEAD: f32 = 32.0;
const SUM: f32 = 38.0;
const OPEN: f32 = 137.0;
/// Where each column starts, from the table's left.
const LOGO: f32 = 40.0;
const WHEN: f32 = 216.0;
const MAKER: f32 = 332.0;
const STATE: f32 = 436.0;
/// Logos are a lot bigger than a line, so they're made smaller in steps.
const SMALLER: egui::TextureOptions = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
const PAPER: Color32 = Color32::from_rgb(0x19, 0x1B, 0x1D);
const BIG: u64 = 1 << 30;
const NEW: u64 = 30 * 86_400;

/// What the table is sorted by, in the order of its columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order { Name, Newest, Maker, Startup, #[default] Size }

/// Which of them are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab { #[default] All, Big, New, Startup }

impl Tab {
    const ALL: [(Self, &str); 4] = [(Self::All, "All"), (Self::Big, "Big"), (Self::New, "New"), (Self::Startup, "At startup")];
}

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
    /// The other way round.
    pub flipped: bool,
    pub tab: Tab,
    /// The one that's open.
    pub chosen: Option<String>,
    /// The one that was open before, while it closes.
    before: Option<String>,
    /// What those that were opened take up.
    pub wholes: HashMap<String, Vec<Left>>,
    /// How big each one's folder really is, on the drives that were looked at.
    sizes: HashMap<String, u64>,
    pub faces: HashMap<String, TextureHandle>,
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
        (self.chosen, self.before, self.tab) = (None, None, Tab::All);
        // What's still to be answered stays until it is.
        if self.gone.as_ref().is_some_and(|gone| gone.ended.is_some()) { self.gone = None }
    }

    fn size(&self, app: &apps::App) -> u64 { self.sizes.get(&app.id()).copied().unwrap_or(app.size) }
}

fn sized(size: u64) -> String { if size >= 1 << 20 { kinds::size(size) } else { "< 1 MB".into() } }

/// `14 Mar` and the year.
fn day(since: u64) -> Option<(String, String)> {
    let (year, month, day) = tidy::backup::date((since / 86_400) as i64);
    (since > 0).then(|| (format!("{day} {}", &MONTHS[month as usize - 1][..3]), year.to_string()))
}

/// A folder's path without what's the same for everyone.
fn short(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let from = parts.iter().position(|part| part.eq_ignore_ascii_case("AppData")).unwrap_or_else(|| usize::from(parts.get(1).is_some_and(|part| part.to_lowercase().starts_with("program"))));
    parts[from..].join(" / ")
}

/// A small label, from its left middle.
fn pill(painter: &Painter, at: Pos2, words: &str, icon: Option<Icon>, ink: Color32, fill: Color32) -> Rect {
    let galley = layout(painter, words, medium(11.5), 200.0, ink);
    let more = if icon.is_some() { 15.0 } else { 0.0 };
    let rect = Rect::from_min_size(at - vec2(0.0, 10.0), vec2(galley.size().x + 14.0 + more, 20.0));
    painter.rect_filled(rect, round(6.0), fill);
    if let Some(icon) = icon { draw(painter, at + vec2(12.5, 0.0), icon, 12.0, 1.6, ink) }
    painter.galley(pos2(at.x + 7.0 + more, at.y - galley.size().y / 2.0), galley, ink);
    rect
}

/// Points right, and down once it's turned.
fn chevron(painter: &Painter, at: Pos2, turned: f32, ink: Color32) {
    let turn = egui::emath::Rot2::from_angle(turned * std::f32::consts::FRAC_PI_2);
    paint::line(painter, &[vec2(-1.8, -3.6), vec2(1.8, 0.0), vec2(-1.8, 3.6)].map(|point| at + turn * point), false, 1.5, ink);
}

/// The square tick of a line in a table.
fn boxed(ctx: &egui::Context, painter: &Painter, middle: Pos2, id: Id, on: bool) {
    let there = motion::turn(ctx, id.with("box"), on, motion::QUICK);
    let rect = Rect::from_center_size(middle, Vec2::splat(16.0));
    painter.rect_stroke(rect, round(5.0), Stroke::new(1.5, white(56).gamma_multiply(1.0 - there)), egui::StrokeKind::Inside);
    painter.rect_filled(Rect::from_center_size(middle, rect.size() * (0.7 + 0.3 * there)), round(5.0), BLUE.gamma_multiply(there));
    draw(painter, middle, Icon::Tick, 11.0, 2.3, Color32::WHITE.gamma_multiply(there));
}

/// The table's paper, with a darker line at its top and bottom. Gives back the room between them.
fn paper(painter: &Painter, rect: Rect, foot: f32) -> Rect {
    let ends = |nw: u8, sw: u8| egui::CornerRadius { nw, ne: nw, sw, se: sw };
    let between = Rect::from_min_max(rect.min + vec2(0.0, HEAD), rect.max - vec2(0.0, foot));
    painter.rect_filled(rect, round(13.0), PAPER);
    painter.rect_filled(rect.with_max_y(between.top()), ends(13, 0), CARD);
    painter.rect_filled(rect.with_min_y(between.bottom()), ends(0, 13), CARD);
    for y in [between.top(), between.bottom()] { painter.hline(rect.x_range(), y, Stroke::new(1.0, white(18))); }
    painter.rect_stroke(rect, round(13.0), Stroke::new(1.0, white(18)), egui::StrokeKind::Inside);
    between
}

fn sort_look(kind: Sort) -> (Icon, Color32) {
    match kind {
        Sort::Program => (Icon::Apps, BLUE),
        Sort::Updater => (Icon::Again, VIOLET),
        Sort::Shortcuts => (Icon::Screen, ORANGE),
        Sort::Startup => (Icon::Rocket, Color32::from_rgb(0xE8, 0x5B, 0x92)),
        Sort::Data => (Icon::Sliders, TEAL),
    }
}

fn pick(picked: &mut HashSet<Sort>, kind: Sort) { if !picked.remove(&kind) { picked.insert(kind); } }

/// Where that is, in a few words.
fn whereabouts(left: &Left) -> String {
    let low: Vec<String> = left.places.iter().map(|path| path.to_string_lossy().replace('\\', "/").to_lowercase()).collect();
    if left.kind == Sort::Startup { return popup::here("Windows’ startup list", "The startup list").into() }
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
        installed.wholes.clear();
        let is_there = |installed: &Installed, id: &str| installed.list.iter().any(|app| app.id() == id);
        if installed.chosen.as_ref().is_some_and(|id| !is_there(installed, id)) { installed.chosen = None }
        let went = installed.waiting.take_if(|trace| !installed.list.iter().any(|app| app.id() == trace.app.id()));
        self.size_apps();
        self.see_whole();
        if let Some(trace) = went {
            self.aside(move |machine| { let left = machine.left_of(&trace); News::Ended(trace.app.clone(), Ended::Gone(trace, left)) });
        }
        if std::mem::take(&mut self.installed.again) { self.see_apps() }
    }

    /// Asks what the open one takes up.
    fn see_whole(&mut self) {
        let Some(app) = self.installed.list.iter().find(|app| Some(app.id()) == self.installed.chosen).filter(|app| !self.installed.wholes.contains_key(&app.id())).cloned() else { return };
        self.aside(move |machine| News::Whole(app.id(), machine.whole_of(&app)));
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
        // One that went late says nothing about another one that's on its way since.
        self.installed.going.take_if(|going| going.id() == app.id());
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
        self.installed.before = self.installed.chosen.take();
        self.installed.before.is_some()
    }

    /// An app's own logo, or its first letter.
    fn app_face(&mut self, painter: &Painter, rect: Rect, app: &apps::App) {
        let Some(picture) = &app.picture else { return letter(painter, rect, rect.width() * 0.25, &app.name, own_colour(&app.name)) };
        let texture = self.installed.faces.entry(app.id()).or_insert_with(|| {
            let dots = egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw());
            painter.ctx().load_texture("app", dots, SMALLER)
        });
        cover(painter, rect, egui::CornerRadius::ZERO, texture, Color32::WHITE);
    }

    // ------------------------------------------------------------ what's seen

    pub(super) fn apps_page(&mut self, ui: &egui::Ui, room: Rect) {
        // Back from the uninstaller's own window.
        if self.installed.waiting.is_some() && ui.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::WindowFocused(true)))) { self.see_apps() }
        match self.installed.gone.take() {
            Some(gone) if gone.ended.is_some() => self.all_gone(ui, room, gone),
            Some(gone) => self.left_page(ui, room, gone),
            None => self.app_table(ui, room),
        }
    }

    #[cfg(test)]
    pub(super) fn installed_rows(&mut self) -> Vec<usize> { self.sift(self.installed.tab) }

    /// Whether it starts along with Windows. That may have been switched since on the page for it.
    fn boots(&self, app: &apps::App) -> bool { app.boots.iter().any(|id| self.starts.iter().any(|start| start.on && start.id() == *id)) }

    /// The same for all of them at once, which is asked for with every picture that's drawn.
    fn all_boots(&self) -> impl Fn(&apps::App) -> bool + use<> {
        let along: HashSet<String> = self.starts.iter().filter(|start| start.on).map(Start::id).collect();
        move |app| app.boots.iter().any(|id| along.contains(id))
    }

    fn sift(&self, tab: Tab) -> Vec<usize> {
        let installed = &self.installed;
        let wanted = installed.typed.trim().to_lowercase();
        let app = |at: usize| &installed.list[at];
        let boots = self.all_boots();
        let mut rows: Vec<usize> = (0..installed.list.len()).filter(|&at| {
            let app = app(at);
            let is_on = match tab {
                Tab::All => true,
                Tab::Big => installed.size(app) >= BIG,
                Tab::New => app.since > 0 && self.now().saturating_sub(app.since) < NEW,
                Tab::Startup => boots(app),
            };
            is_on && (self.prefs.parts || !app.part) && (wanted.is_empty() || app.name.to_lowercase().contains(&wanted) || app.maker.to_lowercase().contains(&wanted))
        }).collect();
        // They come in the order of their names, and that's kept among those that are the same.
        use std::cmp::Reverse;
        match installed.order {
            Order::Name => {}
            Order::Newest => rows.sort_by_key(|&at| Reverse(app(at).since)),
            // Those without one come last.
            Order::Maker => rows.sort_by_cached_key(|&at| (app(at).maker.is_empty(), app(at).maker.to_lowercase())),
            Order::Startup => rows.sort_by_cached_key(|&at| (!boots(app(at)), !app(at).boots_known)),
            Order::Size => rows.sort_by_cached_key(|&at| Reverse(installed.size(app(at)))),
        }
        if installed.flipped { rows.reverse() }
        rows
    }

    fn app_table(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Apps");
        let wide = button_width(ui, popup::here("Store apps", "App store"), false);
        if button(ui, Rect::from_center_size(pos2(room.right() - 32.0 - wide / 2.0, 33.0), vec2(wide, 30.0)), Id::unique("store apps"), popup::here("Store apps", "App store"), None, Kind::Quiet, true) { self.machine.uninstall(None) }
        self.app_tabs(ui, room);
        let table = Rect::from_min_max(pos2(room.left(), TOP + 42.0), pos2(room.right(), WINDOW.y - EDGE));
        let area = paper(ui.painter(), table, SUM);
        self.app_heads(ui, table);
        let rows = self.sift(self.installed.tab);
        self.app_sum(ui, table, &rows);
        if !self.installed.known {
            spinner(ui, area.center(), 34.0, TEXT);
            return;
        }
        if rows.is_empty() { return self.no_apps(ui, area) }

        // Two can be on the move: one that opens and one that closes.
        let turned = |id: &str| motion::turn(&ctx, Id::unique(("app open", id)), self.installed.chosen.as_deref() == Some(id), motion::SMOOTH);
        let mut opened: Vec<(usize, f32)> = rows.iter().enumerate().filter_map(|(nth, &at)| {
            let id = self.installed.list[at].id();
            (self.installed.chosen.as_ref() == Some(&id) || self.installed.before.as_ref() == Some(&id)).then(|| (nth, turned(&id)))
        }).collect();
        opened.retain(|(_, there)| *there > 0.0);
        let above = |nth: usize| nth as f32 * LINE + opened.iter().filter(|(at, _)| *at < nth).map(|(_, there)| there * OPEN).sum::<f32>();
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, area, above(rows.len()), 2.0 * LINE);
        let inside = part(ui, area.shrink2(vec2(1.0, 0.0)));
        let first = rows.iter().enumerate().position(|(nth, _)| above(nth + 1) > at).unwrap_or(0);
        let mut select = None;
        for (nth, &which) in rows.iter().enumerate().skip(first) {
            let top = area.top() + above(nth) - at;
            if top > area.bottom() { break }
            let rest = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), LINE));
            let app = self.installed.list[which].clone();
            let id = app.id();
            let there = opened.iter().find(|(at, _)| *at == nth).map_or(0.0, |(_, there)| *there);
            let placed = enter(self.entering, nth - first);
            let answer = press(&inside, rest, Id::unique(("app", &id)), &app.name);
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(placed);
            let line = rest.translate(vec2(0.0, motion::near(&ctx, 8.0 * (1.0 - placed))));
            let under = Rect::from_min_size(line.left_bottom(), vec2(line.width(), OPEN * there));
            if there > 0.0 { painter.rect_filled(line.union(under), round(0.0), white(12).gamma_multiply(there)); }
            self.app_line(&painter, line, &app, there, near(&ctx, &answer));
            focused(&painter, line.shrink(2.0), 7.0, &answer);
            if there > 0.0 {
                let mut below = part(&inside, under);
                below.multiply_opacity(placed * there);
                self.app_details(&below, Rect::from_min_size(under.min, vec2(under.width(), OPEN)), &app);
            }
            painter.hline(line.x_range(), under.bottom(), Stroke::new(1.0, white(13)));
            if answer.clicked() { select = Some((nth, id)) }
        }
        scroll_bar(ui.painter(), area, above(rows.len()), at);
        if let Some((nth, id)) = select {
            // One that was never open has to know that it's closed, or it would be open at once.
            motion::turn(&ctx, Id::unique(("app open", &id)), self.installed.chosen.as_ref() == Some(&id), motion::SMOOTH);
            self.open_app(nth, id, area.height());
        }
    }

    /// Opens a line or closes it, and makes room for what comes under it.
    fn open_app(&mut self, nth: usize, id: String, high: f32) {
        let was = self.installed.chosen.take();
        if was.as_ref() != Some(&id) {
            self.installed.chosen = Some(id);
            // The one above it closes, so it moves up by that much.
            let above = nth as f32 * LINE;
            if let Some(panel) = &mut self.panel { panel.scroll = panel.scroll.min(above).max(above + LINE + OPEN - high).max(0.0) }
            self.see_whole();
        }
        self.installed.before = was;
        self.sound(Sound::Tick);
    }

    fn to_top(&mut self, ctx: &egui::Context) {
        if let Some(panel) = &mut self.panel { panel.scroll = 0.0 }
        motion::jump(ctx, rolled(), 0.0);
    }

    /// Which ones to show, and a field to look for one.
    fn app_tabs(&mut self, ui: &egui::Ui, room: Rect) {
        let (ctx, painter) = (ui.ctx().clone(), ui.painter());
        let mut x = room.left() + 3.0;
        let many = Tab::ALL.map(|(tab, name)| (tab, name, self.sift(tab).len().to_string()));
        let sizes = many.each_ref().map(|(_, name, many)| (layout(painter, name, bold(12.5), 200.0, TEXT).size().x.ceil(), layout(painter, many, medium(11.0), 60.0, TEXT).size().x.ceil() + 10.0));
        let all: f32 = sizes.iter().map(|(name, many)| name + many + 25.0).sum();
        painter.rect_filled(Rect::from_min_size(pos2(room.left(), TOP), vec2(all + 6.0, 30.0)), round(9.0), CARD);
        for ((tab, name, many), (long, badge)) in many.into_iter().zip(sizes) {
            let rect = Rect::from_min_size(pos2(x, TOP + 3.0), vec2(long + badge + 25.0, 24.0));
            x += rect.width();
            let answer = press(ui, rect, Id::unique(("app tab", name)), name);
            let there = motion::turn(&ctx, answer.id.with("on"), tab == self.installed.tab, motion::QUICK);
            if there > 0.0 { painter.rect_filled(Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * there)), round(7.0), Color32::from_rgb(0x3A, 0x3F, 0x43).gamma_multiply(there)); }
            focused(painter, rect, 7.0, &answer);
            let ink = QUIET.lerp_to_gamma(TEXT, there.max(near(&ctx, &answer)));
            write(painter, pos2(rect.left() + 9.0, rect.center().y), name, bold(12.5), long + 2.0, ink);
            let badge = Rect::from_min_size(pos2(rect.right() - 9.0 - badge, rect.center().y - 8.0), vec2(badge, 16.0));
            painter.rect_filled(badge, round(5.0), white(20));
            write_mid(painter, badge.center(), &many, medium(11.0), 60.0, ink);
            if answer.clicked() && tab != self.installed.tab {
                self.installed.tab = tab;
                self.to_top(&ctx);
                self.sound(Sound::Tick);
            }
        }
        let before = self.installed.typed.clone();
        type_in(ui, Rect::from_min_max(pos2(room.right() - 190.0, TOP), pos2(room.right(), TOP + 30.0)), Id::unique("app typed"), &mut self.installed.typed, "Search apps");
        if self.installed.typed != before { self.to_top(&ctx) }
    }

    /// The names of the columns. Pressing one sorts by it, and once more turns it round.
    fn app_heads(&mut self, ui: &egui::Ui, table: Rect) {
        let (ctx, painter) = (ui.ctx().clone(), ui.painter());
        let middle = table.top() + HEAD / 2.0;
        let columns = [(Order::Name, Icon::Apps, "App", 12.0, WHEN), (Order::Newest, Icon::Calendar, "Installed", WHEN, MAKER), (Order::Maker, Icon::Person, popup::here("Maker", "From"), MAKER, STATE), (Order::Startup, Icon::Rocket, "Startup", STATE, 536.0), (Order::Size, Icon::Drive, "Size", 536.0, table.width())];
        for (order, icon, name, from, to) in columns {
            let rect = Rect::from_min_max(pos2(table.left() + from, table.top()), pos2(table.left() + to, table.top() + HEAD));
            let answer = press(ui, rect, Id::unique(("app head", name)), &format!("Sort by {}", name.to_lowercase()));
            let on = order == self.installed.order;
            let there = motion::turn(&ctx, answer.id.with("on"), on, motion::QUICK);
            let ink = QUIET.lerp_to_gamma(TEXT, there.max(near(&ctx, &answer)));
            // A size stands at the right, above the numbers.
            let left = if order == Order::Size { rect.right() - 14.0 - 43.0 } else { rect.left() + 18.0 };
            if order != Order::Size { draw(painter, pos2(rect.left() + 6.0, middle), icon, 12.5, 1.4, ink) }
            let words = write(painter, pos2(left, middle), name, medium(12.0), 90.0, ink);
            // All of its words and icon are in it.
            focused(painter, Rect::from_min_max(rect.min + vec2(-6.0, 4.0), rect.max - vec2(if order == Order::Size { 6.0 } else { 12.0 }, 4.0)), 6.0, &answer);
            if there > 0.0 {
                let round = motion::turn(&ctx, answer.id.with("round"), self.installed.flipped, motion::SMOOTH);
                chevron(painter, pos2(words.right() + 11.0, middle), 1.0 - 2.0 * round, ink.gamma_multiply(there));
            }
            if answer.clicked() {
                (self.installed.order, self.installed.flipped) = (order, on && !self.installed.flipped);
                self.to_top(&ctx);
                self.sound(Sound::Tick);
            }
        }
    }

    fn app_line(&mut self, painter: &Painter, line: Rect, app: &apps::App, open: f32, lit: f32) {
        let at = |x: f32| pos2(line.left() + x, line.center().y);
        painter.rect_filled(line, round(0.0), white(10).gamma_multiply(lit * (1.0 - open)));
        chevron(painter, at(18.0), open, QUIET.lerp_to_gamma(TEXT, lit.max(open)));
        self.app_face(painter, Rect::from_center_size(at(LOGO), Vec2::splat(21.0)), app);
        write(painter, at(LOGO + 18.0), &app.name, bold(13.0), WHEN - LOGO - 28.0, TEXT);
        if let Some((day, year)) = day(app.since) {
            pill(painter, at(WHEN), &day, None, TEXT.gamma_multiply(0.88), white(18));
            write(painter, at(WHEN + 61.0), &year, medium(12.0), 40.0, QUIET);
        }
        write(painter, at(MAKER), &app.maker, medium(13.0), STATE - MAKER - 12.0, TEXT.gamma_multiply(0.8));
        let going = self.installed.going.as_ref().is_some_and(|going| going.id() == app.id());
        if going {
            pill(painter, at(STATE), "Removing", Some(Icon::Again), Color32::from_rgb(0x8D, 0xB7, 0xF8), BLUE.gamma_multiply(0.24));
        } else if self.boots(app) {
            pill(painter, at(STATE), "At startup", Some(Icon::Rocket), AMBER, AMBER.gamma_multiply(0.15));
        } else if app.within.is_none() && app.boots_known {
            write(painter, at(STATE + 7.0), "Off", medium(12.0), 60.0, QUIET.gamma_multiply(0.65));
        }
        let end = pos2(line.right() - 14.0, line.center().y);
        if self.is_measuring(app) {
            painter.rect_filled(Rect::from_center_size(end - vec2(19.0, 0.0), vec2(38.0, 7.0)), round(3.5), white(16));
        } else if let Some(whole) = &app.within {
            write(painter, at(STATE), &format!("In {whole}"), medium(12.0), line.right() - 14.0 - at(STATE).x, QUIET);
        } else {
            match self.installed.size(app) {
                // Windows doesn't say, and it isn't sure which folder is its own.
                0 => write_to(painter, end, "–", medium(13.0), 80.0, QUIET.gamma_multiply(0.65)),
                size => write_to(painter, end, &sized(size), bold(13.0), 80.0, TEXT),
            };
        }
    }

    /// What's under a line that's open: what it takes up as a ring, and beside it where it is and whether it starts along.
    fn app_details(&mut self, ui: &egui::Ui, room: Rect, app: &apps::App) {
        const HIGH: f32 = 120.0;
        // The last line has the button in it, so it's a bit higher.
        const ROW: f32 = 37.0;
        const RING: f32 = 292.0;
        let ctx = ui.ctx().clone();
        let painter = ui.painter().clone();
        let all = Rect::from_min_max(pos2(room.left() + LOGO - 10.0, room.top() + 5.0), pos2(room.right() - 14.0, room.top() + 5.0 + HIGH));
        let (left, right) = (all.with_max_x(all.left() + RING), all.with_min_x(all.left() + RING + 9.0));
        for card in [left, right] { painter.rect_filled(card, round(12.0), white(11)); }
        self.app_ring(&painter, left, app);

        let line = |nth: usize| Rect::from_min_size(right.min + vec2(0.0, nth as f32 * ROW), vec2(right.width(), if nth < 2 { ROW } else { HIGH - 2.0 * ROW }));
        for nth in 1..3 { painter.hline(right.left() + 13.0..=right.right() - 13.0, line(nth).top(), Stroke::new(1.0, white(15))); }
        let named = |nth: usize, icon: Icon, words: &str, wide: f32, ink: Color32| {
            draw(&painter, line(nth).left_center() + vec2(20.0, 0.0), icon, 14.0, 1.4, QUIET);
            write(&painter, line(nth).left_center() + vec2(37.0, 0.0), words, medium(12.5), wide, ink);
        };
        let said = |nth: usize, words: &str| write_to(&painter, line(nth).right_center() - vec2(13.0, 0.0), words, medium(12.5), 100.0, QUIET);
        let lit = |rect: Rect, answer: &egui::Response| {
            glow(&painter, rect.shrink(3.0), 9.0, 14, near(&ctx, answer));
            focused(&painter, rect.shrink(3.0), 9.0, answer);
        };
        if let Some(home) = &app.home {
            let answer = press(ui, line(0), Id::unique(("show app", app.id())), "Show its folder");
            lit(line(0), &answer);
            // The end of a long one says the most.
            let wide = right.width() - 66.0;
            let mut path = short(home);
            while layout(&painter, &path, medium(12.5), f32::INFINITY, TEXT).size().x > wide {
                let Some((_, rest)) = path.trim_start_matches("… / ").split_once(" / ") else { break };
                path = format!("… / {rest}");
            }
            named(0, Icon::Folder, &path, wide, TEXT);
            chevron(&painter, line(0).right_center() - vec2(18.0, 0.0), 0.0, QUIET.lerp_to_gamma(TEXT, near(&ctx, &answer)));
            if answer.clicked() { self.machine.show(home) }
        } else {
            named(0, Icon::Folder, "Folder", 100.0, TEXT);
            said(0, "Not known");
        }
        if app.boots.iter().any(|id| self.starts.iter().any(|start| start.id() == *id)) {
            let answer = press(ui, line(1), Id::unique(("app along", app.id())), popup::here("Starts with Windows", "Starts by itself"));
            lit(line(1), &answer);
            toggle(ui, line(1).right_center() - vec2(30.0, 0.0), answer.id, self.boots(app));
            if answer.clicked() { self.switch_boots(app) }
        } else {
            said(1, if app.boots_known { "No" } else { "Not known" });
        }
        named(1, Icon::Rocket, popup::here("Starts with Windows", "Starts by itself"), 160.0, TEXT);

        let last = line(2);
        if let Some(going) = &self.installed.going {
            let own = going.id() == app.id();
            named(2, Icon::Again, &if own { "Look for its own window".to_owned() } else { format!("{} goes first", going.name) }, right.width() - 80.0, QUIET);
            if own { spinner(ui, last.right_center() - vec2(23.0, 0.0), 17.0, TEXT) }
            return;
        }
        let wide = button_width(ui, UNINSTALL, false);
        let place = Rect::from_min_size(last.right_center() - vec2(9.0 + wide, 15.0), vec2(wide, 30.0));
        let (done, _) = hold(ui, place, Id::unique(("uninstall", app.id())), UNINSTALL, Kind::Danger, held_for(app.id()), true);
        let (says, ink) = match &app.raw.version {
            _ if app.within.is_some() => ("Only a part", AMBER),
            _ if app.part => ("Others use it", AMBER),
            none if none.is_empty() => ("No version", QUIET),
            version => (version.as_str(), QUIET),
        };
        named(2, Icon::Info, says, place.left() - last.left() - 37.0 - 6.0, ink);
        // Another one can have been opened just now, while this one still closes.
        if done && self.installed.chosen.as_ref() == Some(&app.id()) { self.uninstall_chosen() }
    }

    /// What an app takes up, each kind with its own part of the ring.
    fn app_ring(&self, painter: &Painter, card: Rect, app: &apps::App) {
        const RADIUS: f32 = 35.0;
        const THICK: f32 = 8.0;
        let ctx = painter.ctx().clone();
        let middle = card.left_center() + vec2(14.0 + RADIUS + THICK / 2.0, 0.0);
        let known = self.installed.wholes.get(&app.id());
        // Its own folder isn't always known, but Windows may say how big it is.
        let mut whole: Vec<(Sort, u64)> = known.into_iter().flatten().filter(|left| left.size > 0).map(|left| (left.kind, left.size)).collect();
        if known.is_some() && !whole.iter().any(|(kind, _)| *kind == Sort::Program) && self.installed.size(app) > 0 { whole.insert(0, (Sort::Program, self.installed.size(app))) }
        whole.truncate(3);
        let all: u64 = whole.iter().map(|(_, size)| size).sum();
        paint::circle(painter, middle, RADIUS, THICK, white(16));
        let grown = motion::turn(&ctx, Id::unique(("app ring", app.id())), all > 0, 2.0 * motion::SMOOTH);
        if all > 0 {
            // A small one still has to be seen, so the others make some room for it. The round ends reach past where a part stops.
            const LEAST: f32 = 0.08;
            let end = if whole.len() > 1 { (THICK / 2.0 + 1.5) / (std::f32::consts::TAU * RADIUS) } else { 0.0 };
            let shares: Vec<f32> = whole.iter().map(|(_, size)| (*size as f32 / all as f32).max(LEAST)).collect();
            let sum: f32 = shares.iter().sum();
            let mut from = 0.0;
            for ((kind, _), share) in whole.iter().zip(shares) {
                let to = from + share / sum;
                let until = (to - end).min(grown);
                if until > from + end {
                    let points = paint::arc(middle, RADIUS, from + end, until.min(0.9999));
                    let ink = sort_look(*kind).1;
                    paint::line(painter, &points, false, THICK, ink);
                    if end > 0.0 { for point in [points[0], points[points.len() - 1]] { painter.circle_filled(point, THICK / 2.0, ink); } }
                }
                from = to;
            }
            write_mid(painter, middle, &sized(all), bold(12.5), 2.0 * RADIUS - THICK - 6.0, TEXT);
        }
        let x = middle.x + RADIUS + THICK / 2.0 + 17.0;
        let row = |nth: usize, many: usize| pos2(x, card.center().y + (nth as f32 - (many as f32 - 1.0) / 2.0) * 25.0);
        if known.is_none() {
            for nth in 0..3 { painter.rect_filled(Rect::from_center_size(row(nth, 3) + vec2(55.0, 0.0), vec2(110.0, 7.0)), round(3.5), white(16)); }
        } else if whole.is_empty() {
            write(painter, row(0, 1), if app.home.is_some() { "Next to nothing" } else { "Size not known" }, medium(12.5), 150.0, QUIET);
        }
        let many = whole.len();
        for (nth, (kind, size)) in whole.into_iter().enumerate() {
            let at = row(nth, many);
            painter.rect_filled(Rect::from_center_size(at + vec2(4.0, 0.0), Vec2::splat(8.0)), round(3.0), sort_look(kind).1);
            write(painter, at + vec2(16.0, 0.0), kind.name(), medium(12.5), 110.0, TEXT.gamma_multiply(0.85));
            write_to(painter, pos2(card.right() - 13.0, at.y), &sized(size), bold(12.5), 60.0, TEXT);
        }
    }

    /// Off or on again, the same as on the startup page. That can always be turned back, so it doesn't ask.
    fn switch_boots(&mut self, app: &apps::App) {
        let on = !self.boots(app);
        let wanted: Vec<Start> = self.starts.iter().filter(|start| start.on != on && app.boots.contains(&start.id())).cloned().collect();
        for start in wanted {
            match self.machine.set_start(&start, on) {
                Ok(()) => {
                    self.starts.iter_mut().filter(|other| other.id() == start.id()).for_each(|other| other.on = on);
                    // What's on its way may still be from before.
                    if self.asked > 0 { self.fresh = None }
                    self.sound(Sound::Tick);
                }
                Err(why) => return self.say_bad(why),
            }
        }
    }

    /// Everything that's shown, added up.
    fn app_sum(&self, ui: &egui::Ui, table: Rect, rows: &[usize]) {
        if rows.is_empty() { return }
        let (painter, y) = (ui.painter(), table.bottom() - SUM / 2.0);
        let list = &self.installed.list;
        write(painter, pos2(table.left() + 14.0, y), &format!("{} together", plural(rows.len() as u64, "app")), bold(13.0), 300.0, TEXT);
        let boots = self.all_boots();
        let along = rows.iter().filter(|&&at| boots(&list[at])).count();
        if along > 0 { write(painter, pos2(table.left() + STATE, y), &format!("{along} at startup"), medium(12.5), 100.0, QUIET); }
        let end = pos2(table.right() - 14.0, y);
        if rows.iter().any(|&at| self.is_measuring(&list[at])) {
            write_to(painter, end, "Measuring", medium(12.5), 100.0, QUIET);
        } else {
            let all: u64 = rows.iter().map(|&at| self.installed.size(&list[at])).sum();
            // None of them says how big it is.
            write_to(painter, end, &if all > 0 { kinds::size(all) } else { "–".into() }, bold(13.0), 100.0, TEXT);
        }
    }

    /// Nothing in the table: there's always something to press.
    fn no_apps(&mut self, ui: &egui::Ui, area: Rect) {
        let looking = !self.installed.typed.trim().is_empty();
        let (icon, words, what) = match self.installed.tab {
            // Store apps are only in Windows' own list.
            _ if looking => (Icon::Search, "No app like that here", popup::here("Look in Windows", "Look in the app store")),
            Tab::Big => (Icon::Drive, "Nothing over 1 GB", "All apps"),
            Tab::New => (Icon::Calendar, "Nothing new this month", "All apps"),
            Tab::Startup => (Icon::Rocket, "None of them starts along", "All apps"),
            Tab::All => (Icon::Apps, "No apps here", popup::here("Look in Windows", "Look in the app store")),
        };
        let middle = area.center();
        sign(ui.painter(), middle - vec2(0.0, 58.0), icon, 26.0, ICON);
        write_mid(ui.painter(), middle - vec2(0.0, 12.0), words, bold(16.0), 400.0, TEXT);
        let wide = button_width(ui, what, false);
        if button(ui, Rect::from_center_size(middle + vec2(0.0, 28.0), vec2(wide, 34.0)), Id::unique("no apps"), what, None, Kind::Quiet, true) {
            if what == "All apps" { self.installed.tab = Tab::All } else { self.machine.uninstall(None) }
        }
    }

    fn left_page(&mut self, ui: &egui::Ui, room: Rect, mut gone: Gone) {
        const ROW: f32 = 46.0;
        const FOOT: f32 = 52.0;
        const WHERE: f32 = 262.0;
        let ctx = ui.ctx().clone();
        let app = gone.trace.app.clone();
        let back = !gone.moving && icon_button(ui, pos2(room.left() + 10.0, 33.0), 30.0, Icon::Left, "Back").clicked();
        write(ui.painter(), pos2(room.left() + 34.0, 33.0), &app.name, bold(20.0), 330.0, TEXT);
        let all: u64 = gone.left.iter().map(|left| left.size).sum();
        let bar = pos2(room.left(), TOP + 15.0);
        self.app_face(ui.painter(), Rect::from_center_size(bar + vec2(13.0, 0.0), Vec2::splat(26.0)), &app);
        let words = write(ui.painter(), bar + vec2(36.0, 0.0), "Uninstalled", bold(14.0), 200.0, TEXT);
        pill(ui.painter(), words.right_center() + vec2(11.0, 0.0), &if all > 0 { format!("{} stayed behind", kinds::size(all)) } else { "A little stayed behind".into() }, None, AMBER, AMBER.gamma_multiply(0.15));

        let table = Rect::from_min_max(pos2(room.left(), TOP + 42.0), pos2(room.right(), WINDOW.y - EDGE));
        let area = paper(ui.painter(), table, FOOT);
        let head = table.top() + HEAD / 2.0;
        write(ui.painter(), pos2(table.left() + 76.0, head), "What stayed", medium(12.0), 150.0, QUIET);
        write(ui.painter(), pos2(table.left() + WHERE, head), "Where", medium(12.0), 150.0, QUIET);
        write_to(ui.painter(), pos2(table.right() - 14.0, head), "Size", medium(12.0), 80.0, QUIET);
        for (nth, left) in gone.left.iter().enumerate() {
            let rest = Rect::from_min_size(area.min + vec2(1.0, nth as f32 * ROW), vec2(area.width() - 2.0, ROW));
            let answer = press(ui, rest, Id::unique(("left", left.kind)), left.kind.name());
            let there = enter(self.entering, nth + 1);
            let line = rest.translate(vec2(0.0, motion::near(&ctx, 8.0 * (1.0 - there))));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            let at = |x: f32| pos2(table.left() + x, line.center().y);
            let on = gone.picked.contains(&left.kind);
            let lit = motion::turn(&ctx, answer.id.with("light"), on, motion::QUICK);
            painter.rect_filled(line, round(0.0), BLUE.gamma_multiply(0.09 * lit));
            painter.rect_filled(line, round(0.0), white(10).gamma_multiply(near(&ctx, &answer)));
            painter.hline(line.x_range(), line.bottom(), Stroke::new(1.0, white(13)));
            focused(&painter, line.shrink(2.0), 7.0, &answer);
            boxed(&ctx, &painter, at(21.0), answer.id, on);
            sign(&painter, at(54.0), sort_look(left.kind).0, 18.0, ICON);
            write(&painter, at(76.0), left.kind.name(), bold(13.5), WHERE - 86.0, TEXT);
            write(&painter, at(WHERE), &whereabouts(left), medium(13.0), 170.0, QUIET);
            if !left.kind.safe() { pill(&painter, at(STATE), "Yours", Some(Icon::Person), Color32::from_rgb(0x5C, 0xC9, 0xC1), TEAL.gamma_multiply(0.2)); }
            let much = if left.kind == Sort::Shortcuts { plural(left.places.len() as u64, "file") } else if left.kind == Sort::Startup { plural(left.places.len() as u64, "line") } else if left.size > 0 { sized(left.size) } else { "Empty".into() };
            write_to(&painter, at(table.width() - 14.0), &much, bold(13.0), 80.0, TEXT);
            if left.kind == Sort::Startup {
                if answer.clicked() && !gone.moving { pick(&mut gone.picked, left.kind); self.sound(Sound::Tick) }
                continue;
            }
            let shown = Rect::from_center_size(at(524.0), Vec2::splat(28.0));
            let show = press(ui, shown, Id::unique(("show left", left.kind)), "Show");
            let lit = near(&ctx, &show);
            glow(&painter, shown, 8.0, 24, lit);
            focused(&painter, shown, 8.0, &show);
            draw(&painter, shown.center(), Icon::Folder, 15.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
            if show.clicked() {
                left.places.iter().take(4).for_each(|path| self.machine.show(path));
            } else if answer.clicked() && !gone.moving {
                pick(&mut gone.picked, left.kind);
                self.sound(Sound::Tick);
            }
        }

        let y = table.bottom() - FOOT / 2.0;
        let size: u64 = gone.left.iter().filter(|left| gone.picked.contains(&left.kind)).map(|left| left.size).sum();
        let (first, second) = match () {
            () if gone.moving => ("Moving".to_owned(), "this can take a moment"),
            () if gone.picked.is_empty() => ("Nothing picked".into(), "all of it stays"),
            () => (if size > 0 { kinds::size(counting(&ctx, "left", size)) } else { "Picked".into() }, if gone.picked.contains(&Sort::Data) { popup::here("with your settings, to the Recycle Bin", "with your settings, to the trash") } else { popup::here("goes to the Recycle Bin", "goes to the trash") }),
        };
        let words = write(ui.painter(), pos2(table.left() + 14.0, y), &first, bold(13.5), 200.0, TEXT);
        write(ui.painter(), pos2(words.right() + 8.0, y), second, medium(13.0), 280.0, QUIET);
        let mut end = pos2(table.right() - 11.0, y);
        let (mut keep, mut done) = (false, false);
        if gone.moving {
            spinner(ui, end - vec2(14.0, 0.0), 20.0, TEXT);
        } else {
            if !gone.picked.is_empty() {
                let wide = button_width(ui, REMOVE, false);
                let mut what: Vec<(Sort, u64)> = gone.left.iter().filter(|left| gone.picked.contains(&left.kind)).map(|left| (left.kind, left.size)).collect();
                what.sort_by_key(|(kind, _)| *kind as usize);
                done = hold(ui, Rect::from_min_size(end - vec2(wide, 15.0), vec2(wide, 30.0)), Id::unique("remove left"), REMOVE, Kind::Danger, held_for((app.id(), what)), true).0;
                end.x -= wide + 8.0;
            }
            let wide = button_width(ui, "Keep all", false);
            keep = button(ui, Rect::from_min_size(end - vec2(wide, 15.0), vec2(wide, 30.0)), Id::unique("keep all"), "Keep all", None, Kind::Quiet, true);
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
            (0, _) => popup::here("What you picked is in the Recycle Bin", "What you picked is in the trash").into(),
            (size, []) => format!("{} more in the {}", kinds::size(size), popup::here("Recycle Bin", "trash")),
            (size, [one]) => format!("{} more in the {}. {one} stayed", kinds::size(size), popup::here("Recycle Bin", "trash")),
            (size, _) => format!("{} more in the {}", kinds::size(size), popup::here("Recycle Bin", "trash")),
        };
        write_mid(ui.painter(), middle + vec2(0.0, 110.0), &words, medium(14.0), 520.0, QUIET);
        let wide = button_width(ui, "All apps", false).max(96.0);
        let done = button(ui, Rect::from_center_size(middle + vec2(0.0, 156.0), vec2(wide, 36.0)), Id::unique("all apps"), "All apps", None, Kind::Main, true);
        self.installed.gone = Some(gone);
        if done { self.leave_app(); }
    }
}
