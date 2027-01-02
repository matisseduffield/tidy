//! The window: the map of a drive, what can go, what starts along, and about.

use super::*;
use kinds::Kind as Sort;
use closer_page::{Top, View};
use tidy::{map, nest::Root, tiles::{self, Tile, What}};

const SIDE: f32 = 192.0;
pub(super) const EDGE: f32 = 24.0;
pub(super) const TOP: f32 = 66.0;
const BAR: Color32 = Color32::from_rgb(0x1B, 0x1D, 0x1F);
const STRIP: f32 = 62.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Drives,
    Clean,
    Apps,
    Startup,
    Backup,
    Settings,
    About,
}

pub struct Panel {
    pub section: Section,
    pub letter: char,
    /// What was gone into, one after the other. Empty for the whole drive.
    pub(super) path: Vec<Root>,
    pub(super) selected: Option<usize>,
    /// Whether going back to a copy, or resetting the settings, has been asked about.
    pub(super) sure: bool,
    /// What's asked about switching on or off.
    pub(super) switching: Option<String>,
    /// Which part of the page with copies is open.
    pub(super) view: backup_page::View,
    /// How the drive is looked at, and how it was before going to one of the lists.
    pub(super) close: View,
    pub(super) before: View,
    /// Of which kind that can go the list is shown.
    pub(super) junk: Option<Junk>,
    pub(super) scroll: f32,
    /// Where the map was gone into, or come out of: its tiles grow from there.
    pub(super) from: Option<Rect>,
}

/// How long the last thing on a page takes to be in its place.
const ENTER: f32 = 12.0 * 0.022 + motion::SMOOTH;

fn turned() -> Id {
    Id::unique("page turned")
}

pub(super) fn rolled() -> Id {
    Id::unique("page scroll")
}

impl Panel {
    pub fn at(section: Section, letter: char) -> Self {
        Self { section, letter, path: Vec::new(), selected: None, sure: false, switching: None, view: Default::default(), close: View::Map, before: View::Map, junk: None, scroll: 0.0, from: None }
    }

    /// Whether it shows a whole drive with nothing pressed yet, so that another look at that drive can take its place.
    pub(super) fn is_calm(&self) -> bool { self.path.is_empty() && self.selected.is_none() && self.close == View::Map }

    /// The whole drive again.
    pub(super) fn start_over(&mut self, ctx: &egui::Context) {
        self.path.clear();
        self.view = Default::default();
        self.turn(ctx);
    }

    pub(super) fn turn(&mut self, ctx: &egui::Context) {
        (self.selected, self.sure, self.switching, self.scroll, self.from, self.junk) = (None, false, None, 0.0, None, None);
        motion::jump(ctx, rolled(), 0.0);
        motion::begin(ctx, turned());
    }
}

/// Taking something away has to be held.
pub(super) const REMOVE: &str = "Hold to remove";
pub(super) const CLEAR: &str = "Hold to clear";
pub(super) const UNINSTALL: &str = "Hold to uninstall";

/// What holding Remove does.
#[derive(Hash)]
pub(super) enum Removal {
    /// To the Recycle Bin.
    Bin(PathBuf),
    /// By Steam, or in Windows' own list of apps.
    Uninstall(Option<u32>),
}

impl Removal {
    pub(super) fn says(&self) -> &'static str {
        match self {
            Self::Bin(..) => popup::here("Goes to the Recycle Bin", "Goes to the trash"),
            Self::Uninstall(Some(_)) => "Steam asks once more",
            Self::Uninstall(None) => popup::here("Opens the list in Windows", "Opens the app store"),
        }
    }
}

pub(super) fn sort_look(kind: Sort) -> (Icon, Color32) {
    match kind {
        Sort::Games => (Icon::Game, VIOLET),
        Sort::Videos => (Icon::Video, Color32::from_rgb(0xF2, 0x74, 0x50)),
        Sort::Apps => (Icon::Apps, BLUE),
        Sort::Windows => (Icon::Screen, GREY),
        Sort::Photos => (Icon::Photo, LEAF),
        Sort::Other => (Icon::Folder, ORANGE),
    }
}

