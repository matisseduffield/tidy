//! The window: the map of a drive, what can go, what starts along, and about.

use super::*;
use kinds::Kind as Sort;
use closer_page::{Top, View};
use tidy::{map, tiles::{self, Tile, What}};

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
    /// Which kind is being looked into, and the folders that were gone through. Empty for the whole drive.
    path: Vec<(Sort, usize)>,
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
    pub(super) scroll: f32,
    /// Where the map was gone into, or come out of: its tiles grow from there.
    from: Option<Rect>,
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
        Self { section, letter, path: Vec::new(), selected: None, sure: false, switching: None, view: Default::default(), close: View::Map, before: View::Map, scroll: 0.0, from: None }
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
        (self.selected, self.sure, self.switching, self.scroll, self.from) = (None, false, None, 0.0, None);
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
    Bin(PathBuf, Taken),
    /// By Steam, or in Windows' own list of apps.
    Uninstall(Option<u32>),
}

impl Removal {
    pub(super) fn says(&self) -> &'static str {
        match self {
            Self::Bin(..) => "Goes to the Recycle Bin",
            Self::Uninstall(Some(_)) => "Steam asks once more",
            Self::Uninstall(None) => "Opens the list in Windows",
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
    hero_with(ui, room, colour, words, below, |painter, tile| {
        painter.rect_filled(tile, round(14.0), Color32::from_black_alpha(95));
        draw(painter, tile.center(), icon, 27.0, 1.5, colour.lerp_to_gamma(Color32::WHITE, 0.55));
    })
}

/// The same with something else than a drawing.
pub(super) fn hero_with(ui: &egui::Ui, room: Rect, colour: Color32, words: &str, below: &str, face: impl FnOnce(&Painter, Rect)) -> Rect {
    let rect = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width(), 84.0));
    let painter = ui.painter();
    coloured(painter, rect, 14.0, colour);
    let tile = Rect::from_min_size(rect.min + vec2(17.0, 17.0), Vec2::splat(50.0));
    face(painter, tile);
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
        let ctx = self.ctx.clone();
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
        if panel.section == Section::Drives && !panel.close.is_whole() {
            if panel.close == View::Biggest && !self.closer.typed.is_empty() {
                self.closer.typed.clear();
                return true;
            }
            let before = panel.before;
            self.see(before);
            return true;
        }
        if panel.section == Section::Drives && self.closer.line.take().is_some() {
            return true;
        }
        if panel.section == Section::Drives && panel.selected.take().is_some() {
            return true;
        }
        if panel.section == Section::Drives && panel.path.pop().is_some() {
            panel.turn(&ctx);
            panel.from = Some(beyond());
            self.sound(Sound::Page);
            return true;
        }
        false
    }

    fn sidebar(&mut self, ui: &egui::Ui, side: Rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(side, 0.0, BAR);
        painter.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0, white(14)));
        write(painter, pos2(18.0, 33.0), NAME, bold(16.0), 100.0, TEXT);
        let place = |top: f32| Rect::from_min_size(pos2(10.0, top), vec2(SIDE - 21.0, 34.0));
        let now = self.panel.as_ref().map(|panel| panel.section);
        let size = self.picked_size();
        let on = self.starts.iter().filter(|start| start.on).count();
        let rows = [
            (Section::Drives, 61.0, Icon::Drive, VIOLET, "Drives", String::new()),
            (Section::Clean, 97.0, Icon::Sparkles, LEAF, "Clean up", if size > 0 { kinds::size(size) } else { String::new() }),
            (Section::Apps, 133.0, Icon::Apps, PINK, "Apps", self.installed.many()),
            (Section::Startup, 169.0, Icon::Rocket, ORANGE, "Startup", if on > 0 { on.to_string() } else { String::new() }),
            (Section::Backup, 205.0, Icon::Shield, TEAL, "Backup", if self.keeping.kept.items.is_empty() { String::new() } else { self.keeping.kept.items.len().to_string() }),
            (Section::Settings, 464.0, Icon::Sliders, BLUE, "Settings", String::new()),
            (Section::About, 500.0, Icon::Info, GREY, "About", String::new()),
        ];
        for (section, top, icon, colour, words, end) in rows {
            let rect = place(top);
            let answer = press(ui, rect, Id::unique(("section", section)), words);
            let on = motion::turn(&ctx, answer.id.with("on"), now == Some(section), motion::QUICK);
            glow(painter, rect, 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(painter, rect, 9.0, &answer);
            badge(painter, rect.left_center() + vec2(20.0, 0.0), icon, colour, 22.0);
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
        let rect = place(536.0);
        let answer = press(ui, rect, Id::unique("quit"), "Quit Tidy");
        let lit = near(&ctx, &answer);
        glow(painter, rect, 9.0, 12, lit);
        focused(painter, rect, 9.0, &answer);
        let ink = QUIET.lerp_to_gamma(TEXT, lit);
        draw(painter, rect.left_center() + vec2(20.0, 0.0), Icon::Power, 15.0, 1.5, ink);
        write(painter, rect.left_center() + vec2(41.0, 0.0), "Quit", medium(14.0), 90.0, ink);
        if answer.clicked() {
            self.quit();
        }
    }

    // ------------------------------------------------------------ drives

    fn drives_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        let Some(letter) = self.panel.as_ref().map(|panel| panel.letter) else { return };
        let Some(space) = self.spaces.iter().find(|space| space.letter == letter).cloned() else {
            title(ui, room, "Drives");
            return;
        };
        let on = self.spaces.iter().position(|other| other.letter == letter).unwrap_or(0);
        let known = self.looks.contains_key(&letter);
        let Some(panel) = &self.panel else { return };
        let (view, inside) = (panel.close, panel.path.last().copied().filter(|_| known && panel.close == View::Map));
        // Where this is, and what's there.
        let (here, shown) = match (self.looks.get(&letter), inside) {
            (Some(look), None) if view == View::Map => (0, tiles::whole(&look.drive, &look.named())),
            (Some(look), Some((kind, at))) => {
                let games = if kind == Sort::Games && at == 0 { tiles::more_games(&look.drive, &look.named()) } else { vec![] };
                if games.is_empty() { tiles::inside(&look.drive, kind, at) } else { (0, games) }
            }
            _ => (0, vec![]),
        };
        let deeper = inside.map(|(kind, at)| if at == 0 { kind.name().to_owned() } else { self.looks[&letter].drive.folders[here].name.clone() });
        let mut go = None;
        match self.drives_top(ui, room, &space, on, view, deeper.as_deref(), known) {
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
            Some(Top::Back) if view.is_whole() => go = Some(None),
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
        if view != View::Map {
            return self.closer_page(ui, room, view, letter);
        }
        let look = &self.looks[&letter];
        let panel = self.panel.as_ref().expect("only drawn while it's open");

        let area = map_area();
        let sizes: Vec<u64> = shown.iter().map(|tile| tile.size).collect();
        let mut select = panel.selected;
        let mut pressed = None;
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
                pressed = Some(rect);
                match tile.what {
                    What::Kind => go = Some(Some((tile.kind, 0))),
                    What::Rest => {}
                    // A second press goes in.
                    What::Folder(folder) if select == Some(at) => go = Some(Some((tile.kind, folder))),
                    // And of what can't be gone into, it lets go again.
                    _ if select == Some(at) => select = None,
                    _ => select = Some(at),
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
        match go {
            Some(None) => {
                panel.path.pop();
                panel.turn(&ctx);
                panel.from = Some(beyond());
                self.sound(Sound::Page);
                return;
            }
            Some(Some(next)) => {
                panel.path.push(next);
                panel.turn(&ctx);
                panel.from = pressed;
                self.sound(Sound::Page);
                return;
            }
            None => {}
        }
        match wanted {
            None => {}
            Some(Wish::Inside(kind, at)) => {
                panel.path.push((kind, at));
                panel.turn(&ctx);
                panel.from = select.and_then(|at| place_of(&sizes, area, at));
                self.sound(Sound::Page);
            }
            Some(Wish::Show(path)) => self.machine.show(&path),
            Some(Wish::Remove(Removal::Uninstall(app))) => self.machine.uninstall(app),
            Some(Wish::Remove(Removal::Bin(path, taken))) => {
                self.aside(move |machine| {
                    let end = machine.recycle(&path);
                    News::Removed(path, taken, end)
                });
            }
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
        let (_, colour) = sort_look(tile.kind);
        let inside = self.panel.as_ref().is_some_and(|panel| !panel.path.is_empty());
        let art = match tile.what {
            What::Game(folder) | What::Folder(folder) => look.games.iter().find(|game| game.at == folder).and_then(|game| game.texture.as_ref()),
            _ => None,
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
            None if tile.what == What::Rest => map_art::ground(painter, rect, CORNER, colour, 0.25),
            None => {
                let what = if matches!(tile.what, What::Folder(_)) { Sort::Other } else { tile.kind };
                // Next to each other they'd be one big patch of the same colour.
                map_art::fill(painter, rect, CORNER, tile.kind, what, words, if inside { (1.0 - at as f32 * 0.07).max(0.4) } else { 1.0 }, pointed);
            }
        }
        if tile.what != What::Rest {
            glow(painter, rect, CORNER, 14, pointed);
        }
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
        let game = match tile.what {
            What::Game(folder) => look.games.iter().find(|game| game.at == folder),
            _ => None,
        };
        let path = match &tile.what {
            What::Game(at) | What::Folder(at) => look.drive.path(*at),
            What::File(at) => look.drive.path(*at).join(&tile.name),
            _ => return None,
        };
        let removal = self.removal(tile, look, &path);
        let (icon, colour) = sort_look(tile.kind);
        let painter = ui.painter();
        let picture = Rect::from_center_size(rect.left_center() + vec2(31.0, 0.0), Vec2::splat(38.0));
        match game.and_then(|game| game.texture.as_ref()) {
            Some(art) => game_cover(painter, picture, picture.size(), round(10.0), art, 1.0, 0.0),
            None => badge(painter, picture.center(), inside_icon(tile, icon), colour, 38.0),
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
        if let Some(removal) = removal {
            let (done, near) = hold(ui, place(REMOVE), Id::unique("remove"), REMOVE, Kind::Danger, held_for(&removal), true);
            says = near.then(|| removal.says());
            if done {
                wish = Some(Wish::Remove(removal));
            }
        }
        if button(ui, place("Show"), Id::unique("show"), "Show", None, Kind::Quiet, true) {
            wish = Some(Wish::Show(path));
        }
        if let What::Folder(at) = tile.what
            && button(ui, place("Look inside"), Id::unique("inside"), "Look inside", None, Kind::Quiet, true)
        {
            wish = Some(Wish::Inside(tile.kind, at));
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

    pub(super) fn removal(&self, tile: &Tile, look: &Look, path: &Path) -> Option<Removal> {
        let letter = self.panel.as_ref()?.letter;
        // There's no Recycle Bin on a stick, so nothing there could be brought back.
        let loose = self.spaces.iter().any(|space| space.letter == letter && space.loose);
        match tile.what {
            What::Game(folder) => Some(Removal::Uninstall(look.games.iter().find(|game| game.at == folder)?.game.as_ref().map(|game| game.app))),
            What::Folder(at) => {
                let sizes = &look.drive.folders[at].sizes;
                // A folder may hold more than the kind it's shown for.
                let own = [Sort::Games, Sort::Apps, Sort::Windows].iter().all(|kind| sizes[*kind as usize] == 0) && !look.drive.has_copies(at);
                (!loose && own && tiles::may_remove(&look.drive.parts(at))).then(|| Removal::Bin(path.to_owned(), Taken { letter, at, file: None }))
            }
            What::File(at) => {
                let mut parts = look.drive.parts(at);
                parts.push(tile.name.clone());
                (!loose && tiles::may_remove(&parts)).then(|| Removal::Bin(path.to_owned(), Taken { letter, at, file: Some(tile.name.clone()) }))
            }
            _ => None,
        }
    }

    // ------------------------------------------------------------ clean up

    fn clean_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Clean up");
        let size = self.picked_size();
        let own = Junk::ALL.into_iter().any(|junk| !junk.safe() && self.is_picked(junk));
        let (words, below) = match () {
            () if self.clearing => ("Clearing".to_owned(), "This can take a moment"),
            () if !self.known.0 => ("Looking".into(), "This can take a moment"),
            () if size > 0 => (format!("{} picked", kinds::size(counting(&ctx, "picked", size))), if own { "Your own files go to the Recycle Bin" } else { "This can’t be undone" }),
            () if self.heaps.iter().all(|heap| heap.size == 0) => ("All clean".into(), "Nothing to clear"),
            () => ("Nothing picked".into(), "Press what can go"),
        };
        let card = hero(ui, room, Icon::Sparkles, LEAF, &words, below);
        if let Some(gone) = motion::run(&ctx, cleared(), 0.75) {
            sparks(ui.painter(), pos2(card.left() + 42.0, card.center().y), gone / 0.75);
        }
        let end = card.right_center() - vec2(18.0, 0.0);
        if self.clearing || !self.known.0 {
            spinner(ui, end - vec2(12.0, 0.0), 24.0, TEXT);
        } else if size > 0 {
            let wide = button_width(ui, CLEAR, false);
            if hold(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("clear"), CLEAR, Kind::Main, self.held_heaps(), true).0 {
                self.clear();
            }
        } else {
            let wide = button_width(ui, "Look again", true);
            if button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("look again"), "Look again", Some(Icon::Again), Kind::Main, true) {
                self.refresh(true);
            }
        }
        const GAP: f32 = 12.0;
        let wide = (room.width() - 2.0 * GAP) / 3.0;
        let top = card.bottom() + GAP;
        let high = (WINDOW.y - EDGE - top - GAP) / 2.0;
        for (at, junk) in Junk::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(room.left() + (at % 3) as f32 * (wide + GAP), top + (at / 3) as f32 * (high + GAP)), vec2(wide, high));
            let size = self.heap(junk);
            let answer = press(ui, rect, Id::unique(("junk", junk)), junk.name());
            let there = enter(self.entering, at + 1);
            let rect = Rect::from_center_size(rect.center(), rect.size() * (0.93 + 0.07 * there));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            let painter = &painter;
            painter.rect_filled(rect, round(14.0), CARD);
            let on = self.is_picked(junk);
            // What's picked lights up in its own colour.
            let mut light = painter.clone();
            light.multiply_opacity(0.42 * motion::turn(&ctx, answer.id.with("light"), on, motion::SMOOTH));
            coloured(&light, rect, 14.0, junk_look(junk).1);
            if size > 0 {
                glow(painter, rect, 14.0, 13, near(&ctx, &answer));
            }
            focused(painter, rect, 14.0, &answer);
            let (icon, colour) = junk_look(junk);
            let bright = motion::turn(&ctx, answer.id.with("on"), size > 0, motion::SMOOTH);
            let mut inside = painter.clone();
            inside.multiply_opacity(0.45 + 0.55 * bright);
            badge(&inside, rect.min + vec2(37.0, 37.0), icon, colour, 42.0);
            write(&inside, rect.left_bottom() + vec2(16.0, -43.0), junk.name(), bold(14.5), wide - 30.0, TEXT);
            let words = if !self.known.0 { String::new() } else if size == 0 { "Nothing".into() } else if junk == Junk::Temporary {
                // The folder itself holds more, but what's new may still be needed.
                format!("{}, over {} old", kinds::size(counting(&ctx, junk.name(), size)), settings::days(self.prefs.rest_days.max(2)))
            } else { kinds::size(counting(&ctx, junk.name(), size)) };
            write(&inside, rect.left_bottom() + vec2(16.0, -22.0), &words, medium(13.0), wide - 30.0, QUIET);
            if size > 0 {
                tick(&ctx, painter, pos2(rect.right() - 26.0, rect.top() + 27.0), 22.0, answer.id, on);
            }
            if answer.clicked() && size > 0 && !self.clearing {
                if !self.picked.remove(&junk) {
                    self.picked.insert(junk);
                }
                self.sound(Sound::Tick);
            }
        }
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
            Some(start) => (format!("Start {} again?", start.name), "It opens along with Windows".into()),
            None if !self.known.1 => ("Looking".into(), String::new()),
            None if on == 0 => ("Nothing starts along".into(), "Windows starts as fast as it can".into()),
            None => {
                let some = |many: usize, what: &str| format!("{many} {what}{}", if many == 1 { "" } else { "s" });
                (if heavy == 0 { "Nothing heavy".into() } else { some(heavy, "heavy app") }, if on == 1 { "1 starts with Windows".into() } else { format!("{on} start with Windows") })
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
        let middle = pos2(room.center().x, 172.0);
        mark(painter, middle, 88.0);
        write_mid(painter, middle + vec2(0.0, 72.0), NAME, bold(22.0), 200.0, TEXT);
        write_mid(painter, middle + vec2(0.0, 96.0), &format!("Version {VERSION}"), medium(13.0), 200.0, QUIET);
        let free: u64 = self.spaces.iter().map(|space| space.free).sum();
        let on = self.starts.iter().filter(|start| start.on).count();
        let tiles = [
            (Icon::Drive, VIOLET, kinds::size(free), "Free"),
            (Icon::Sparkles, LEAF, kinds::size(self.heaps.iter().map(|heap| heap.size).sum()), "Can go"),
            (Icon::Rocket, ORANGE, on.to_string(), "At startup"),
        ];
        let top = middle.y + 130.0;
        const WIDE: f32 = 132.0;
        let left = room.center().x - (3.0 * WIDE + 20.0) / 2.0;
        if notice::has_card(&self.updates) {
            notice::card(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * WIDE + 20.0, 104.0)), &self.updates, NAME);
        } else {
            for (at, (icon, colour, number, words)) in tiles.into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(left + at as f32 * (WIDE + 10.0), top), vec2(WIDE, 104.0));
                card(painter, rect);
                badge(painter, rect.min + vec2(27.0, 27.0), icon, colour, 26.0);
                write(painter, rect.min + vec2(14.0, 62.0), &number, bold(17.0), WIDE - 28.0, TEXT);
                write(painter, rect.min + vec2(14.0, 83.0), words, medium(12.5), WIDE - 28.0, QUIET);
            }
        }
        if notice::switch(ui, Rect::from_min_size(pos2(left, top + 116.0), vec2(3.0 * WIDE + 20.0, notice::SWITCH)), &self.updates) {
            self.sound(Sound::Tick);
        }
    }
}

/// The map seen from a little too close, for coming back out of a part of it.
fn beyond() -> Rect {
    let area = map_area();
    area.expand2(area.size() * 0.11)
}

fn map_area() -> Rect {
    Rect::from_min_max(pos2(SIDE + EDGE, TOP), pos2(WINDOW.x - EDGE, WINDOW.y - EDGE - STRIP - 12.0))
}

/// Where one of the map's tiles is.
fn place_of(sizes: &[u64], area: Rect, at: usize) -> Option<Rect> {
    map::squares(sizes, area.width() + 5.0, area.height() + 5.0).get(at).map(|[x, y, w, h]| Rect::from_min_size(area.min + vec2(*x, *y), vec2(w - 5.0, h - 5.0)))
}

/// What someone wants with the tile that's selected.
enum Wish {
    Inside(Sort, usize),
    Show(PathBuf),
    Remove(Removal),
}

/// How much of a tile is kept free for its name and size.
const WORDS: f32 = 46.0;

/// Inside a kind, folders look like folders.
fn inside_icon(tile: &Tile, icon: Icon) -> Icon {
    if matches!(tile.what, What::Folder(_)) { Icon::Folder } else { icon }
}
