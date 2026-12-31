//! Looking closer at a drive: every folder, kinds of files, the biggest ones, what's there twice, what nobody touched, and what grew.

use super::*;
use kinds::Kind as Sort;
use tidy::{grew::{self, Grown}, listing::Entry, scan::Held, sift::{self, Order, Spot, Wish}, tiles, twins};
use window::{Removal, TOP, rolled, sort_look};

const DAY: u64 = 86_400;
const STRIP: f32 = 62.0;
const ROW: f32 = 40.0;
/// A row with two lines.
const TALL: f32 = 52.0;

/// What's shown of a drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View { #[default] Map, Folders, Kinds, Biggest, Twins, Untouched, Grew }

impl View {
    /// The ways to look at the whole drive. The others are pages of their own, one step further in.
    pub const WHOLE: [Self; 3] = [Self::Map, Self::Folders, Self::Kinds];
    const FINDS: [Self; 4] = [Self::Biggest, Self::Twins, Self::Untouched, Self::Grew];

    pub fn is_whole(self) -> bool { Self::WHOLE.contains(&self) }

    fn look(self) -> (Icon, Color32, &'static str) {
        match self {
            Self::Map => (Icon::Apps, VIOLET, "Map"),
            Self::Folders => (Icon::Tree, ORANGE, "Every folder"),
            Self::Kinds => (Icon::Pie, TEAL, "Kinds of files"),
            Self::Biggest => (Icon::Files, BLUE, "Biggest files"),
            Self::Twins => (Icon::Twins, PINK, "Saved twice"),
            Self::Untouched => (Icon::Hourglass, ORANGE, "Untouched"),
            Self::Grew => (Icon::Grew, CORAL, "What grew"),
        }
    }
}

const CORAL: Color32 = Color32::from_rgb(0xF2, 0x74, 0x50);

/// Which files the list with the biggest shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Only { #[default] All, Videos, Photos, Zips, Games, Other }

const ZIPS: [&str; 9] = ["zip", "7z", "rar", "iso", "gz", "tar", "xz", "cab", "zst"];

impl Only {
    const ALL: [(Self, &str); 6] = [(Self::All, "All"), (Self::Videos, "Videos"), (Self::Photos, "Photos"), (Self::Zips, "Zips"), (Self::Games, "Games"), (Self::Other, "Other")];

    fn fits(self, kind: Sort, file: &Held) -> bool {
        let zip = kind == Sort::Other && ZIPS.contains(&kinds::ending(&file.name).as_str());
        match self {
            Self::All => true,
            Self::Videos => kind == Sort::Videos,
            Self::Photos => kind == Sort::Photos,
            Self::Games => kind == Sort::Games,
            Self::Zips => zip,
            Self::Other => !zip && matches!(kind, Sort::Other | Sort::Apps | Sort::Windows),
        }
    }
}

/// Files that are the same, and what each takes.
pub struct Group { pub size: u64, pub paths: Vec<PathBuf> }

/// What the tiles below the map say. Added up once for each look at a drive.
#[derive(Clone, Copy, Default)]
pub struct Sums { many: u64, untouched: u64, grew: Option<i64> }

/// A line in the list with every folder.
#[derive(Clone)]
struct Line { deep: usize, key: String, name: String, beside: String, size: u64, kind: Sort, what: What }

#[derive(Clone, PartialEq)]
enum What {
    Drive,
    Kind(Sort),
    /// The rest of a kind, which can't be opened.
    Rest,
    /// Its place in the drive if it's big enough to be known, and the app of a game.
    Folder(PathBuf, Option<usize>, bool),
    File(PathBuf),
    Waiting,
}

/// What this remembers between two frames.
#[derive(Default)]
pub struct Closer {
    pub typed: String,
    pub only: Only,
    pub order: Order,
    /// What was typed when the list was made, and the list.
    rows: Option<(String, Only, Order, Vec<Spot>)>,
    untouched: Option<Vec<Spot>>,
    /// What's picked to go.
    pub picked: HashMap<PathBuf, u64>,
    pub twins: HashMap<char, Vec<Group>>,
    pub hunting: Option<(char, Arc<Progress>, u64)>,
    pub sums: HashMap<char, Sums>,
    open: HashSet<String>,
    lists: HashMap<PathBuf, Option<Vec<Entry>>>,
    lines: Option<Vec<Line>>,
    /// The line that's selected, by its key.
    pub line: Option<String>,
    pub month: bool,
    grown: Option<(bool, Vec<Grown>)>,
    /// How many are on their way to the Recycle Bin.
    pub going: bool,
}

impl Closer {
    /// The lists are made again, as the drive isn't the same or not the same as it was.
    pub fn renew(&mut self) { (self.rows, self.untouched, self.lines, self.grown) = (None, None, None, None) }

    /// Another drive: nothing that was opened or picked is on it.
    pub fn leave(&mut self) {
        self.renew();
        self.picked.clear();
        self.open.clear();
        self.lists.clear();
        self.line = None;
    }

    /// A file or a whole folder isn't there any more, so what was the same as something in it may be the only one now.
    pub fn gone(&mut self, letter: char, path: &Path) {
        let Some(groups) = self.twins.get_mut(&letter) else { return };
        groups.iter_mut().for_each(|group| group.paths.retain(|known| !known.starts_with(path)));
        groups.retain(|group| group.paths.len() > 1);
    }

    pub fn stop(&mut self) { if let Some((_, progress, _)) = self.hunting.take() { progress.stop.store(true, Ordering::Relaxed) } }
}

pub(super) fn plural(many: u64, one: &str) -> String {
    let digits = many.to_string();
    let grouped: String = digits.chars().enumerate().flat_map(|(at, c)| (at > 0 && (digits.len() - at) % 3 == 0).then_some(',').into_iter().chain([c])).collect();
    format!("{grouped} {one}{}", if many == 1 { "" } else { "s" })
}

/// How long ago something was changed.
pub(super) fn ago(at: u64, now: u64) -> String {
    let (days, many) = (now.saturating_sub(at) / DAY, |many: u64, one: &str| format!("{} ago", plural(many, one)));
    match days {
        _ if at == 0 => "some time ago".into(),
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=13 => many(days, "day"),
        14..=59 => many(days / 7, "week"),
        60..=364 => many(days / 30, "month"),
        _ => many(days / 365, "year"),
    }
}

/// The folders something is in, without what everyone's are in.
pub(super) fn place(parts: &[String]) -> String {
    // In a game, its name says it all.
    if let Some(end) = (1..=parts.len()).find(|&end| kinds::is_one_game(&parts[..end])) {
        return match &parts[end..] { [] => parts[end - 1].clone(), [last] => format!("{} / {last}", parts[end - 1]), [.., last] => format!("{} / … / {last}", parts[end - 1]) };
    }
    let own = parts.len() > 2 && parts[0].eq_ignore_ascii_case("users");
    let shown = if own { &parts[2..] } else { parts };
    match shown {
        [] => "Right on the drive".into(),
        [first, .., above, last] if shown.len() > 3 => format!("{first} / … / {above} / {last}"),
        _ => shown.join(" / "),
    }
}

/// The names below the drive.
fn parts_of(path: &Path, root: &Path) -> Vec<String> {
    path.strip_prefix(root).map(|rest| rest.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

pub(super) fn file_look(name: &str, kind: Sort) -> (Icon, Color32) {
    let ending = kinds::ending(name);
    match kind {
        Sort::Other if ZIPS.contains(&ending.as_str()) => (Icon::Zip, ORANGE),
        Sort::Other if matches!(ending.as_str(), "mp3" | "wav" | "flac" | "m4a" | "ogg") => (Icon::Music, PINK),
        Sort::Other if matches!(ending.as_str(), "pdf" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx") => (Icon::Text, BLUE),
        Sort::Other => (Icon::File, GREY),
        _ => sort_look(kind),
    }
}

/// What files with this ending are, in words.
fn ending_look(ending: &str) -> (&'static str, Color32) {
    match ending {
        "" => ("No ending", GREY),
        "pak" | "vpk" | "ucas" | "utoc" | "forge" | "bnk" | "wem" | "bsa" | "ba2" | "rpf" | "assets" | "bundle" | "gcf" | "ff" | "xpak" | "psarc" | "big" => ("Game files", VIOLET),
        "dll" | "exe" | "msi" | "sys" | "pyd" | "so" | "node" | "msix" | "appx" => ("App parts", BLUE),
        "lib" | "pdb" | "rlib" | "rmeta" | "obj" | "o" | "js" | "ts" | "py" | "rs" | "c" | "h" | "cpp" | "java" | "jar" | "map" | "json" | "xml" => ("Code", TEAL),
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" | "opus" => ("Music", PINK),
        "pdf" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "md" | "csv" => ("Documents", BLUE),
        "vhd" | "vhdx" | "vmdk" | "img" | "wim" | "esd" => ("Disk pictures", GREY),
        "db" | "sqlite" | "dat" | "bin" | "cache" | "data" | "log" | "tmp" | "etl" | "idx" => ("Data", GREY),
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => ("Fonts", TEAL),
        _ if ZIPS.contains(&ending) => ("Zips", ORANGE),
        _ => match kinds::of_file(&format!("x.{ending}")) {
            Sort::Videos => ("Videos", CORAL),
            Sort::Photos => ("Photos", LEAF),
            _ => ("Other files", GREY),
        },
    }
}

/// How much of something there is, against the most there is.
fn meter(painter: &Painter, left: Pos2, wide: f32, part: f32, ink: Color32) {
    let track = Rect::from_min_size(left - vec2(0.0, 3.0), vec2(wide, 6.0));
    painter.rect_filled(track, round(3.0), white(20));
    if part > 0.0 { painter.rect_filled(track.with_max_x(track.left() + (wide * part.min(1.0)).max(6.0)), round(3.0), ink); }
}

/// How wide the switch between drives is, so that others can go beside it.
pub(super) fn segments_width(ui: &egui::Ui, words: &[&str]) -> f32 {
    words.iter().map(|w| layout(ui.painter(), w, bold(12.5), 200.0, TEXT).size().x.ceil() + 22.0).sum::<f32>() + 6.0
}

/// The switch with only drawings on it.
fn ways(ui: &egui::Ui, end: Pos2, now: View) -> Option<View> {
    const WIDE: f32 = 34.0;
    let all = Rect::from_min_max(pos2(end.x - 3.0 * WIDE - 6.0, end.y - 15.0), pos2(end.x, end.y + 15.0));
    ui.painter().rect_filled(all, round(9.0), Color32::from_black_alpha(90));
    let mut pressed = None;
    for (at, view) in View::WHOLE.into_iter().enumerate() {
        let (icon, _, says) = view.look();
        let rect = Rect::from_min_size(all.min + vec2(3.0 + at as f32 * WIDE, 3.0), vec2(WIDE, 24.0));
        let answer = press(ui, rect, Id::unique(("way", at)), says);
        let there = motion::turn(ui.ctx(), answer.id.with("on"), view == now, motion::QUICK);
        if there > 0.0 { ui.painter().rect_filled(Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * there)), round(7.0), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(there)); }
        focused(ui.painter(), rect, 7.0, &answer);
        draw(ui.painter(), rect.center(), icon, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, there.max(near(ui.ctx(), &answer))));
        if answer.clicked() && view != now { pressed = Some(view) }
    }
    pressed
}