pub(super) const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// When a game was last played.
pub(super) fn played(last: u64, now: u64) -> String {
    let (year, which, _) = tidy::backup::date((last / 86_400) as i64);
    match now.saturating_sub(last) / 86_400 {
        _ if last == 0 => "Never played".into(),
        0..=1 => "Played today or yesterday".into(),
        2..=6 => "Played this week".into(),
        7..=30 => "Played this month".into(),
        31..=330 => format!("Not played since {}", MONTHS[which as usize - 1]),
        _ => format!("Not played since {year}"),
    }
}

pub(super) fn title(ui: &egui::Ui, room: Rect, words: &str) {
    write(ui.painter(), pos2(room.left(), 33.0), words, bold(20.0), 330.0, TEXT);
}

/// The coloured card on top of a page, with a drawing, two lines, and room for buttons at its right.
pub(super) fn hero(ui: &egui::Ui, room: Rect, icon: Icon, colour: Color32, words: &str, below: &str) -> Rect {
    let rect = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width(), 84.0));
    let painter = ui.painter();
    coloured(painter, rect, 14.0, colour);
    let tile = Rect::from_min_size(rect.min + vec2(17.0, 17.0), Vec2::splat(50.0));
    painter.rect_filled(tile, round(14.0), Color32::from_black_alpha(95));
    draw(painter, tile.center(), icon, 27.0, 1.5, colour.lerp_to_gamma(Color32::WHITE, 0.55));
    let left = pos2(tile.right() + 15.0, rect.center().y);
    write(painter, left - vec2(0.0, 10.5), words, bold(17.0), 330.0, TEXT);
    write(painter, left + vec2(0.0, 11.5), below, medium(13.0), 330.0, white(176));
    rect
}

/// Two buttons in a row that end at the right, or none of either. Whether the first and the second were pressed.
pub(super) fn two(ui: &egui::Ui, end: Pos2, no: &str, yes: &str, kind: Kind) -> (bool, bool) {
    let wide = button_width(ui, yes, false).max(66.0);
    let done = Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0));
    let wide = button_width(ui, no, false);
    let cancel = Rect::from_min_size(done.min - vec2(wide + 8.0, 0.0), vec2(wide, 34.0));
    (button(ui, cancel, Id::unique("no"), no, None, Kind::Quiet, true), button(ui, done, Id::unique("yes"), yes, None, kind, true))
}