/// A field to look for something in, any height.
pub(super) fn type_in(ui: &egui::Ui, field: Rect, id: Id, typed: &mut String, hint: &str) {
    let painter = ui.painter();
    painter.rect_filled(field, round(10.0), CARD);
    draw(painter, field.left_center() + vec2(19.0, 0.0), Icon::Search, 16.0, 1.6, QUIET);
    let any = !typed.is_empty();
    let above = field.height() / 2.0 - 8.5;
    let mut inside = egui::Ui::new(ui.ctx().clone(), id.with("field"), egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(Rect::from_min_max(field.min + vec2(38.0, above), field.max - vec2(if any { 38.0 } else { 12.0 }, 4.0))));
    inside.set_opacity(ui.opacity());
    // A cursor that blinks would draw everything again twice a second.
    inside.visuals_mut().text_cursor.blink = false;
    inside.add(egui::TextEdit::singleline(typed).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(medium(14.0)).text_color(TEXT).hint_text(egui::RichText::new(hint).font(medium(14.0)).color(QUIET)).desired_width(f32::INFINITY));
    if any && icon_button(ui, field.right_center() - vec2(19.0, 0.0), 26.0, Icon::Cross, "Clear what’s typed").clicked() { typed.clear() }
}

/// What was pressed at the top of the page.
pub(super) enum Top { Drive(usize), View(View), Again, Back }

impl App {
    /// The title and the switches at its right.
    pub(super) fn drives_top(&self, ui: &egui::Ui, room: Rect, space: &Space, on: usize, view: View, deeper: Option<&str>, known: bool) -> Option<Top> {
        let mut top = None;
        let names: Vec<String> = self.spaces.iter().map(|space| format!("{}:", space.letter)).collect();
        let mut end = pos2(room.right() - 32.0, 33.0);
        if names.len() > 1 {
            let words: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(at) = segments(ui, end, "drive", &words, on).filter(|at| *at != on) { top = Some(Top::Drive(at)) }
            end.x -= segments_width(ui, &words) + 10.0;
        }
        if !view.is_whole() || deeper.is_some() {
            if icon_button(ui, pos2(room.left() + 10.0, 33.0), 30.0, Icon::Left, "Back").clicked() { top = Some(Top::Back) }
            write(ui.painter(), pos2(room.left() + 34.0, 33.0), deeper.unwrap_or(view.look().2), bold(20.0), 230.0, TEXT);
            return top;
        }
        if known && let Some(view) = ways(ui, end, view) { top = Some(Top::View(view)) }
        let words = write(ui.painter(), pos2(room.left(), 33.0), &format!("{} free", kinds::size(space.free)), bold(20.0), 230.0, TEXT);
        if known && self.spaces.len() < 5 {
            if icon_button(ui, pos2(words.right() + 21.0, 33.5), 28.0, Icon::Again, "Look again").clicked() { top = Some(Top::Again) }
        }
        top
    }

    /// The four tiles below the map. Which was pressed.
    pub(super) fn finds(&mut self, ui: &egui::Ui, room: Rect, letter: char) -> Option<View> {
        let sums = self.closer.sums.get(&letter).copied().unwrap_or_default();
        const GAP: f32 = 10.0;
        let wide = (room.width() - 3.0 * GAP) / 4.0;
        let mut pressed = None;
        for (at, view) in View::FINDS.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(room.left() + at as f32 * (wide + GAP), WINDOW.y - window::EDGE - STRIP), vec2(wide, STRIP));
            let (icon, colour, name) = view.look();
            let below = match view {
                View::Biggest => plural(sums.many, "file"),
                View::Twins => match (&self.closer.hunting, self.closer.twins.get(&letter)) {
                    (Some((which, progress, all)), _) if *which == letter => {
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                        format!("Comparing, {}%", progress.bytes.load(Ordering::Relaxed) * 100 / (*all).max(1))
                    }
                    (_, Some(groups)) if groups.is_empty() => "Nothing".into(),
                    (_, Some(groups)) => kinds::size(spare(groups)),
                    _ => "Press to look".into(),
                },
                View::Untouched => if sums.untouched > 0 { kinds::size(sums.untouched) } else { "Nothing".into() },
                _ => match sums.grew {
                    None => "From today on".into(),
                    Some(0) => "Nothing".into(),
                    Some(by) => signed(by),
                },
            };
            let answer = press(ui, rect, Id::unique(("find", at)), name);
            let lit = near(ui.ctx(), &answer);
            let there = enter(self.entering, 6 + at);
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            let rect = rect.translate(vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - there))));
            card(&painter, rect);
            glow(&painter, rect, 13.0, 14, lit);
            focused(&painter, rect, 13.0, &answer);
            badge(&painter, rect.left_center() + vec2(28.0, 0.0), icon, colour, 32.0 + 1.5 * lit);
            let left = rect.left_center() + vec2(52.0, 0.0);
            let short = match view { View::Biggest => "Biggest", View::Grew => "Grew", _ => name };
            write(&painter, left - vec2(0.0, 9.0), short, bold(13.5), wide - 58.0, TEXT);
            write(&painter, left + vec2(0.0, 9.5), &below, medium(12.0), wide - 58.0, QUIET);
            if answer.clicked() { pressed = Some(view) }
        }
        pressed
    }

    /// Goes to another way of looking at the drive.
    pub(super) fn see(&mut self, view: View) {
        let ctx = self.ctx.clone();
        let Some(panel) = &mut self.panel else { return };
        if panel.close.is_whole() { panel.before = panel.close }
        panel.close = view;
        let letter = panel.letter;
        panel.turn(&ctx);
        self.closer.picked.clear();
        self.closer.line = None;
        if view == View::Twins { self.hunt(letter) }
        // So that someone can start typing.
        if view == View::Biggest { ctx.memory_mut(|memory| memory.request_focus(Id::unique("sifting"))) }
        self.sound(Sound::Page);
    }

    /// Added up again, after a look or once something went.
    pub(super) fn add_up(&mut self, letter: char) {
        self.closer.renew();
        let Some(look) = self.looks.get(&letter) else { return };
        let since = self.now().saturating_sub(u64::from(self.prefs.untouched_days) * DAY);
        let now = self.now();
        let used = self.spaces.iter().find(|space| space.letter == letter).map_or(0, Space::used);
        let sums = Sums {
            many: look.drive.folders.iter().map(|folder| folder.files.len() as u64).sum(),
            untouched: sift::untouched(&look.drive, since).iter().map(|(at, file)| look.drive.folders[*at].files[*file].size).sum(),
            grew: grew::since(&look.days, 7, now).map(|day| used as i64 - day.used as i64),
        };
        self.closer.sums.insert(letter, sums);
    }

    // ------------------------------------------------------------ what's there twice

    /// Compares someone's own files, unless that's known or being done.
    pub(super) fn hunt(&mut self, letter: char) {
        if self.closer.twins.contains_key(&letter) || self.closer.hunting.as_ref().is_some_and(|(which, ..)| *which == letter) { return }
        let Some(look) = self.looks.get(&letter) else { return };
        self.closer.stop();
        let least = u64::from(self.prefs.twins_from) << 20;
        let drive = &look.drive;
        let mut sizes: HashMap<u64, usize> = HashMap::new();
        let files = drive.folders.iter().flat_map(|folder| &folder.files).filter(|file| file.long >= least);
        files.for_each(|file| *sizes.entry(file.long).or_default() += 1);
        let mut worth = vec![];
        for (at, folder) in drive.folders.iter().enumerate() {
            for (which, file) in folder.files.iter().enumerate() {
                if file.long >= least && sizes[&file.long] > 1 && sift::is_personal(drive, (at, which)) { worth.push((drive.path(at).join(&file.name), file.long)) }
            }
        }
        let groups = twins::worth(worth);
        let all = groups.iter().map(|(size, paths)| size * paths.len() as u64).sum();
        let progress = Arc::new(Progress::default());
        self.closer.hunting = Some((letter, progress.clone(), all));
        self.aside(move |machine| News::Twins(letter, machine.twins(groups, &progress), progress));
    }

    pub(super) fn found_twins(&mut self, letter: char, found: Option<Vec<(u64, Vec<PathBuf>)>>, progress: &Arc<Progress>) {
        // One that was stopped, or begun again since.
        if !self.closer.hunting.as_ref().is_some_and(|(_, now, _)| Arc::ptr_eq(now, progress)) { return }
        self.closer.hunting = None;
        let Some(found) = found else { return };
        self.closer.twins.insert(letter, found.into_iter().map(|(size, paths)| Group { size, paths }).collect());
        self.sound(Sound::Tick);
        motion::begin(&self.ctx, arrived());
    }

    /// Moves what's picked to the Recycle Bin. Of the same files, one after the other and only as long as another one of them stays.
    fn send(&mut self) {
        let Some(letter) = self.panel.as_ref().map(|panel| panel.letter) else { return };
        let twice = self.panel.as_ref().is_some_and(|panel| panel.close == View::Twins);
        if self.closer.going || self.closer.picked.is_empty() { return }
        let mut list: Vec<(PathBuf, u64, Option<PathBuf>)> = vec![];
        if twice {
            for group in self.closer.twins.get(&letter).into_iter().flatten() {
                let Some(stays) = group.paths.iter().find(|path| !self.closer.picked.contains_key(*path)) else { continue };
                list.extend(group.paths.iter().filter(|path| self.closer.picked.contains_key(*path)).map(|path| (path.clone(), group.size, Some(stays.clone()))));
            }
        } else {
            list.extend(self.closer.picked.iter().map(|(path, size)| (path.clone(), *size, None)));
        }
        // What each of them was when it was listed.
        let was = |path: &Path| {
            let drive = &self.looks.get(&letter)?.drive;
            let parts = parts_of(path, &drive.root);
            let (name, above) = parts.split_last()?;
            drive.folders[drive.find(above)?].files.iter().find(|file| file.name == *name).map(|file| (file.long, file.changed))
        };
        let seen: Vec<(PathBuf, u64, u64)> = list.iter().map(|(path, ..)| { let (long, changed) = was(path).unwrap_or_default(); (path.clone(), long, changed) }).collect();
        self.closer.going = true;
        self.aside(move |machine| {
            let ends = if twice {
                list.iter().map(|(path, _, stays)| stays.as_ref().map_or_else(|| machine.recycle(path), |stays| machine.recycle_twin(path, stays))).collect()
            } else {
                machine.recycle_seen(&seen)
            };
            News::Gone(letter, list.into_iter().zip(ends).map(|((path, size, _), end)| (path, size, end)).collect())
        });
    }

    pub(super) fn went(&mut self, letter: char, ends: Vec<(PathBuf, u64, Result<(), String>)>) {
        self.closer.going = false;
        let (many, mut size, mut bad) = (ends.len(), 0, None);
        let mut failed = 0;
        for (path, had, end) in ends {
            if let Err(why) = end { failed += 1; bad = Some(why); continue }
            size += had;
            self.closer.picked.remove(&path);
            self.closer.gone(letter, &path);
            if let Some(above) = path.parent() { self.closer.lists.remove(above); }
            if let Some(look) = self.looks.get_mut(&letter) {
                let parts = parts_of(&path, &look.drive.root);
                look.drive.gone(&parts, had);
                look.games.retain(|game| look.drive.folders[game.at].total() > 0);
            }
        }
        self.closer.line = None;
        // The tiles are in another order now, and what was asked about would be another one.
        if let Some(panel) = self.panel.as_mut().filter(|panel| panel.section == window::Section::Drives) { (panel.selected, panel.sure) = (None, false) }
        self.add_up(letter);
        if failed < many { self.look_later(letter) }
        match bad {
            Some(why) if failed == many => self.say_bad(why),
            Some(_) => self.say_bad(format!("{failed} of {many} stayed where they are")),
            None => { self.say(format!("{} in the Recycle Bin", kinds::size(size))); self.sound(Sound::Done) }
        }
        self.refresh(true);
    }

    /// What's picked, and the button that moves it. `words` are for when nothing is.
    fn footer(&mut self, ui: &egui::Ui, room: Rect, words: (&str, &str), more: Option<&str>) -> bool {
        let rect = Rect::from_min_size(pos2(room.left(), WINDOW.y - window::EDGE - STRIP), vec2(room.width(), STRIP));
        card(ui.painter(), rect);
        let (many, size) = (self.closer.picked.len() as u64, self.closer.picked.values().sum::<u64>());
        let going = self.closer.going;
        let (first, second) = match () {
            () if going => ("Moving".to_owned(), "This can take a moment".to_owned()),
            () if many > 0 => (format!("{} picked", kinds::size(counting(ui.ctx(), "to go", size))), format!("{}, to the Recycle Bin", plural(many, "file"))),
            () => (words.0.into(), words.1.into()),
        };
        let left = rect.left_center() + vec2(18.0, 0.0);
        write(ui.painter(), left - vec2(0.0, 9.5), &first, bold(14.5), 300.0, TEXT);
        write(ui.painter(), left + vec2(0.0, 10.0), &second, medium(12.5), 300.0, QUIET);
        let end = rect.right_center() - vec2(14.0, 0.0);
        if going {
            spinner(ui, end - vec2(14.0, 0.0), 22.0, TEXT);
        } else if many > 0 {
            let wide = button_width(ui, window::REMOVE, false);
            let what = held_for(self.closer.picked.iter().fold(0u64, |sum, one| sum.wrapping_add(held_for(one))));
            if hold(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("to bin"), window::REMOVE, Kind::Danger, what, true).0 { self.send() }
        } else if let Some(more) = more {
            let wide = button_width(ui, more, false);
            return button(ui, Rect::from_min_size(end - vec2(wide, 17.0), vec2(wide, 34.0)), Id::unique("pick more"), more, None, Kind::Quiet, true);
        }
        false
    }

    // ------------------------------------------------------------ pages

    pub(super) fn closer_page(&mut self, ui: &egui::Ui, room: Rect, view: View, letter: char) {
        match view {
            View::Folders => self.folders_page(ui, room, letter),
            View::Kinds => self.kinds_page(ui, room, letter),
            View::Biggest => self.biggest_page(ui, room, letter),
            View::Twins => self.twins_page(ui, room, letter),
            View::Untouched => self.untouched_page(ui, room, letter),
            View::Grew => self.grew_page(ui, room, letter),
            View::Map => {}
        }
    }

    /// The part of a list that can be seen: its rows from the first to the last, and where the first one is.
    fn window_of(&mut self, ui: &egui::Ui, list: Rect, many: usize, high: f32) -> (std::ops::Range<usize>, f32) {
        let Some(panel) = &mut self.panel else { return (0..0, 0.0) };
        let all = many as f32 * high + 10.0;
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, high);
        scroll_bar(ui.painter(), list.translate(vec2(12.0, 0.0)), all, at);
        let first = ((at - 5.0) / high).floor().max(0.0) as usize;
        let last = (((at + list.height()) / high).ceil() as usize + 1).min(many);
        (first.min(last)..last, list.top() + 5.0 - at + first as f32 * high)
    }

    fn biggest_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        let field = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width() - 206.0, 36.0));
        type_in(ui, field, Id::unique("sifting"), &mut self.closer.typed, "Name, or .mkv, or over 2 GB");
        let orders = [(Order::Size, "Size"), (Order::Oldest, "Oldest"), (Order::Name, "Name")];
        let on = orders.iter().position(|(order, _)| *order == self.closer.order).unwrap_or(0);
        if let Some(at) = segments(ui, pos2(room.right(), field.center().y), "order", &orders.map(|(_, name)| name), on).filter(|at| *at != on) {
            self.closer.order = orders[at].0;
            self.sound(Sound::Tick);
        }
        let mut left = room.left();
        for (at, (only, word)) in Only::ALL.into_iter().enumerate() {
            let wide = layout(ui.painter(), word, bold(12.5), 200.0, TEXT).size().x.ceil() + 26.0;
            let rect = Rect::from_min_size(pos2(left, field.bottom() + 10.0), vec2(wide, 30.0));
            left += wide + 7.0;
            let answer = press(ui, rect, Id::unique(("only", at)), word);
            let there = motion::turn(ui.ctx(), answer.id.with("on"), self.closer.only == only, motion::QUICK);
            ui.painter().rect_filled(rect, round(15.0), CARD.lerp_to_gamma(BLUE, there));
            glow(ui.painter(), rect, 15.0, 18, near(ui.ctx(), &answer));
            focused(ui.painter(), rect, 15.0, &answer);
            write_mid(ui.painter(), rect.center(), word, bold(12.5), wide, QUIET.lerp_to_gamma(TEXT, there));
            if answer.clicked() && self.closer.only != only {
                self.closer.only = only;
                self.sound(Sound::Tick);
            }
        }
        let now = (self.closer.typed.clone(), self.closer.only, self.closer.order);
        if !self.closer.rows.as_ref().is_some_and(|(typed, only, order, _)| (typed, *only, *order) == (&now.0, now.1, now.2)) {
            let found = self.looks.get(&letter).map(|look| sift::files(&look.drive, &Wish::of(&now.0, self.now()), |kind, file| now.1.fits(kind, file), now.2)).unwrap_or_default();
            // Another list starts at its top. The same one after something went stays where it is.
            if self.closer.rows.is_some() && let Some(panel) = &mut self.panel {
                panel.scroll = 0.0;
                motion::jump(ui.ctx(), rolled(), 0.0);
            }
            self.closer.rows = Some((now.0, now.1, now.2, found));
        }
        let (.., rows) = self.closer.rows.take().expect("just made");
        self.file_list(ui, room, field.bottom() + 50.0, letter, &rows, "Nothing like that over 1 MB");
        let all = rows.iter().filter_map(|(at, file)| Some(self.looks.get(&letter)?.drive.folders[*at].files[*file].size)).sum::<u64>();
        self.closer.rows.get_or_insert((self.closer.typed.clone(), self.closer.only, self.closer.order, rows));
        let many = self.closer.rows.as_ref().map_or(0, |(.., rows)| rows.len()) as u64;
        self.footer(ui, room, (&plural(many, "file"), &format!("{} together", kinds::size(all))), None);
    }

    /// Files with a tick each, as far as they may go.
    fn file_list(&mut self, ui: &egui::Ui, room: Rect, top: f32, letter: char, rows: &[Spot], none: &str) {
        let list = Rect::from_min_max(pos2(room.left(), top), pos2(room.right(), WINDOW.y - window::EDGE - STRIP - 12.0));
        card(ui.painter(), list);
        if rows.is_empty() {
            write_mid(ui.painter(), list.center(), none, bold(15.0), 400.0, QUIET);
            return;
        }
        let (seen, mut y) = self.window_of(ui, list, rows.len(), TALL);
        let inside = part(ui, list);
        let ui = &inside;
        let loose = self.spaces.iter().any(|space| space.letter == letter && space.loose);
        let mut show = None;
        for (nth, &(at, which)) in rows[seen.clone()].iter().enumerate() {
            let there = enter(self.entering, nth);
            let rect = Rect::from_min_size(pos2(list.left() + 5.0, y + 8.0 * (1.0 - there)), vec2(list.width() - 10.0, TALL));
            y += TALL;
            let Some(look) = self.looks.get(&letter) else { return };
            let Some(file) = look.drive.folders.get(at).and_then(|folder| folder.files.get(which)) else { continue };
            let path = look.drive.path(at).join(&file.name);
            let may = !loose && sift::is_own(&look.drive, (at, which));
            let id = Id::unique(("file", &path));
            let answer = press(ui, rect.shrink2(vec2(0.0, 1.0)), id, &file.name);
            let lit = near(ui.ctx(), &answer);
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            glow(&painter, rect.shrink2(vec2(0.0, 1.0)), 10.0, 14, lit);
            focused(&painter, rect.shrink2(vec2(0.0, 1.0)), 10.0, &answer);
            let (icon, colour) = file_look(&file.name, sift::kind(&look.drive, (at, which)));
            badge(&painter, rect.left_center() + vec2(27.0, 0.0), icon, colour, 32.0);
            let left = rect.left_center() + vec2(54.0, 0.0);
            let wide = rect.width() - 212.0;
            write(&painter, left - vec2(0.0, 8.5), &file.name, bold(13.5), wide, TEXT);
            write(&painter, left + vec2(0.0, 9.0), &format!("{}, changed {}", place(&look.drive.parts(at)), ago(file.changed, self.now())), medium(12.0), wide, QUIET);
            let end = rect.right_center() - vec2(14.0, 0.0);
            if may { tick(ui.ctx(), &painter, end - vec2(10.0, 0.0), 21.0, id, self.closer.picked.contains_key(&path)) } else { draw(&painter, end - vec2(10.0, 0.0), Icon::Shield, 16.0, 1.5, white(60)) }
            write_to(&painter, end - vec2(34.0, 0.0), &kinds::size(file.size), medium(13.0), 80.0, QUIET.lerp_to_gamma(TEXT, 0.35));
            let size = file.size;
            // It comes with the pointer, and is asked about after the row, so that it's the one that's pressed.
            if ui.rect_contains_pointer(rect.shrink2(vec2(0.0, 1.0))) && icon_button(ui, end - vec2(124.0, 0.0), 30.0, Icon::Folder, "Show in its folder").clicked() {
                show = Some(path);
                continue;
            }
            if answer.clicked() && !self.closer.going {
                if !may {
                    self.say(if loose { "There’s no Recycle Bin on this drive" } else { "Windows or an app needs that one" });
                } else {
                    if self.closer.picked.remove(&path).is_none() { self.closer.picked.insert(path, size); }
                    if let Some(panel) = &mut self.panel { panel.sure = false }
                    self.sound(Sound::Tick);
                }
            }
        }
        if let Some(path) = show { self.machine.show(&path) }
    }

    fn untouched_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        let days = self.prefs.untouched_days;
        let choices = [(180, "6 months"), (365, "1 year"), (730, "2 years"), (1825, "5 years")];
        let on = choices.iter().position(|(many, _)| *many == days).unwrap_or(usize::MAX);
        write(ui.painter(), pos2(room.left() + 2.0, TOP + 15.0), "Things of yours that didn’t change for", medium(14.0), 300.0, QUIET);
        if let Some(at) = segments(ui, pos2(room.right(), TOP + 15.0), "untouched", &choices.map(|(_, name)| name), on).filter(|at| *at != on) {
            self.prefs.untouched_days = choices[at].0;
            self.keep_prefs();
            self.sound(Sound::Tick);
            self.closer.picked.clear();
            self.add_up(letter);
            if let Some(panel) = &mut self.panel { panel.scroll = 0.0 }
        }
        if self.closer.untouched.is_none() {
            let since = self.now().saturating_sub(u64::from(self.prefs.untouched_days) * DAY);
            self.closer.untouched = Some(self.looks.get(&letter).map(|look| sift::untouched(&look.drive, since)).unwrap_or_default());
        }
        let rows = self.closer.untouched.take().unwrap_or_default();
        self.file_list(ui, room, TOP + 42.0, letter, &rows, "Everything was changed since");
        let size = self.closer.sums.get(&letter).map_or(0, |sums| sums.untouched);
        let words = (plural(rows.len() as u64, "file"), format!("{} together", kinds::size(size)));
        self.closer.untouched.get_or_insert(rows);
        self.footer(ui, room, (&words.0, &words.1), None);
    }

    fn twins_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        self.hunt(letter);
        let ctx = ui.ctx().clone();
        if let Some((_, progress, all)) = &self.closer.hunting {
            let part = progress.bytes.load(Ordering::Relaxed) as f32 / (*all).max(1) as f32;
            let part = motion::drift(&ctx, Id::unique("comparing"), part.min(1.0), 0.25);
            let middle = pos2(room.center().x, 300.0);
            gauge(ui.painter(), middle, 82.0, 15.0, part, PINK);
            write_mid(ui.painter(), middle - vec2(0.0, 8.0), &format!("{:.0}%", part * 100.0), bold(24.0), 130.0, TEXT);
            write_mid(ui.painter(), middle + vec2(0.0, 17.0), "Comparing", medium(13.0), 130.0, QUIET);
            ctx.request_repaint_after(Duration::from_millis(60));
            return;
        }
        let groups = self.closer.twins.remove(&letter).unwrap_or_default();
        if groups.is_empty() {
            let middle = pos2(room.center().x, 270.0);
            badge(ui.painter(), middle, Icon::Twins, PINK, 64.0);
            write_mid(ui.painter(), middle + vec2(0.0, 56.0), "Nothing’s saved twice", bold(17.0), 400.0, TEXT);
            write_mid(ui.painter(), middle + vec2(0.0, 80.0), &format!("Videos, photos, music, documents and zips over {} MB", self.prefs.twins_from), medium(13.0), 400.0, QUIET);
            self.closer.twins.insert(letter, groups);
            return;
        }
        const HEAD: f32 = 52.0;
        const EACH: f32 = 34.0;
        const GAP: f32 = 12.0;
        let list = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.right(), WINDOW.y - window::EDGE - STRIP - 12.0));
        let high = |group: &Group| HEAD + group.paths.len() as f32 * EACH + 8.0;
        let all = groups.iter().map(|group| high(group) + GAP).sum::<f32>() - GAP;
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, 48.0);
        scroll_bar(ui.painter(), list.translate(vec2(12.0, 0.0)), all, at);
        let inside = part(ui, list);
        let root = self.looks.get(&letter).map(|look| look.drive.root.clone()).unwrap_or_default();
        let since = motion::run(&ctx, arrived(), 0.6).or(self.entering);
        let (mut top, mut nth, mut show, mut toggled) = (list.top() - at, 0, None, None);
        for group in &groups {
            let rect = Rect::from_min_size(pos2(list.left(), top), vec2(list.width(), high(group)));
            top = rect.bottom() + GAP;
            if !rect.intersects(list) { continue }
            let there = enter(since, nth * 2);
            nth += 1;
            let rect = rect.translate(vec2(0.0, motion::near(&ctx, 14.0 * (1.0 - there))));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            card(&painter, rect);
            let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let first = name(&group.paths[twins::best(&group.paths)]);
            let (icon, colour) = file_look(&first, kinds::of_file(&first));
            badge(&painter, rect.min + vec2(32.0, 28.0), icon, colour, 32.0);
            write(&painter, rect.min + vec2(60.0, 28.0), &first, bold(14.0), rect.width() - 220.0, TEXT);
            write_to(&painter, pos2(rect.right() - 16.0, rect.top() + 28.0), &format!("{} x {}", group.paths.len(), kinds::size(group.size)), medium(13.0), 130.0, QUIET);
            let left = group.paths.iter().filter(|path| !self.closer.picked.contains_key(*path)).count();
            let places: Vec<Vec<String>> = group.paths.iter().map(|path| {
                let mut parts = parts_of(path, &root);
                parts.pop();
                // Everyone's own things are in there.
                if parts.len() > 2 && parts[0].eq_ignore_ascii_case("users") { parts.drain(..2); }
                parts
            }).collect();
            let places = twins::told_apart(&places);
            for (row, path) in group.paths.iter().enumerate() {
                let line = Rect::from_min_size(pos2(rect.left() + 48.0, rect.top() + HEAD + row as f32 * EACH), vec2(rect.width() - 54.0, EACH));
                let id = Id::unique(("twin", path));
                let answer = press(&inside, line, id, &path.to_string_lossy());
                glow(&painter, line, 9.0, 14, near(&ctx, &answer));
                focused(&painter, line, 9.0, &answer);
                let own = name(path);
                let place = if places[row].is_empty() { "Right on the drive" } else { &places[row] };
                let words = if own == first { place.to_owned() } else { format!("{place}, as {own}") };
                write(&painter, line.left_center() + vec2(12.0, 0.0), &words, medium(13.0), line.width() - 160.0, QUIET.lerp_to_gamma(TEXT, 0.25));
                let picked = self.closer.picked.contains_key(path);
                let end = line.right_center() - vec2(20.0, 0.0);
                // Once all the others go, this one can't.
                let stays = motion::turn(&ctx, id.with("stays"), !picked && left == 1, motion::QUICK);
                let mut faint = painter.clone();
                faint.multiply_opacity(1.0 - stays);
                tick(&ctx, &faint, end, 20.0, id, picked);
                if stays > 0.0 {
                    draw(&painter, end, Icon::Shield, 17.0 * (0.7 + 0.3 * stays), 1.6, GREEN.gamma_multiply(stays));
                    write_to(&painter, end - vec2(18.0, 0.0), "Stays", medium(13.0), 60.0, GREEN.gamma_multiply(stays));
                }
                if inside.rect_contains_pointer(line.shrink2(vec2(0.0, 0.5))) && icon_button(&inside, end - vec2(74.0, 0.0), 28.0, Icon::Folder, "Show in its folder").clicked() { show = Some(path.clone()) }
                else if answer.clicked() { toggled = Some((path.clone(), group.size, picked, left)) }
            }
        }
        let can = kinds::size(spare(&groups));
        // There can be thousands, so they're only gathered when they're asked for.
        let some = groups.iter().any(|group| !twins::extra(&group.paths).is_empty());
        self.closer.twins.insert(letter, groups);
        if let Some(path) = show { self.machine.show(&path) }
        if let Some((path, size, picked, left)) = toggled.filter(|_| !self.closer.going) {
            if picked {
                self.closer.picked.remove(&path);
            } else if left > 1 {
                self.closer.picked.insert(path, size);
            } else {
                self.say("One of them has to stay");
            }
            if let Some(panel) = &mut self.panel { panel.sure = false }
            self.sound(Sound::Tick);
        }
        if self.footer(ui, room, (&format!("{can} is there twice"), "One of each always stays"), some.then_some("Pick the sure ones")) {
            for group in self.closer.twins.get(&letter).into_iter().flatten() {
                self.closer.picked.extend(twins::extra(&group.paths).into_iter().map(|at| (group.paths[at].clone(), group.size)));
            }
            self.sound(Sound::Tick);
        }
    }

    // ------------------------------------------------------------ every folder

    /// Asks what's in a folder, unless that's known.
    fn open_folder(&mut self, path: &Path, at: Option<usize>, letter: char) {
        if self.closer.lists.contains_key(path) { return }
        self.closer.lists.insert(path.to_owned(), None);
        let known = at.and_then(|at| Some(&self.looks.get(&letter)?.drive).map(|drive| drive.folders[at].inside.iter().map(|&i| drive.folders[i].name.clone()).collect())).unwrap_or_default();
        let path = path.to_owned();
        self.aside(move |machine| { let list = machine.list(&path, &known); News::Listed(path, list) });
    }

    pub(super) fn listed(&mut self, path: PathBuf, list: Vec<Entry>) {
        // Only if someone still waits for it.
        if let Some(there @ None) = self.closer.lists.get_mut(&path) { *there = Some(list); self.closer.lines = None }
    }

    fn lines(&mut self, letter: char) -> Vec<Line> {
        let mut ask = vec![];
        let Some(look) = self.looks.get(&letter) else { return vec![] };
        let drive = &look.drive;
        let mut lines = vec![];
        // A folder can be in the list twice, under what it holds and among everything: what it's under tells them apart.
        let key = |above: &Line, path: &Path| format!("{} {}", above.key, path.display());
        let folder = |above: &Line, at: usize, name: String, size: u64, kind: Sort, beside: String, game: bool| {
            let path = drive.path(at);
            Line { deep: above.deep + 1, key: key(above, &path), name, beside, size, kind, what: What::Folder(path, Some(at), game) }
        };
        let mut kinds_now: Vec<Sort> = kinds::ALL.into_iter().filter(|kind| drive.folders[0].sizes[*kind as usize] >= 1 << 20).collect();
        kinds_now.sort_by_key(|kind| std::cmp::Reverse(drive.folders[0].sizes[*kind as usize]));
        // What's still to be put in the list, the next one last.
        let mut left: Vec<Line> = kinds_now.into_iter().map(|kind| Line { deep: 0, key: format!("kind {}", kind.name()), name: kind.name().into(), beside: String::new(), size: drive.folders[0].sizes[kind as usize], kind, what: What::Kind(kind) }).collect();
        left.push(Line { deep: 0, key: "drive".into(), name: "Everything, by folder".into(), beside: String::new(), size: drive.folders[0].total(), kind: Sort::Other, what: What::Drive });
        left.reverse();
        while let Some(line) = left.pop() {
            let deep = line.deep + 1;
            if self.closer.open.contains(&line.key) {
                let mut below = vec![];
                let mut within = |path: &Path, at: Option<usize>, below: &mut Vec<Line>| {
                    let Some(list) = self.closer.lists.get(path).and_then(Option::as_ref) else {
                        ask.push((path.to_owned(), at));
                        below.push(Line { deep, key: format!("wait {}", line.key), name: "Looking".into(), beside: String::new(), size: 0, kind: line.kind, what: What::Waiting });
                        return;
                    };
                    let parts = parts_of(path, &drive.root);
                    let known: HashMap<&str, usize> = at.map(|at| drive.folders[at].inside.iter().map(|&i| (drive.folders[i].name.as_str(), i)).collect()).unwrap_or_default();
                    for entry in list {
                        let own = path.join(&entry.name);
                        let at = known.get(entry.name.as_str()).copied();
                        let mut names = parts.clone();
                        names.push(entry.name.clone());
                        let place = kinds::of_folder(if entry.folder { &names } else { &parts });
                        let kind = place.unwrap_or_else(|| match at {
                            // What there's most of in it.
                            Some(at) => kinds::ALL.into_iter().max_by_key(|kind| drive.folders[at].sizes[*kind as usize]).unwrap_or(Sort::Other),
                            None => kinds::of_file(&entry.name),
                        });
                        let size = at.map_or(entry.room, |at| drive.folders[at].total());
                        below.push(Line { deep, key: key(&line, &own), name: entry.name.clone(), beside: String::new(), size, kind, what: if entry.folder { What::Folder(own, at, false) } else { What::File(own) } });
                    }
                    below.sort_by_key(|line| std::cmp::Reverse(line.size));
                };
                match &line.what {
                    What::Kind(kind) => {
                        let (places, rest) = tiles::places(drive, *kind);
                        for at in places {
                            let game = look.games.iter().find(|game| game.at == at);
                            let mut above = drive.parts(at);
                            above.pop();
                            let name = game.map_or_else(|| drive.folders[at].name.clone(), |game| game.name.clone());
                            below.push(folder(&line, at, name, drive.folders[at].total(), *kind, if game.is_some() || above.is_empty() { String::new() } else { place(&above) }, game.is_some()));
                        }
                        if rest >= 10 << 20 { below.push(Line { deep, key: format!("rest {}", kind.name()), name: "Here and there".into(), beside: String::new(), size: rest, kind: *kind, what: What::Rest }) }
                    }
                    What::Drive => within(&drive.root, Some(0), &mut below),
                    What::Folder(path, at, _) => within(path, *at, &mut below),
                    _ => {}
                }
                left.extend(below.into_iter().rev());
            }
            lines.push(line);
        }
        for (path, at) in ask { self.open_folder(&path, at, letter) }
        lines
    }

    fn folders_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        let ctx = ui.ctx().clone();
        let list = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.right(), WINDOW.y - window::EDGE - STRIP - 12.0));
        card(ui.painter(), list);
        let lines = match self.closer.lines.take() { Some(lines) => lines, None => self.lines(letter) };
        let most = lines.iter().filter(|line| line.deep == 0 && line.what != What::Drive).map(|line| line.size).max().unwrap_or(1).max(1);
        let (seen, mut y) = self.window_of(ui, list, lines.len(), ROW);
        let inside = part(ui, list);
        let mut pressed = None;
        for (nth, line) in lines[seen].iter().enumerate() {
            let there = enter(self.entering, nth);
            let rect = Rect::from_min_size(pos2(list.left() + 5.0, y + 8.0 * (1.0 - there)), vec2(list.width() - 10.0, ROW));
            y += ROW;
            let id = Id::unique(("line", &line.key));
            // What was just opened comes in on its own.
            let fresh = motion::follow(&ctx, id.with("there"), 1.0, motion::QUICK);
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there * fresh);
            let left = rect.left() + 14.0 + (line.deep.min(9)) as f32 * 22.0;
            if line.what == What::Waiting {
                spinner(&inside, pos2(left + 36.0, rect.center().y), 16.0, QUIET);
                continue;
            }
            let bar = rect.shrink2(vec2(0.0, 1.0));
            let answer = press(&inside, bar, id, &line.name);
            let on = motion::turn(&ctx, id.with("on"), self.closer.line.as_ref() == Some(&line.key), motion::QUICK);
            glow(&painter, bar, 9.0, 26, on.max(0.5 * near(&ctx, &answer)));
            focused(&painter, bar, 9.0, &answer);
            let opens = matches!(line.what, What::Drive | What::Kind(_) | What::Folder(..));
            if opens {
                let open = motion::turn(&ctx, id.with("open"), self.closer.open.contains(&line.key), motion::QUICK);
                let mut one = painter.clone();
                one.multiply_opacity(1.0 - open);
                draw(&one, pos2(left, rect.center().y), Icon::Right, 12.0, 1.7, QUIET);
                let mut other = painter.clone();
                other.multiply_opacity(open);
                draw(&other, pos2(left, rect.center().y), Icon::Expand, 12.0, 1.7, TEXT);
            }
            let picture = Rect::from_center_size(pos2(left + 26.0, rect.center().y), Vec2::splat(25.0));
            let art = match &line.what {
                What::Folder(_, Some(at), true) => self.looks.get(&letter).and_then(|look| look.games.iter().find(|game| game.at == *at)).and_then(|game| game.texture.as_ref()),
                _ => None,
            };
            let (icon, colour) = match line.what {
                What::Drive => (Icon::Drive, VIOLET),
                What::Kind(kind) => sort_look(kind),
                What::Folder(_, _, true) => (Icon::Game, VIOLET),
                What::Folder(..) => (Icon::Folder, ORANGE),
                What::Rest => (Icon::Files, GREY),
                _ => file_look(&line.name, line.kind),
            };
            match art { Some(art) => game_cover(&painter, picture, picture.size(), round(7.0), art, 1.0, 0.0), None => badge(&painter, picture.center(), icon, colour, 25.0) }
            const METER: f32 = 150.0;
            let end = rect.right() - 14.0;
            let from = picture.right() + 11.0;
            let words = write(&painter, pos2(from, rect.center().y), &line.name, if line.deep == 0 { bold(13.5) } else { medium(13.5) }, end - 82.0 - METER - from - 14.0, TEXT);
            if !line.beside.is_empty() { write(&painter, pos2(words.right() + 9.0, rect.center().y + 0.5), &line.beside, medium(12.0), (end - 82.0 - METER - words.right() - 24.0).max(1.0), QUIET) ; }
            let (_, ink) = if line.what == What::Drive { (Icon::Drive, VIOLET) } else { sort_look(line.kind) };
            meter(&painter, pos2(end - 78.0 - METER, rect.center().y), METER, line.size as f32 / most as f32 * there, ink);
            write_to(&painter, pos2(end, rect.center().y), &kinds::size(line.size), medium(13.0), 74.0, QUIET.lerp_to_gamma(TEXT, 0.35));
            if answer.clicked() { pressed = Some((line.key.clone(), opens, rect.bottom() > list.bottom() - 2.0 * ROW)) }
        }
        let chosen = self.closer.line.as_ref().and_then(|key| lines.iter().find(|line| line.key == *key)).cloned();
        self.closer.lines.get_or_insert(lines);
        if let Some((key, opens, low)) = pressed {
            if opens {
                if !self.closer.open.remove(&key) {
                    self.closer.open.insert(key.clone());
                    // Nobody would see what's below the edge.
                    if low && let Some(panel) = &mut self.panel { panel.scroll += 3.0 * ROW }
                }
                self.closer.lines = None;
            }
            self.closer.line = Some(key);
            if let Some(panel) = &mut self.panel { panel.sure = false }
            self.sound(Sound::Tick);
        }
        match chosen.and_then(|line| match &line.what { What::Folder(path, ..) | What::File(path) => Some((path.clone(), line)), _ => None }) {
            Some((path, line)) => self.line_strip(ui, room, letter, &line, path),
            None => if let Some(view) = self.finds(ui, room, letter) { self.see(view) },
        }
    }

    /// Whether this may go from the list, and how.
    fn line_removal(&self, letter: char, line: &Line, path: &Path) -> Option<Removal> {
        let look = self.looks.get(&letter)?;
        if self.spaces.iter().any(|space| space.letter == letter && space.loose) { return None }
        if let What::Folder(_, Some(at), true) = &line.what {
            return Some(Removal::Uninstall(look.games.iter().find(|game| game.at == *at)?.game.as_ref().map(|game| game.app)));
        }
        let parts = parts_of(path, &look.drive.root);
        if parts.is_empty() || !tiles::may_remove(&parts) { return None }
        if let What::Folder(_, Some(at), _) = &line.what {
            let sizes = &look.drive.folders[*at].sizes;
            if [Sort::Games, Sort::Apps, Sort::Windows].iter().any(|kind| sizes[*kind as usize] > 0) || look.drive.has_copies(*at) { return None }
        }
        Some(Removal::Bin(path.to_owned(), Taken { letter, at: 0, file: None }))
    }

    fn line_strip(&mut self, ui: &egui::Ui, room: Rect, letter: char, line: &Line, path: PathBuf) {
        let rect = Rect::from_min_size(pos2(room.left(), WINDOW.y - window::EDGE - STRIP), vec2(room.width(), STRIP));
        card(ui.painter(), rect);
        let removal = self.line_removal(letter, line, &path);
        let root = self.looks.get(&letter).map(|look| look.drive.root.clone()).unwrap_or_default();
        let mut parts = parts_of(&path, &root);
        parts.pop();
        let left = rect.left_center() + vec2(18.0, 0.0);
        let end = rect.right_center() - vec2(14.0, 0.0);
        let words = |first: &str, second: &str| {
            write(ui.painter(), left - vec2(0.0, 9.5), first, bold(14.5), 330.0, TEXT);
            write(ui.painter(), left + vec2(0.0, 10.0), second, medium(12.5), 330.0, QUIET);
        };
        if self.closer.going {
            words("Moving", "This can take a moment");
            return spinner(ui, end - vec2(14.0, 0.0), 22.0, TEXT);
        }
        let mut x = end.x;
        let mut spot = |words: &str| { let wide = button_width(ui, words, false); x -= wide; let rect = Rect::from_min_size(pos2(x, end.y - 17.0), vec2(wide, 34.0)); x -= 8.0; rect };
        let (mut done, mut says) = (false, None);
        if let Some(removal) = &removal {
            let near;
            (done, near) = hold(ui, spot(window::REMOVE), Id::unique("remove"), window::REMOVE, Kind::Danger, held_for(removal), true);
            says = near.then(|| removal.says().to_owned());
        }
        if button(ui, spot("Show"), Id::unique("show"), "Show", None, Kind::Quiet, true) { self.machine.show(&path) }
        words(&line.name, &says.unwrap_or_else(|| format!("{}, {}", kinds::size(line.size), place(&parts))));
        match removal.filter(|_| done) {
            Some(Removal::Uninstall(app)) => self.machine.uninstall(app),
            Some(Removal::Bin(path, _)) => {
                self.closer.going = true;
                let size = line.size;
                self.aside(move |machine| { let end = machine.recycle(&path); News::Gone(letter, vec![(path, size, end)]) });
            }
            None => {}
        }
    }

    // ------------------------------------------------------------ kinds of files

    fn kinds_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        let ctx = ui.ctx().clone();
        let Some(look) = self.looks.get(&letter) else { return };
        let sizes = look.drive.folders[0].sizes;
        let all = sizes.iter().sum::<u64>().max(1);
        let top = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width(), 116.0));
        card(ui.painter(), top);
        // The ring draws itself when the page comes in.
        let drawn = self.entering.map_or(1.0, |gone| motion::ease(gone / 0.45));
        let (middle, mut from) = (top.left_center() + vec2(68.0, 0.0), 0.0f32);
        const GAP: f32 = 0.012;
        for kind in kinds::ALL {
            let part = sizes[kind as usize] as f32 / all as f32;
            if part > GAP {
                // Drawn as a band of its own, as thick lines would have round ends that touch.
                let (a, b) = ((from + GAP / 2.0) * drawn, (from + part - GAP / 2.0) * drawn);
                band(ui.painter(), middle, 32.0, 45.0, a, b, sort_look(kind).1);
            }
            from += part;
        }
        write_mid(ui.painter(), middle, &kinds::size((all as f64 * f64::from(drawn)) as u64), bold(12.0), 60.0, TEXT);
        for (at, kind) in kinds::ALL.into_iter().enumerate() {
            let spot = pos2(top.left() + 158.0 + (at % 3) as f32 * 160.0, top.top() + 38.0 + (at / 3) as f32 * 42.0);
            ui.painter().circle_filled(spot, 4.5, sort_look(kind).1);
            write(ui.painter(), spot + vec2(14.0, -7.0), kind.name(), bold(13.0), 120.0, TEXT);
            write(ui.painter(), spot + vec2(14.0, 9.0), &kinds::size(sizes[kind as usize]), medium(12.0), 120.0, QUIET);
        }
        let mut rows: Vec<(String, tidy::scan::Sum)> = look.drive.endings.iter().filter(|(_, sum)| sum.size >= 1 << 20).map(|(ending, sum)| (ending.clone(), *sum)).collect();
        rows.sort_by(|a, b| b.1.size.cmp(&a.1.size).then_with(|| a.0.cmp(&b.0)));
        let list = Rect::from_min_max(pos2(room.left(), top.bottom() + 12.0), pos2(room.right(), WINDOW.y - window::EDGE - STRIP - 12.0));
        card(ui.painter(), list);
        let most = rows.first().map_or(1, |(_, sum)| sum.size.max(1));
        let (seen, mut y) = self.window_of(ui, list, rows.len(), ROW);
        let inside = part(ui, list);
        let mut pressed = None;
        for (nth, (ending, sum)) in rows[seen].iter().enumerate() {
            let there = enter(self.entering, nth + 2);
            let rect = Rect::from_min_size(pos2(list.left() + 5.0, y + 8.0 * (1.0 - there)), vec2(list.width() - 10.0, ROW));
            y += ROW;
            let (name, colour) = ending_look(ending);
            let bar = rect.shrink2(vec2(0.0, 1.0));
            let answer = press(&inside, bar, Id::unique(("ending", ending)), &format!("{name} {ending}"));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            glow(&painter, bar, 9.0, 16, near(&ctx, &answer));
            focused(&painter, bar, 9.0, &answer);
            let tag = Rect::from_min_size(rect.left_center() + vec2(10.0, -12.0), vec2(56.0, 24.0));
            painter.rect_filled(tag, round(7.0), colour);
            write_mid(&painter, tag.center(), &if ending.is_empty() { "–".into() } else { format!(".{ending}") }, bold(11.5), 52.0, Color32::WHITE);
            write(&painter, rect.left_center() + vec2(79.0, 0.0), name, medium(13.5), 150.0, TEXT);
            let end = rect.right() - 14.0;
            write_to(&painter, pos2(end - 240.0, rect.center().y), &plural(sum.many, "file"), medium(12.5), 130.0, QUIET);
            meter(&painter, pos2(end - 228.0, rect.center().y), 150.0, sum.size as f32 / most as f32 * there, colour);
            write_to(&painter, pos2(end, rect.center().y), &kinds::size(sum.size), medium(13.0), 70.0, QUIET.lerp_to_gamma(TEXT, 0.35));
            if answer.clicked() && !ending.is_empty() { pressed = Some(format!(".{ending}")) }
        }
        if let Some(typed) = pressed {
            (self.closer.typed, self.closer.only, self.closer.order) = (typed, Only::All, Order::Size);
            self.see(View::Biggest);
        } else if let Some(view) = self.finds(ui, room, letter) {
            self.see(view);
        }
    }

    // ------------------------------------------------------------ what grew

    fn grew_page(&mut self, ui: &egui::Ui, room: Rect, letter: char) {
        let ctx = ui.ctx().clone();
        let now = self.now();
        let Some(space) = self.spaces.iter().find(|space| space.letter == letter) else { return };
        let (used, loose) = (space.used(), space.loose);
        let mut end = room.right() - 32.0;
        if self.spaces.len() > 1 {
            let names: Vec<String> = self.spaces.iter().map(|space| format!("{}:", space.letter)).collect();
            end -= segments_width(ui, &names.iter().map(String::as_str).collect::<Vec<_>>()) + 10.0;
        }
        let Some(look) = self.looks.get(&letter) else { return };
        let Some(then) = grew::since(&look.days, if self.closer.month { 30 } else { 7 }, now).cloned() else {
            let middle = pos2(room.center().x, 260.0);
            badge(ui.painter(), middle, Icon::Grew, CORAL, 64.0);
            write_mid(ui.painter(), middle + vec2(0.0, 56.0), if loose { "Not for USB drives" } else { "Tidy remembers from today on" }, bold(17.0), 400.0, TEXT);
            write_mid(ui.painter(), middle + vec2(0.0, 80.0), if loose { "They come and go" } else { "Look again tomorrow to see what’s new" }, medium(13.0), 400.0, QUIET);
            return;
        };
        if let Some(at) = segments(ui, pos2(end, 33.0), "since", &["Week", "Month"], usize::from(self.closer.month)) && (at == 1) != self.closer.month {
            self.closer.month = at == 1;
            self.sound(Sound::Tick);
            motion::begin(&ctx, arrived());
        }
        let since = motion::run(&ctx, arrived(), 0.6).or(self.entering);
        let top = Rect::from_min_size(pos2(room.left(), TOP), vec2(room.width(), 178.0));
        card(ui.painter(), top);
        let by = used as i64 - then.used as i64;
        let words = if by.unsigned_abs() < 100 << 20 { "About the same".into() } else { format!("{} {}", kinds::size(by.unsigned_abs()), if by > 0 { "more" } else { "less" }) };
        write(ui.painter(), top.min + vec2(18.0, 28.0), &words, bold(20.0), 300.0, TEXT);
        let long = (now - then.at + 12 * 3600) / DAY;
        let than = match long { 0 => "than earlier today".into(), 1 => "than yesterday".into(), 7 => "than a week ago".into(), 28..=32 => "than a month ago".into(), many => format!("than {} ago", plural(many, "day")) };
        write_to(ui.painter(), pos2(top.right() - 18.0, top.top() + 29.0), &than, medium(13.0), 200.0, QUIET);
        // How full it was, from then until now.
        let mut points: Vec<(u64, u64)> = look.days.iter().filter(|day| (then.at..=now).contains(&day.at)).map(|day| (day.at, day.used)).collect();
        points.push((now, used));
        let graph = Rect::from_min_max(top.min + vec2(18.0, 54.0), top.max - vec2(18.0, 34.0));
        let (low, high) = points.iter().fold((u64::MAX, 0), |(low, high), (_, used)| (low.min(*used), high.max(*used)));
        let spread = (high - low).max(1 << 30) as f32;
        let spot = |(at, used): (u64, u64)| pos2(egui::lerp(graph.x_range(), (at - then.at) as f32 / (now - then.at).max(1) as f32), graph.bottom() - 14.0 - (used - low) as f32 / spread * (graph.height() - 20.0));
        let spots: Vec<Pos2> = points.into_iter().map(spot).collect();
        let shown = motion::ease(since.map_or(1.0, |gone| gone / 0.5));
        curve(ui.painter(), &spots, graph.with_max_x(egui::lerp(graph.x_range(), shown)), graph.bottom(), CORAL);
        // As many days as fit below it.
        let marks = long.clamp(1, 7).min(if long > 7 { 5 } else { 7 });
        for mark in 0..=marks {
            let at = then.at + (now - then.at) * mark / marks;
            let x = egui::lerp(graph.x_range(), mark as f32 / marks as f32);
            let words = if mark == marks { "Now".to_owned() } else { self.day_name(at, long > 7) };
            let y = top.bottom() - 17.0;
            match mark { 0 => write(ui.painter(), pos2(x, y), &words, medium(12.0), 80.0, QUIET), _ if mark == marks => write_to(ui.painter(), pos2(x, y), &words, medium(12.0), 80.0, QUIET), _ => write_mid(ui.painter(), pos2(x, y), &words, medium(12.0), 80.0, QUIET) };
        }
        if !self.closer.grown.as_ref().is_some_and(|(month, _)| *month == self.closer.month) { self.closer.grown = Some((self.closer.month, grew::compare(&look.drive, &then))) }
        let (month, grown) = self.closer.grown.take().expect("just made");
        let list = Rect::from_min_max(pos2(room.left(), top.bottom() + 12.0), pos2(room.right(), WINDOW.y - window::EDGE));
        card(ui.painter(), list);
        if grown.is_empty() { write_mid(ui.painter(), list.center(), "Nothing grew by 100 MB or more", bold(15.0), 400.0, QUIET); }
        let (seen, mut y) = self.window_of(ui, list, grown.len(), TALL);
        let inside = part(ui, list);
        let Some(look) = self.looks.get(&letter) else { return };
        let mut show = None;
        for (nth, one) in grown[seen].iter().enumerate() {
            let there = enter(since, nth + 2);
            let rect = Rect::from_min_size(pos2(list.left() + 5.0, y + 8.0 * (1.0 - there)), vec2(list.width() - 10.0, TALL));
            y += TALL;
            let bar = rect.shrink2(vec2(0.0, 1.0));
            let answer = press(&inside, bar, Id::unique(("grown", &one.parts)), &one.parts.join("/"));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            glow(&painter, bar, 10.0, 14, near(&ctx, &answer));
            focused(&painter, bar, 10.0, &answer);
            let game = look.games.iter().find(|game| Some(game.at) == one.at);
            let picture = Rect::from_center_size(rect.left_center() + vec2(28.0, 0.0), Vec2::splat(34.0));
            let kind = kinds::of_folder(&one.parts).or_else(|| one.at.and_then(|at| kinds::ALL.into_iter().max_by_key(|kind| look.drive.folders[at].sizes[*kind as usize]))).unwrap_or(Sort::Other);
            match game.and_then(|game| game.texture.as_ref()) {
                Some(art) => game_cover(&painter, picture, picture.size(), round(9.0), art, 1.0, 0.0),
                None => { let (icon, colour) = sort_look(kind); badge(&painter, picture.center(), icon, colour, 34.0) }
            }
            let left = rect.left_center() + vec2(58.0, 0.0);
            let (last, above) = one.parts.split_last().expect("it has a name");
            write(&painter, left - vec2(0.0, 8.5), game.map_or(last, |game| &game.name), bold(13.5), 270.0, TEXT);
            let below = if one.new { "New".to_owned() } else if one.at.is_none() { "Gone".into() } else if game.is_some() { "Updated".into() } else { place(above) };
            write(&painter, left + vec2(0.0, 9.0), &below, medium(12.0), 270.0, QUIET);
            let end = rect.right() - 14.0;
            let size = one.at.map_or(0, |at| look.drive.folders[at].total());
            // What it had, and what came on top of that or went.
            let had = (size as i64 - one.by).max(0) as f32;
            let most = had.max(size as f32).max(1.0);
            let track = pos2(end - 260.0, rect.center().y);
            meter(&painter, track, 160.0, size as f32 / most * there, if one.by > 0 { CORAL } else { GREY });
            if one.by > 0 && had > 0.0 { meter_top(&painter, track, 160.0, had / most * there) }
            write_to(&painter, pos2(end, rect.center().y), &signed(one.by), bold(13.5), 90.0, if one.by > 0 { Color32::from_rgb(0xFF, 0x9B, 0x7E) } else { GREEN });
            if answer.clicked() && let Some(at) = one.at { show = Some(look.drive.path(at)) }
        }
        self.closer.grown = Some((month, grown));
        if let Some(path) = show { self.machine.show(&path) }
    }

    /// Mon, or 12 Dec, on the clock on the wall.
    fn day_name(&self, at: u64, far: bool) -> String {
        let day = (at as i64 + self.machine.ahead(at)).div_euclid(DAY as i64);
        let (_, month, date) = tidy::backup::date(day);
        if far { format!("{date} {}", &window::MONTHS[month as usize - 1][..3]) } else { ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][day.rem_euclid(7) as usize].into() }
    }

    // ------------------------------------------------------------ remembering by itself

    /// Goes through one drive quietly if its sizes are due to be remembered, so that what grew is known without anyone looking.
    pub(super) fn remember_if_due(&mut self) {
        let days = u64::from(self.prefs.remember_days);
        if days == 0 || self.looking.is_some() || self.readying.is_some() { return }
        let now = self.now();
        let due = self.machine.drives(false).into_iter().find(|space| !space.loose && grew::load(&self.folder, space.letter).iter().map(|day| day.at).filter(|at| *at <= now).max().is_none_or(|last| now.saturating_sub(last) + 3600 >= days * DAY));
        let Some(space) = due else { return };
        if self.prefs.keep_maps {
            // Getting a drive ready remembers it too, so one look does for both.
            self.looked.remove(&space.letter);
            self.see_drives();
            return self.get_ready();
        }
        if self.machine.pretends() || self.busy.load(Ordering::Relaxed) > 0 { return }
        let folder = self.folder.clone();
        self.aside(move |machine| {
            if let Some(drive) = machine.look(space.letter, Speed::Gentle, &Progress::default()) { remember(&folder, space.letter, &drive, now, space.used()); }
            machine.rest();
            News::Remembered
        });
    }
}