impl App {
    pub(super) fn draw_window(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.window_inside(ui));
    }

    fn window_inside(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let all = Rect::from_min_size(Pos2::ZERO, WINDOW);
        ui.painter().rect_filled(all, 0.0, look::PANEL);
        if ui.interact(all, Id::unique("window"), Sense::drag()).drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.sidebar(ui, all.with_max_x(SIDE));
        let Some(section) = self.panel.as_ref().map(|panel| panel.section) else { return };
        self.entering = motion::run(&ctx, turned(), ENTER);
        // Going in or out of a part of the map, only the map moves.
        let gone = if self.panel.as_ref().is_some_and(|panel| panel.from.is_some()) { 1.0 } else { enter(self.entering, 0) };
        let room = Rect::from_min_max(pos2(SIDE, 0.0), all.max);
        let mut page = part(ui, room);
        page.multiply_opacity(gone);
        let inner = room.shrink2(vec2(EDGE, 0.0));
        match section {
            Section::Drives => self.drives_page(&page, inner),
            Section::Clean => self.clean_page(&page, inner),
            Section::Apps => self.apps_page(&page, inner),
            Section::Startup => self.startup_page(&page, inner),
            Section::Backup => self.backup_page(&page, inner),
            Section::Settings => self.settings_page(&page, inner),
            Section::About => self.about_page(&page, inner),
        }
        let close = pos2(all.right() - 28.0, 33.0);
        if icon_button(ui, close, 30.0, Icon::Cross, "Close").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) && !self.step_back() {
            self.close();
        }
        self.draw_toast(ui, room, true);
    }

    /// Escape takes back what was asked or gone into first. False if there was nothing.
    fn step_back(&mut self) -> bool {
        let Some(panel) = &mut self.panel else { return false };
        if std::mem::take(&mut panel.sure) || panel.switching.take().is_some() {
            return true;
        }
        if panel.section == Section::Backup {
            return self.leave_view();
        }
        if panel.section == Section::Apps {
            return self.leave_app();
        }
        if panel.section == Section::Clean && panel.junk.is_some() {
            self.see_junk(None);
            return true;
        }
        if panel.section == Section::Drives && !panel.close.is_whole() {
            if panel.close == View::Biggest && !self.closer.typed.is_empty() {
                self.closer.typed.clear();
                return true;
            }
            let before = panel.before;
            self.see(before);
            return true;
        }
        if panel.section != Section::Drives {
            return false;
        }
        self.closer.inside.let_go() || panel.selected.take().is_some() || self.go_out()
    }

    fn sidebar(&mut self, ui: &egui::Ui, side: Rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(side, 0.0, BAR);
        painter.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0, white(14)));
        mark(painter, pos2(33.0, 33.0), 28.0);
        write(painter, pos2(56.0, 33.0), NAME, bold(16.0), 100.0, TEXT);
        let place = |top: f32| Rect::from_min_size(pos2(10.0, top), vec2(SIDE - 21.0, 34.0));
        let now = self.panel.as_ref().map(|panel| panel.section);
        let size = self.picked_size();
        let on = self.starts.iter().filter(|start| start.on).count();
        let rows = [
            (Section::Drives, 61.0, Icon::Drive, "Drives", String::new()),
            (Section::Clean, 97.0, Icon::Sparkles, "Clean up", if size > 0 { kinds::size(size) } else { String::new() }),
            (Section::Apps, 133.0, Icon::Apps, "Apps", self.installed.many()),
            (Section::Startup, 169.0, Icon::Rocket, "Startup", if on > 0 { on.to_string() } else { String::new() }),
            (Section::Backup, 205.0, Icon::Shield, "Backup", if self.keeping.kept.items.is_empty() { String::new() } else { self.keeping.kept.items.len().to_string() }),
            (Section::Settings, 500.0, Icon::Sliders, "Settings", String::new()),
            (Section::About, 536.0, Icon::Info, "About", String::new()),
        ];
        for (section, top, icon, words, end) in rows {
            let rect = place(top);
            let answer = press(ui, rect, Id::unique(("section", section)), words);
            let on = motion::turn(&ctx, answer.id.with("on"), now == Some(section), motion::QUICK);
            glow(painter, rect, 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(painter, rect, 9.0, &answer);
            sign(painter, rect.left_center() + vec2(20.0, 0.0), icon, 18.0, ICON.lerp_to_gamma(TEXT, on));
            write(painter, rect.left_center() + vec2(41.0, 0.0), words, medium(14.0), 100.0, TEXT);
            write_to(painter, rect.right_center() - vec2(10.0, 0.0), &end, medium(12.5), 60.0, QUIET);
            if section == Section::About {
                notice::spot(painter, rect.right_center() - vec2(17.0, 0.0), motion::turn(&ctx, answer.id.with("spot"), self.updates.dot(), motion::QUICK));
            }
            if answer.clicked()
                && let Some(panel) = &mut self.panel
            {
                panel.section = section;
                panel.start_over(&ctx);
                panel.close = self.prefs.drives_on.view();
                if section == Section::Apps { self.see_apps() }
                self.sound(Sound::Page);
            }
        }
    }

    // ------------------------------------------------------------ drives

    fn drives_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        let Some(letter) = self.panel.as_ref().map(|panel| panel.letter) else { return };
        let Some(space) = self.spaces.iter().find(|space| space.letter == letter).cloned() else {
            title(ui, room, "Drives");
            // It went, and the way to the others is on the page of one that's there.
            if let Some(first) = self.spaces.first().map(|space| space.letter) && let Some(panel) = &mut self.panel {
                panel.letter = first;
                panel.start_over(&ctx);
                panel.close = self.prefs.drives_on.view();
                self.closer.leave();
            }
            return;
        };
        let on = self.spaces.iter().position(|other| other.letter == letter).unwrap_or(0);
        let known = self.looks.contains_key(&letter);
        self.dress(letter);
        let Some(panel) = &self.panel else { return };
        let view = panel.close;
        // What's being looked into, if it isn't the map with the covers.
        let deeper = panel.path.last().copied().filter(|_| known && view.is_whole());
        let root = deeper.or((view == View::Folders).then_some(Root::Folder(0)));
        let crumbs = deeper.map(|root| self.crumbs(letter, root));
        match self.drives_top(ui, room, &space, on, view, crumbs.as_deref(), known) {
            Some(Top::Drive(at)) => {
                self.closer.leave();
                let Some(panel) = &mut self.panel else { return };
                panel.letter = self.spaces[at].letter;
                panel.start_over(&ctx);
                self.sound(Sound::Page);
                return;
            }
            Some(Top::View(view)) => return self.see(view),
            Some(Top::Again) => {
                self.see_drives();
                self.closer.leave();
                self.closer.twins.remove(&letter);
                return self.look_at(letter);
            }
            Some(Top::Back) if view.is_whole() => {
                self.go_out();
                return;
            }
            Some(Top::Go(root)) => return self.go_up(root),
            Some(Top::Back) => {
                let before = self.panel.as_ref().map_or(View::Map, |panel| panel.before);
                return self.see(before);
            }
            None => {}
        }
        if !known {
            self.look_at(letter);
            return self.looking_page(ui, room, &space, on);
        }
        if let Some(root) = root {
            return self.folder_page(ui, room, letter, root);
        }
        if view != View::Map {
            return self.closer_page(ui, room, view, letter);
        }
        let look = &self.looks[&letter];
        let shown = tiles::whole(&look.drive, &look.named());
        let panel = self.panel.as_ref().expect("only drawn while it's open");

        let area = map_area();
        let sizes: Vec<u64> = shown.iter().map(|tile| tile.size).collect();
        let mut select = panel.selected;
        let mut go = None;
        let from = panel.from;
        let page = ui;
        let map = part(ui, area.expand(1.0));
        let ui = &map;
        for (at, (tile, [x, y, w, h])) in shown.iter().zip(map::squares(&sizes, area.width() + 5.0, area.height() + 5.0)).enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(x, y), vec2(w - 5.0, h - 5.0));
            // Sharp edges, and the same gap everywhere.
            let edge = |at: f32| motion::near(&ctx, at);
            let rect = Rect::from_min_max(pos2(edge(rect.left()), edge(rect.top())), pos2(edge(rect.right()), edge(rect.bottom())));
            // Going in, they grow out of the tile that was pressed. Going out, they come back from beyond the edges. Otherwise they pop
            // up one after the other.
            let (there, now) = match from {
                Some(from) => {
                    let there = enter(self.entering, 0);
                    let place = |at: Pos2| from.min + (at - area.min) / area.size() * from.size();
                    (0.4 + 0.6 * there, Rect::from_min_max(place(rect.min).lerp(rect.min, there), place(rect.max).lerp(rect.max, there)))
                }
                None => {
                    let there = enter(self.entering, at);
                    (there, Rect::from_center_size(rect.center(), rect.size() * (0.9 + 0.1 * there)))
                }
            };
            if self.map_tile(ui, rect, now, there, at, tile, look, panel.selected == Some(at)) {
                match tile.what {
                    What::Kind => go = Some(rect).zip(Some(Root::Kind(tile.kind))),
                    // A second press lets go again.
                    What::Game(_) => select = (select != Some(at)).then_some(at),
                }
            }
        }
        if shown.is_empty() {
            write_mid(ui.painter(), area.center(), "Nothing here", bold(16.0), 300.0, QUIET);
        }

        let ui = page;
        let strip = Rect::from_min_size(pos2(room.left(), area.bottom() + 12.0), vec2(room.width(), STRIP));
        let chosen = select.and_then(|at| shown.get(at));
        let changed = select != panel.selected;
        let mut wanted = None;
        let mut find = false;
        match chosen {
            None => find = true,
            Some(tile) => {
                card(ui.painter(), strip);
                wanted = self.strip(ui, strip, tile, look);
            }
        }
        if find && let Some(view) = self.finds(ui, room, letter) {
            return self.see(view);
        }
        if changed && go.is_none() {
            self.sound(Sound::Tick);
        }
        let Some(panel) = &mut self.panel else { return };
        if changed {
            panel.selected = select;
        }
        if let Some((from, root)) = go {
            return self.go_in(root, Some(from));
        }
        match wanted {
            None => {}
            Some(Wish::Inside(at)) => self.go_in(Root::Folder(at), select.and_then(|at| place_of(&sizes, area, at))),
            Some(Wish::Show(path)) => self.machine.show(&path),
            Some(Wish::Uninstall(app)) => self.machine.uninstall(app),
        }
    }

    /// While a drive is gone through.
    fn looking_page(&self, ui: &egui::Ui, room: Rect, space: &Space, at: usize) {
        let middle = pos2(room.center().x, 300.0);
        let bytes = self.looking.as_ref().map_or(0, |(_, progress)| progress.bytes.load(Ordering::Relaxed));
        let part = (bytes as f32 / space.used().max(1) as f32).min(1.0);
        let part = motion::drift(ui.ctx(), Id::unique(("going", space.letter)), part, 0.25);
        gauge(ui.painter(), middle, 82.0, 15.0, part, popup_page::drive_colour(at, space));
        write_mid(ui.painter(), middle - vec2(0.0, 8.0), &kinds::size(bytes), bold(24.0), 130.0, TEXT);
        write_mid(ui.painter(), middle + vec2(0.0, 17.0), "Looking", medium(13.0), 130.0, QUIET);
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }

    /// `rect` is its place, and `now` where it is while it's still on its way there. True if it was pressed.
    #[allow(clippy::too_many_arguments)]
    fn map_tile(&self, ui: &egui::Ui, rect: Rect, now: Rect, there: f32, at: usize, tile: &Tile, look: &Look, on: bool) -> bool {
        let ctx = ui.ctx();
        let answer = press(ui, rect, Id::unique(("map", at)), &tile.name);
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let painter = &painter;
        let (rest, rect) = (rect, now);
        let pointed = near(ctx, &answer);
        let art = match tile.what {
            What::Game(folder) => look.games.iter().find(|game| game.at == folder).and_then(|game| game.texture.as_ref()),
            What::Kind => None,
        };
        // What's written depends on its place, so that it doesn't change on the way there.
        let words = rest.width() >= 74.0 && rest.height() >= 46.0;
        const CORNER: f32 = 10.0;
        match art {
            Some(art) => {
                // It comes a little closer when it's pointed at.
                game_cover(painter, rect, rest.size(), round(CORNER), art, 1.0 + 0.06 * pointed, if words { WORDS } else { 0.0 });
                if words { darken(painter, rect, CORNER) }
            }
            None => map_art::fill(painter, rect, CORNER, tile.kind, words, pointed),
        }
        glow(painter, rect, CORNER, 14, pointed);
        let chosen = motion::turn(ctx, answer.id.with("on"), on, motion::QUICK);
        if chosen > 0.0 {
            painter.rect_stroke(rect.shrink(1.5 * (1.0 - chosen)), round(CORNER), Stroke::new(2.0, Color32::WHITE.gamma_multiply(chosen)), egui::StrokeKind::Inside);
        }
        focused(painter, rect, CORNER, &answer);
        if words {
            let foot = rect.left_bottom() + vec2(12.0, 0.0);
            // A long name gets smaller letters, and then a second line if there's room.
            let wide = rest.width() - 22.0;
            let long = |size: f32| painter.layout_no_wrap(tile.name.clone(), bold(size), Color32::WHITE).size().x;
            let font = bold(if long(13.5) > wide { 12.0 } else { 13.5 });
            if rest.height() > 72.0 && long(12.0) > wide && tile.name.contains(' ') {
                let mut job = egui::text::LayoutJob::simple(tile.name.clone(), font, Color32::WHITE, wide);
                job.wrap.max_rows = 2;
                let lines = painter.layout_job(job);
                painter.galley(foot - vec2(0.0, 25.0 + lines.size().y), lines, Color32::WHITE);
            } else {
                write(painter, foot - vec2(0.0, 33.0), &tile.name, font, wide, Color32::WHITE);
            }
            write(painter, foot - vec2(0.0, 16.0), &kinds::size(tile.size), medium(12.0), wide, white(214));
        }
        answer.clicked()
    }

    /// What's known about the tile that's selected, and what can be done with it.
    fn strip(&self, ui: &egui::Ui, rect: Rect, tile: &Tile, look: &Look) -> Option<Wish> {
        let What::Game(at) = tile.what else { return None };
        let game = look.games.iter().find(|game| game.at == at);
        let icon = sort_look(tile.kind).0;
        let painter = ui.painter();
        let picture = Rect::from_center_size(rect.left_center() + vec2(31.0, 0.0), Vec2::splat(38.0));
        match game.and_then(|game| game.texture.as_ref()) {
            Some(art) => game_cover(painter, picture, picture.size(), round(10.0), art, 1.0, 0.0),
            None => sign(painter, picture.center(), icon, 26.0, ICON),
        }
        let end = rect.right_center() - vec2(14.0, 0.0);
        let left = rect.left_center() + vec2(62.0, 0.0);
        let mut wish = None;
        let mut x = end.x;
        let mut place = |words: &str| {
            let wide = button_width(ui, words, false);
            x -= wide;
            let rect = Rect::from_min_size(pos2(x, end.y - 17.0), vec2(wide, 34.0));
            x -= 8.0;
            rect
        };
        // What it does is said before it's done.
        let mut says = None;
        if let Some(game) = game {
            let removal = Removal::Uninstall(game.game.as_ref().map(|game| game.app));
            let (done, near) = hold(ui, place(REMOVE), Id::unique("remove"), REMOVE, Kind::Danger, held_for(&removal), true);
            says = near.then(|| removal.says());
            if done && let Removal::Uninstall(app) = removal {
                wish = Some(Wish::Uninstall(app));
            }
        }
        if button(ui, place("Show"), Id::unique("show"), "Show", None, Kind::Quiet, true) {
            wish = Some(Wish::Show(look.drive.path(at)));
        }
        if button(ui, place("Look inside"), Id::unique("inside"), "Look inside", None, Kind::Quiet, true) {
            wish = Some(Wish::Inside(at));
        }
        let wide = (x - left.x - 4.0).min(280.0);
        write(painter, left - vec2(0.0, 9.5), &tile.name, bold(14.5), wide, TEXT);
        let below = match game.and_then(|game| game.game.as_ref()) {
            _ if says.is_some() => says.unwrap_or_default().into(),
            Some(game) => played(game.last, self.now()),
            None => kinds::size(tile.size),
        };
        write(painter, left + vec2(0.0, 10.0), &below, medium(12.5), wide, QUIET);
        wish
    }

    // ------------------------------------------------------------ startup

    fn startup_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Startup");
        let starts = self.starts.clone();
        let on = starts.iter().filter(|start| start.on).count();
        let heavy = starts.iter().filter(|start| start.on && start.weight == Some(Weight::Heavy)).count();
        let asked = self.panel.as_ref().and_then(|panel| panel.switching.clone()).and_then(|id| starts.iter().find(|start| start.id() == id));
        let (words, below) = match asked {
            Some(start) if start.on => (format!("Stop starting {}?", start.name), "You can still open it yourself".to_owned()),
            Some(start) => (format!("Start {} again?", start.name), popup::here("It opens along with Windows", "It opens when you sign in").into()),
            None if !self.known.1 => ("Looking".into(), String::new()),
            None if on == 0 => ("Nothing starts along".into(), popup::here("Windows starts as fast as it can", "Signing in is as fast as it can be").into()),
            None => {
                let some = |many: usize, what: &str| format!("{many} {what}{}", if many == 1 { "" } else { "s" });
                (if heavy == 0 { "Nothing heavy".into() } else { some(heavy, "heavy app") }, if on == 1 { popup::here("1 starts with Windows", "1 starts by itself").into() } else { format!("{on} {}", popup::here("start with Windows", "start by themselves")) })
            }
        };
        let hero = hero(ui, room, Icon::Rocket, ORANGE, &words, &below);
        let end = hero.right_center() - vec2(18.0, 0.0);
        if let Some(start) = asked {
            let (no, yes) = two(ui, end, "Cancel", if start.on { "Turn off" } else { "Turn on" }, Kind::Main);
            if no || yes {
                self.panel.as_mut().expect("only drawn while it's open").switching = None;
            }
            if yes {
                match self.machine.set_start(start, !start.on) {
                    // It stays where it is in the list, so nothing jumps away from under the mouse.
                    Ok(()) => {
                        self.starts.iter_mut().filter(|other| other.id() == start.id()).for_each(|other| other.on = !start.on);
                        if self.asked > 0 {
                            // What's on its way may still be from before.
                            self.fresh = None;
                        }
                        self.sound(Sound::Tick);
                    }
                    Err(why) => self.say_bad(why),
                }
            }
        } else if !self.known.1 {
            spinner(ui, end - vec2(12.0, 0.0), 24.0, TEXT);
        }
        if starts.is_empty() {
            return;
        }
        const ROW: f32 = 46.0;
        let top = hero.bottom() + 12.0;
        let all = starts.len() as f32 * ROW + 8.0;
        let list = Rect::from_min_size(pos2(room.left(), top), vec2(room.width(), all.min(WINDOW.y - EDGE - top)));
        card(ui.painter(), list);
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, ROW);
        let inside = part(ui, list.shrink2(vec2(0.0, 1.0)));
        let painter = inside.painter().clone();
        for (n, start) in starts.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(list.left(), list.top() + 4.0 + n as f32 * ROW - at), vec2(list.width(), ROW));
            if !rect.intersects(list) {
                continue;
            }
            let id = Id::unique(("start", start.id()));
            // Counted from the first that can be seen.
            let turn = n.saturating_sub((at / ROW) as usize);
            let placed = enter(self.entering, turn);
            let rect = rect.translate(vec2(0.0, motion::near(&ctx, 12.0 * (1.0 - placed))));
            let mut painter = painter.clone();
            painter.multiply_opacity(placed);
            let entering = self.entering;
            let answer = press(&inside, rect, id, &start.name);
            if n > 0 {
                painter.hline(rect.left() + 56.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
            }
            let marked = asked.is_some_and(|other| other.id() == start.id());
            glow(&painter, rect.shrink2(vec2(4.0, 2.0)), 9.0, 12, near(&ctx, &answer).max(motion::turn(&ctx, id.with("marked"), marked, motion::QUICK)));
            focused(&painter, rect.shrink2(vec2(4.0, 2.0)), 9.0, &answer);
            let there = motion::turn(&ctx, id.with("bright"), start.on, motion::QUICK);
            self.logo(&painter, Rect::from_center_size(rect.left_center() + vec2(29.0, 0.0), Vec2::splat(if start.picture.is_some() { 32.0 } else { 30.0 })), start, 0.5 + 0.5 * there);
            write(&painter, rect.left_center() + vec2(56.0, 0.0), &start.name, bold(14.0), 270.0, QUIET.lerp_to_gamma(TEXT, there));
            let end = rect.right_center() - vec2(14.0, 0.0);
            let mut switch = part(&inside, rect.intersect(list));
            switch.multiply_opacity(placed);
            toggle(&switch, end - vec2(17.0, 0.0), id, start.on);
            let words = if start.on { start.weight.map_or("", Weight::name) } else { "Off" };
            write(&painter, end - vec2(106.0, 0.0), words, medium(13.0), 60.0, QUIET);
            let ink = match start.weight {
                Some(Weight::Heavy) => RED,
                Some(Weight::Medium) => AMBER,
                _ => GREEN,
            };
            for bar in 0..3 {
                let lit = start.on && start.weight.is_some_and(|weight| bar <= weight as usize);
                let lit = motion::turn(&ctx, id.with(("bar", bar)), lit, motion::SMOOTH);
                let place = Rect::from_min_size(end - vec2(172.0 - bar as f32 * 19.0, 3.0), vec2(16.0, 6.0));
                painter.rect_filled(place, round(3.0), white(26));
                // They fill up from the left, one after the other.
                let full = lit * enter(entering, turn + 1 + bar * 2);
                if full > 0.0 {
                    painter.rect_filled(place.with_max_x(place.left() + place.width() * full), round(3.0), ink.gamma_multiply(lit));
                }
            }
            if answer.clicked()
                && let Some(panel) = &mut self.panel
            {
                panel.switching = (!marked).then(|| start.id());
            }
        }
        scroll_bar(ui.painter(), list, all, at);
    }

    // ------------------------------------------------------------ about

    fn about_page(&mut self, ui: &egui::Ui, room: Rect) {
        let painter = ui.painter();
        let (buttons, spot, less) = popup::links::places(notice::has_card(&self.updates));
        let middle = pos2(room.center().x, 154.0 + less * 0.375);
        mark(painter, middle, 72.0);
        write_mid(painter, middle + vec2(0.0, 55.0), NAME, bold(22.0), 200.0, TEXT);
        write_mid(painter, middle + vec2(0.0, 77.0), &format!("Version {VERSION}"), medium(13.0), 200.0, QUIET);
        let mut pressed = popup::links::row(ui, middle + vec2(0.0, buttons), NAME, VERSION);
        let top = middle.y + spot;
        const WIDE: f32 = 132.0;
        let left = room.center().x - (3.0 * WIDE + 20.0) / 2.0;
        if notice::has_card(&self.updates) {
            notice::card(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * WIDE + 20.0, 104.0)), &self.updates, NAME);
        } else {
            pressed = pressed.or(popup::links::news(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * WIDE + 20.0, popup::links::NEWS)), NAME, CHANGELOG));
        }
        if !popup::store::from_store() && notice::switches(ui, Rect::from_min_size(pos2(left, top + 114.0 - less), vec2(3.0 * WIDE + 20.0, notice::SWITCHES)), &self.updates, "When you’re not using it") {
            self.sound(Sound::Tick);
        }
        if let Some(address) = pressed {
            // A test presses them too.
            if !cfg!(test) {
                popup::platform::open_page(&address);
            }
            self.sound(Sound::Tick);
        }
    }
}

/// The map seen from a little too close, for coming back out of a part of it.
pub(super) fn beyond() -> Rect {
    let area = map_area();
    area.expand2(area.size() * 0.11)
}

pub(super) fn map_area() -> Rect {
    Rect::from_min_max(pos2(SIDE + EDGE, TOP), pos2(WINDOW.x - EDGE, WINDOW.y - EDGE - STRIP - 12.0))
}

/// Where one of the map's tiles is.
fn place_of(sizes: &[u64], area: Rect, at: usize) -> Option<Rect> {
    map::squares(sizes, area.width() + 5.0, area.height() + 5.0).get(at).map(|[x, y, w, h]| Rect::from_min_size(area.min + vec2(*x, *y), vec2(w - 5.0, h - 5.0)))
}

/// What someone wants with the game that's selected.
enum Wish {
    Inside(usize),
    Show(PathBuf),
    Uninstall(Option<u32>),
}

/// How much of a tile is kept free for its name and size.
const WORDS: f32 = 46.0;