/// Adds how big the folders are now to what's remembered. Gives back all of it from before.
pub(super) fn remember(folder: &Path, letter: char, drive: &Drive, now: u64, used: u64) -> Vec<grew::Day> {
    let before = grew::load(folder, letter);
    let mut days = before.clone();
    grew::add(&mut days, grew::today(drive, now, used));
    // If that can't be saved there's only less to compare with next time.
    if days != before { let _ = grew::save(folder, letter, &days); }
    days
}

fn spare(groups: &[Group]) -> u64 { groups.iter().map(|group| group.size * (group.paths.len() as u64 - 1)).sum() }

fn signed(by: i64) -> String { format!("{}{}", if by < 0 { "−" } else { "+" }, kinds::size(by.unsigned_abs())) }

fn arrived() -> Id { Id::unique("closer arrived") }

/// The part of a meter that was there before, over the rest.
fn meter_top(painter: &Painter, left: Pos2, wide: f32, part: f32) {
    let rect = Rect::from_min_size(left - vec2(0.0, 3.0), vec2((wide * part).max(6.0), 6.0));
    painter.rect_filled(rect, round(3.0), GREY);
}

/// A part of a ring with straight ends. `from` and `to` go round once from 0 to 1.
fn band(painter: &Painter, middle: Pos2, inner: f32, outer: f32, from: f32, to: f32, ink: Color32) {
    if to <= from { return }
    let steps = ((to - from) * 160.0).ceil().max(2.0) as usize;
    let at = |step: usize| { let turn = (from + (to - from) * step as f32 / steps as f32) * std::f32::consts::TAU; vec2(turn.sin(), -turn.cos()) };
    let mut mesh = egui::Mesh::default();
    // Its edges fade out over a dot, as nothing else would smooth them.
    const SOFT: f32 = 0.6;
    for step in 0..=steps {
        let way = at(step);
        for (far, strong) in [(inner - SOFT, 0.0), (inner + SOFT, 1.0), (outer - SOFT, 1.0), (outer + SOFT, 0.0)] { mesh.colored_vertex(middle + way * far, ink.gamma_multiply(strong)) }
        if step > 0 { for ring in 0..3 { let a = ((step - 1) * 4 + ring) as u32; mesh.add_triangle(a, a + 1, a + 4); mesh.add_triangle(a + 1, a + 5, a + 4) } }
    }
    painter.add(mesh);
}

/// A soft line through these, coloured below, as far as `seen` goes. Ends in a dot.
fn curve(painter: &Painter, spots: &[Pos2], seen: Rect, floor: f32, ink: Color32) {
    if spots.len() < 2 { return }
    // How steep it is at each, never so that it'd swing past a spot.
    let slope = |a: Pos2, b: Pos2| (b.y - a.y) / (b.x - a.x).max(0.01);
    let steep: Vec<f32> = (0..spots.len()).map(|i| match (i.checked_sub(1).map(|b| slope(spots[b], spots[i])), spots.get(i + 1).map(|next| slope(spots[i], *next))) {
        (Some(a), Some(b)) if a * b > 0.0 => 2.0 * a * b / (a + b),
        _ => 0.0,
    }).collect();
    let mut line = vec![];
    for i in 0..spots.len() - 1 {
        let (a, b, wide) = (spots[i], spots[i + 1], spots[i + 1].x - spots[i].x);
        let steps = (wide / 4.0).ceil().max(1.0) as usize;
        for step in 0..steps {
            let t = step as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let y = (2.0 * t3 - 3.0 * t2 + 1.0) * a.y + (t3 - 2.0 * t2 + t) * wide * steep[i] + (3.0 * t2 - 2.0 * t3) * b.y + (t3 - t2) * wide * steep[i + 1];
            line.push(pos2(a.x + wide * t, y));
        }
    }
    line.push(spots[spots.len() - 1]);
    line.retain(|spot| spot.x <= seen.right() + 0.1);
    let mut mesh = egui::Mesh::default();
    for (i, spot) in line.iter().enumerate() {
        mesh.colored_vertex(*spot, ink.gamma_multiply(0.30));
        mesh.colored_vertex(pos2(spot.x, floor), ink.gamma_multiply(0.10));
        if i > 0 { let a = (i as u32 - 1) * 2; mesh.add_triangle(a, a + 1, a + 2); mesh.add_triangle(a + 1, a + 3, a + 2) }
    }
    painter.add(mesh);
    if line.len() > 1 { paint::line(painter, &line, false, 2.2, ink) }
    if let Some(last) = line.last() { painter.circle_filled(*last, 4.0, Color32::WHITE); }
}
