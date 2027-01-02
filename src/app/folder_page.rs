//! Looking into folders: a list of what's in one, and beside it a map of the same. What's pressed or pointed at in one lights up in the other.

use super::*;
use closer_page::{View, ago, file_look, meter, parts_of, place, plural};
use kinds::Kind as Sort;
use tidy::{listing::Entry, nest::{self, Block, Root, Thing}, tiles};
use window::{Removal, TOP, rolled, sort_look};

const LIST: f32 = 300.0;
const HEAD: f32 = 32.0;
const ROW: f32 = 34.0;
const STEP: f32 = 13.0;
/// So many steps are whole ones. Those further in are small, so that there's still room for the names.
const SHALLOW: usize = 3;
const METER: f32 = 34.0;
const STRIP: f32 = 62.0;
/// Less than this isn't worth a line of its own, if nobody can look into it.
const WORTH: u64 = 10 << 20;

/// A line in the list.
#[derive(Clone)]
struct Line {
    /// How much it takes beside the biggest in the same folder.
    share: f32,
    deep: usize, path: PathBuf, name: String, size: u64, kind: Sort, changed: u64, what: What,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    /// Its place in the drive if it's big enough to be known, and whether it's a game.
    Folder(Option<usize>, bool),
    File,
    /// What can't be looked into.
    Rest,
    Waiting,
}

/// What this remembers between two frames.
#[derive(Default)]
pub struct Inside {
    open: HashSet<PathBuf>,
    /// Opened by the last press only. They close again if that press was the first of two that go in.
    lent: Vec<PathBuf>,
    lists: HashMap<PathBuf, Option<Vec<Entry>>>,
    lines: Option<(Root, Vec<Line>)>,
    map: Option<(Root, Vec<(Block, PathBuf)>)>,
    /// What's selected.
    pub line: Option<PathBuf>,
    /// What's pointed at, in the list or on the map.
    pointed: Option<PathBuf>,
    /// The only kind that's lit on the map.
    lit: Option<Sort>,
    by_name: bool,
    /// What the list still has to scroll to.
    reveal: Option<PathBuf>,
    /// Opened, closed or sorted since the lines were made.
    stale: bool,
    /// Just gone into.
    fresh: bool,
    /// When the wheel last went in or out, and how far it turned since.
    wheel: (f64, f32),
}

impl Inside {
    /// Made again, as the drive isn't the same any more.
    pub fn renew(&mut self) { (self.lines, self.map) = (None, None) }

    /// This went, with everything in it.
    pub fn forget(&mut self, path: &Path) {
        self.lists.retain(|known, _| !known.starts_with(path));
        self.open.retain(|known| !known.starts_with(path));
        if let Some(Some(list)) = path.parent().and_then(|above| self.lists.get_mut(above)) { list.retain(|entry| path.file_name().is_none_or(|name| *name != *entry.name)) }
    }

    /// Lets go of what was pressed last. False if nothing was.
    pub fn let_go(&mut self) -> bool { self.line.take().is_some() || self.lit.take().is_some() }

    /// As if none of these could be looked into, so that what's shown is what's known of the drive.
    #[cfg(test)]
    pub fn only_known(&mut self, folders: impl Iterator<Item = PathBuf>) { self.lists.extend(folders.map(|path| (path, Some(vec![])))); self.renew() }

    #[cfg(test)]
    pub fn open_all(&mut self, folders: impl Iterator<Item = PathBuf>) { self.open.extend(folders); self.renew() }

    /// Looked at from the start, so what's biggest may open by itself.
    pub fn begin(&mut self) { self.let_go(); self.fresh = true; self.lines = None }

    pub fn select(&mut self, ctx: &egui::Context, path: PathBuf) {
        motion::jump(ctx, ring(), 0.0);
        self.line = Some(path);
    }
}

fn indent(deep: usize) -> f32 { deep.min(SHALLOW) as f32 * STEP + deep.clamp(SHALLOW, 11).saturating_sub(SHALLOW) as f32 * 7.0 }

/// Leaves out the middle of a name that doesn't fit, as what tells files apart is often at the end.
fn shorter(painter: &egui::Painter, name: &str, wide: f32) -> String {
    let fits = |words: &str| layout(painter, words, medium(13.0), 9999.0, TEXT).size().x <= wide;
    let letters: Vec<char> = name.chars().collect();
    if letters.len() < 14 || fits(name) { return name.to_owned() }
    // From where a word begins, if there's one.
    let most = letters.len() - 9;
    let from = most + letters[most..].iter().position(|letter| *letter == ' ').map_or(2, |space| space + 1);
    let end: String = letters[from..].iter().collect();
    let made = |many: usize| format!("{}…{end}", letters[..many].iter().collect::<String>().trim_end());
    let (mut less, mut more) = (0, from);
    while more - less > 1 { let many = (less + more) / 2; if fits(&made(many)) { less = many } else { more = many } }
    // Hardly anything of the beginning would be left.
    if less < 4 { name.to_owned() } else { made(less) }
}

fn ring() -> Id { Id::unique("ring on the map") }

/// One step of the way to where this is. The last one is where it is.
pub struct Crumb { pub name: String, pub root: Option<Root> }

/// The way here, each step of which can be gone back to. What doesn't fit is left out in the middle.
pub(super) fn way(ui: &egui::Ui, from: Pos2, right: f32, crumbs: &[Crumb]) -> Option<Root> {
    const BETWEEN: f32 = 19.0;
    let (last, above) = crumbs.split_last()?;
    let painter = ui.painter();
    let wide = |words: &str, most: f32| layout(painter, words, medium(14.0), most, QUIET).size().x.ceil();
    let end = layout(painter, &last.name, bold(19.0), 260.0, TEXT).size().x;
    let room = right - from.x;
    let sizes: Vec<f32> = above.iter().map(|crumb| wide(&crumb.name, 150.0) + BETWEEN).collect();
    let dots = wide("…", 150.0) + BETWEEN;
    // The first always stays, then as many of the last as there's room for.
    let mut hidden = 0..0;
    while hidden.end + 1 < above.len().max(1) && end + sizes.iter().sum::<f32>() - sizes[hidden.clone()].iter().sum::<f32>() + if hidden.is_empty() { 0.0 } else { dots } > room {
        hidden = 1..hidden.end.max(1) + 1;
    }
    // Where this is matters more than what it's in.
    let shown = sizes.iter().sum::<f32>() - sizes[hidden.clone()].iter().sum::<f32>() + if hidden.is_empty() { 0.0 } else { dots };
    let most = if end + shown > room { 90.0 } else { 150.0 };
    let (mut x, mut pressed) = (from.x, None);
    for (at, crumb) in above.iter().enumerate() {
        if hidden.contains(&at) && at + 1 != hidden.end { continue }
        let words = if hidden.contains(&at) { "…" } else { &crumb.name };
        let long = wide(words, most);
        let rect = Rect::from_min_max(pos2(x - 5.0, from.y - 13.0), pos2(x + long + 5.0, from.y + 13.0));
        let answer = press(ui, rect, Id::unique(("crumb", at)), &crumb.name);
        let lit = near(ui.ctx(), &answer);
        glow(painter, rect, 8.0, 20, lit);
        focused(painter, rect, 8.0, &answer);
        write(painter, pos2(x, from.y + 1.0), words, medium(14.0), most, QUIET.lerp_to_gamma(TEXT, lit));
        draw(painter, pos2(x + long + BETWEEN / 2.0, from.y + 1.0), Icon::Right, 10.0, 1.6, white(80));
        x += long + BETWEEN;
        if answer.clicked() { pressed = crumb.root }
    }
    write(painter, pos2(x, from.y), &last.name, bold(19.0), (right - x).max(40.0), TEXT);
    pressed
}

/// The colour of a frame, lighter the deeper it is.
fn frame_ink(deep: u8) -> Color32 {
    // Lighter and lighter, and then in turns, so that one never looks like the one it's in.
    let light = if deep < 4 { deep } else { 1 + 2 * (deep % 2) };
    CARD.lerp_to_gamma(Color32::from_rgb(0x3C, 0x43, 0x47), f32::from(light) / 3.0)
}

enum Act { In(Root, Option<Rect>), Back }

impl App {
    /// How someone got here, from the drive down.
    pub(super) fn crumbs(&self, letter: char, root: Root) -> Vec<Crumb> {
        let mut all = vec![Crumb { name: tidy::machine::called(letter), root: Some(Root::Folder(0)) }];
        let Some(look) = self.looks.get(&letter) else { return all };
        match root {
            Root::Kind(kind) => all.push(Crumb { name: kind.name().into(), root: None }),
            Root::Folder(mut at) => {
                let mut way = vec![];
                while at != 0 {
                    let name = look.games.iter().find(|game| game.at == at).map_or(&look.drive.folders[at].name, |game| &game.name);
                    way.push(Crumb { name: name.clone(), root: Some(Root::Folder(at)) });
                    at = look.drive.folders[at].parent;
                }
                all.extend(way.into_iter().rev());
                if let Some(last) = all.last_mut() { last.root = None }
            }
        }
        all
    }

    /// Goes into something. `from` is where it was on the map, so that it grows out of there.
    pub(super) fn go_in(&mut self, root: Root, from: Option<Rect>) {
        let Some(panel) = &mut self.panel else { return };
        if panel.path.last() == Some(&root) { return }
        panel.path.push(root);
        // Back out of there, the list shouldn't be full of what was only on the way in.
        if let Root::Folder(at) = root && let Some(look) = self.looks.get(&panel.letter) {
            let (path, inside) = (look.drive.path(at), &mut self.closer.inside);
            for lent in std::mem::take(&mut inside.lent) { if path.starts_with(&lent) { inside.open.remove(&lent); } }
        }
        self.went_to(from, None);
    }

    /// Back to where this was gone into from. False if this is where it began.
    pub(super) fn go_out(&mut self) -> bool {
        let Some(panel) = &mut self.panel else { return false };
        let (letter, Some(left)) = (panel.letter, panel.path.pop()) else { return false };
        // The list is where it was left, more or less.
        let path = match left { Root::Folder(at) => self.looks.get(&letter).filter(|look| at < look.drive.folders.len()).map(|look| look.drive.path(at)), Root::Kind(_) => None };
        self.went_to(Some(window::beyond()), path);
        true
    }

    /// To one of the folders that this one is in.
    pub(super) fn go_up(&mut self, root: Root) {
        let Some(panel) = &mut self.panel else { return };
        if root == Root::Folder(0) { panel.path.clear(); panel.close = View::Folders } else if let (Root::Folder(to), Some(look)) = (root, self.looks.get(&panel.letter)) {
            // Back from there shouldn't lead further in again.
            let within = |mut at: usize| loop { if at == to { break true } if at == 0 { break false } at = look.drive.folders[at].parent };
            while matches!(panel.path.last(), Some(Root::Folder(at)) if within(*at)) { panel.path.pop(); }
            panel.path.push(root);
        }
        self.went_to(Some(window::beyond()), None);
    }

    fn went_to(&mut self, from: Option<Rect>, reveal: Option<PathBuf>) {
        let ctx = self.ctx.clone();
        let Some(panel) = &mut self.panel else { return };
        panel.turn(&ctx);
        panel.from = from;
        let inside = &mut self.closer.inside;
        (inside.line, inside.lit, inside.pointed, inside.reveal) = (None, None, None, reveal);
        inside.fresh = true;
        inside.renew();
        self.sound(Sound::Page);
    }

    // ------------------------------------------------------------ what's in the list

    /// Asks what's in a folder, unless that's known.
    fn open_folder(&mut self, path: &Path, at: Option<usize>, letter: char) {
        if self.closer.inside.lists.contains_key(path) { return }
        self.closer.inside.lists.insert(path.to_owned(), None);
        let known = at.and_then(|at| Some(&self.looks.get(&letter)?.drive).map(|drive| drive.folders[at].inside.iter().map(|&i| drive.folders[i].name.clone()).collect())).unwrap_or_default();
        let path = path.to_owned();
        self.aside(move |machine| { let list = machine.list(&path, &known); News::Listed(path, list) });
    }

    pub(super) fn listed(&mut self, path: PathBuf, list: Vec<Entry>) {
        // Only if someone still waits for it.
        if let Some(there @ None) = self.closer.inside.lists.get_mut(&path) { *there = Some(list); self.closer.inside.lines = None }
    }

    /// What's known from going through the drive. That's all that's big, and it's there at once.
    fn known_lines(look: &Look, root: Root, deep: usize) -> Vec<Line> {
        let drive = &look.drive;
        let line = |(what, size, kind): (Thing, u64, Sort)| match what {
            Thing::Folder(at) => {
                let game = look.games.iter().find(|game| game.at == at);
                Line { share: 0.0, deep, path: drive.path(at), name: game.map_or(&drive.folders[at].name, |game| &game.name).clone(), size, kind, changed: 0, what: What::Folder(Some(at), game.is_some()) }
            }
            Thing::File(at, nth) => {
                let file = &drive.folders[at].files[nth];
                Line { share: 0.0, deep, path: drive.path(at).join(&file.name), name: file.name.clone(), size, kind, changed: file.changed, what: What::File }
            }
            Thing::Rest => Line { share: 0.0, deep, path: PathBuf::new(), name: if root == Root::Folder(0) { popup::here("Hidden by Windows", "Hidden by the system") } else { "Here and there" }.into(), size, kind, changed: 0, what: What::Rest },
        };
        let whole = matches!(root, Root::Folder(0) | Root::Kind(_));
        nest::within(drive, root).into_iter().filter(|(what, size, _)| *what != Thing::Rest || whole && *size >= WORTH).map(line).collect()
    }

    fn lines_of(&self, look: &Look, path: &Path, at: Option<usize>, deep: usize) -> Vec<Line> {
        let drive = &look.drive;
        // What may not be looked into now could be read when the drive was gone through.
        let counts = |list: &&Vec<Entry>| !list.is_empty() || at.is_none_or(|at| drive.folders[at].total() == 0);
        let Some(list) = self.closer.inside.lists.get(path).and_then(Option::as_ref).filter(counts) else {
            return match at {
                Some(at) => Self::known_lines(look, Root::Folder(at), deep),
                None => vec![Line { share: 0.0, deep, path: PathBuf::new(), name: "Looking".into(), size: 0, kind: Sort::Other, changed: 0, what: What::Waiting }],
            };
        };
        let parts = parts_of(path, &drive.root);
        let known: HashMap<&str, usize> = at.map(|at| drive.folders[at].inside.iter().map(|&i| (drive.folders[i].name.as_str(), i)).collect()).unwrap_or_default();
        let here = kinds::of_folder(&parts);
        let mut names = parts.clone();
        let mut lines: Vec<Line> = list.iter().map(|entry| {
            let at = known.get(entry.name.as_str()).copied().filter(|_| entry.folder);
            let kind = if let Some(at) = at { nest::most_of(drive, at) } else if entry.folder {
                names.push(entry.name.clone());
                let kind = kinds::of_folder(&names).unwrap_or(Sort::Other);
                names.pop();
                kind
            } else { here.unwrap_or_else(|| kinds::of_file(&entry.name)) };
            let game = at.and_then(|at| look.games.iter().find(|game| game.at == at));
            Line { share: 0.0, deep, path: path.join(&entry.name), name: game.map_or(&entry.name, |game| &game.name).clone(), size: at.map_or(entry.room, |at| drive.folders[at].total()), kind, changed: entry.changed, what: if entry.folder { What::Folder(at, game.is_some()) } else { What::File } }
        }).collect();
        if at == Some(0) { lines.extend(Self::known_lines(look, Root::Folder(0), deep).into_iter().filter(|line| line.what == What::Rest)) }
        lines
    }

    fn lines(&mut self, letter: char, root: Root) -> Vec<Line> {
        let fresh = std::mem::take(&mut self.closer.inside.fresh) && !self.closer.inside.by_name;
        let mut opened = None;
        let Some(look) = self.looks.get(&letter) else { return vec![] };
        let (mut ask, mut lines) = (vec![], vec![]);
        let by_name = self.closer.inside.by_name;
        // Gives them the other way round, as the next one is taken from the end.
        let sorted = |mut lines: Vec<Line>| {
            if by_name { lines.sort_by_cached_key(|line| (line.what == What::Rest, !matches!(line.what, What::Folder(..)), line.name.to_lowercase())) } else { lines.sort_by_key(|line| std::cmp::Reverse(line.size)) }
            let most = lines.iter().map(|line| line.size).max().unwrap_or(1).max(1);
            lines.iter_mut().for_each(|line| line.share = line.size as f32 / most as f32);
            lines.reverse();
            lines
        };
        let mut left = sorted(match root {
            Root::Kind(_) => Self::known_lines(look, root, 0),
            Root::Folder(at) => {
                let path = look.drive.path(at);
                let lines = self.lines_of(look, &path, Some(at), 0);
                ask.push((path, Some(at)));
                lines
            }
        });
        // If nearly all of it is in one folder, that one is open already.
        let only = left.last().filter(|first| fresh && matches!(first.what, What::Folder(_, false)) && left.iter().map(|line| line.size).sum::<u64>() * 7 < first.size * 10).map(|line| line.path.clone());
        while let Some(line) = left.pop() {
            if only.as_ref() == Some(&line.path) { opened = only.clone() }
            if let What::Folder(at, _) = line.what && (self.closer.inside.open.contains(&line.path) || opened.as_ref() == Some(&line.path)) {
                left.extend(sorted(self.lines_of(look, &line.path, at, line.deep + 1)));
                ask.push((line.path.clone(), at));
            }
            lines.push(line);
        }
        self.closer.inside.open.extend(opened);
        for (path, at) in ask { self.open_folder(&path, at, letter) }
        lines
    }

    // ------------------------------------------------------------ the page

    pub(super) fn folder_page(&mut self, ui: &egui::Ui, room: Rect, letter: char, root: Root) {
        let bottom = WINDOW.y - window::EDGE - STRIP - 12.0;
        let list = Rect::from_min_max(pos2(room.left(), TOP), pos2(room.left() + LIST, bottom));
        let map = Rect::from_min_max(pos2(list.right() + 10.0, TOP), pos2(room.right(), bottom));
        let lines = match self.closer.inside.lines.take() { Some((of, lines)) if of == root => lines, _ => self.lines(letter, root) };
        if let Some(path) = self.closer.inside.reveal.take() && let Some(at) = path.ancestors().find_map(|path| lines.iter().position(|line| line.path == path)) && let Some(panel) = &mut self.panel {
            // Only as far as it has to.
            let (top, high) = (at as f32 * ROW, list.height() - HEAD);
            panel.scroll = panel.scroll.clamp((top + 2.0 * ROW - high).max(0.0), (top - ROW).max(0.0).max((top + 2.0 * ROW - high).max(0.0)));
        }
        let blocks = match self.closer.inside.map.take() { Some((of, blocks)) if of == root => blocks, _ => self.blocks(letter, root, map.size()) };
        let before = self.closer.inside.pointed.take();
        let (first, cut) = self.list_side(ui, list, letter, &lines, &blocks, map, before.as_ref());
        let tip = cut.map(|(at, line)| (at, line.name.clone(), kinds::size(line.size)));
        let (second, other) = self.map_side(ui, map, letter, root, &blocks);
        if self.closer.inside.pointed != before {
            motion::jump(ui.ctx(), Id::unique("glow on the map"), 0.0);
            ui.ctx().request_repaint();
        }
        let chosen = self.closer.inside.line.as_ref().and_then(|path| lines.iter().find(|line| line.path == *path)).cloned();
        // Opened or sorted differently since: then they're made again.
        if !std::mem::take(&mut self.closer.inside.stale) { self.closer.inside.lines = Some((root, lines)) }
        self.closer.inside.map = Some((root, blocks));
        let third = match chosen {
            Some(line) => self.line_strip(ui, room, letter, root, &line),
            None if self.panel.as_ref().is_some_and(|panel| panel.path.is_empty()) => {
                if let Some(view) = self.finds(ui, room, letter) { self.see(view) }
                None
            }
            None => { self.legend(ui, room, letter, root); None }
        };
        // Over everything else, so after it.
        if let Some((at, name, about)) = tip.or(other) { tell(ui, at, &name, &about) }
        match first.or(second).or(third) {
            Some(Act::In(root, from)) => self.go_in(root, from),
            Some(Act::Back) => { self.go_out(); }
            None => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn list_side<'a>(&mut self, ui: &egui::Ui, area: Rect, letter: char, lines: &'a [Line], blocks: &[(Block, PathBuf)], map: Rect, pointed: Option<&PathBuf>) -> (Option<Act>, Option<(Pos2, &'a Line)>) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(area, round(13.0), Color32::from_rgb(0x1B, 0x1D, 0x1F));
        let head = area.with_max_y(area.top() + HEAD);
        painter.rect_filled(head, egui::CornerRadius { nw: 13, ne: 13, sw: 0, se: 0 }, CARD);
        for (by_name, words, rect) in [(true, "Name", Rect::from_min_size(head.min + vec2(6.0, 4.0), vec2(56.0, HEAD - 8.0))), (false, "Size", Rect::from_min_size(pos2(head.right() - 66.0, head.top() + 4.0), vec2(60.0, HEAD - 8.0)))] {
            let answer = press(ui, rect, Id::unique(("order of folders", by_name)), words);
            let on = self.closer.inside.by_name == by_name;
            let ink = QUIET.lerp_to_gamma(TEXT, if on { 1.0 } else { 0.7 * near(&ctx, &answer) });
            focused(painter, rect, 7.0, &answer);
            let there = motion::turn(&ctx, answer.id.with("on"), on, motion::QUICK);
            let word = if by_name { write(painter, pos2(rect.left() + 7.0, rect.center().y), words, bold(12.0), 50.0, ink) } else { write_to(painter, rect.right_center() - vec2(7.0 + 14.0 * there, 0.0), words, bold(12.0), 50.0, ink) };
            if there > 0.0 { draw(painter, pos2(if by_name { word.right() + 9.0 } else { rect.right() - 12.0 }, rect.center().y), Icon::Expand, 11.0 * there, 1.8, ink.gamma_multiply(there)) }
            if answer.clicked() && !on {
                self.closer.inside.by_name = by_name;
                self.closer.inside.stale = true;
                if let Some(panel) = &mut self.panel { panel.scroll = 0.0 }
                self.sound(Sound::Tick);
            }
        }
        let body = Rect::from_min_max(head.left_bottom(), area.max - vec2(0.0, 1.0));
        let all = lines.len() as f32 * ROW;
        let Some(panel) = &mut self.panel else { return (None, None) };
        let at = roll(ui, rolled(), &mut panel.scroll, body, all, 1.5 * ROW);
        let inside = part(ui, body);
        let first = (at / ROW).floor().max(0.0) as usize;
        let last = (((at + body.height()) / ROW).ceil() as usize).min(lines.len());
        if lines.is_empty() { write_mid(painter, body.center(), "Nothing here", bold(14.0), LIST, QUIET); }
        let (mut act, mut cut) = (None, None);
        // Far down there's little room left for the names, so the bars make way. The map still says how big things are.
        // A letter is about 7 wide. Measuring thousands of names in every frame would take too long.
        let tight = lines.iter().any(|line| line.deep > SHALLOW && line.name.chars().take(20).count() as f32 * 7.0 > 124.0 - indent(line.deep));
        let meters = 1.0 - motion::turn(&ctx, Id::unique("deep in the list"), tight, motion::QUICK);
        for (nth, line) in lines.iter().enumerate().take(last).skip(first.min(last)) {
            let there = enter(self.entering, nth - first);
            let rect = Rect::from_min_size(pos2(body.left(), body.top() + nth as f32 * ROW - at + 6.0 * (1.0 - there)), vec2(body.width(), ROW));
            // Those without a place of their own only differ by where they are.
            let id = Id::unique(("line", &line.path, if line.path.as_os_str().is_empty() { nth } else { 0 }));
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            if nth > 0 { painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, white(10))); }
            let left = rect.left() + 17.0 + indent(line.deep);
            if line.what == What::Waiting { spinner(&inside, pos2(left + 21.0, rect.center().y), 15.0, QUIET); continue }
            let bar = rect.shrink2(vec2(4.0, 2.0));
            let dead = line.what == What::Rest;
            let answer = if dead { inside.interact(bar, id, Sense::hover()) } else { press(&inside, bar, id, &line.name) };
            let on = motion::turn(&ctx, id.with("on"), !dead && self.closer.inside.line.as_ref() == Some(&line.path), motion::QUICK);
            let other = !dead && pointed == Some(&line.path) && !answer.hovered();
            if answer.hovered() && !dead { self.closer.inside.pointed = Some(line.path.clone()) }
            if !dead { glow(&painter, bar, 8.0, 30, on.max(0.45 * near(&ctx, &answer)).max(if other { 0.45 } else { 0.0 })) }
            focused(&painter, bar, 8.0, &answer);
            let folder = matches!(line.what, What::Folder(..));
            if folder {
                let open = motion::turn(&ctx, id.with("open"), self.closer.inside.open.contains(&line.path), motion::QUICK);
                for (icon, strong, ink) in [(Icon::Right, 1.0 - open, QUIET), (Icon::Expand, open, TEXT)] { if strong > 0.0 { draw(&painter, pos2(left, rect.center().y), icon, 11.0, 1.7, ink.gamma_multiply(strong)) } }
            }
            let picture = Rect::from_center_size(pos2(left + 20.0, rect.center().y), Vec2::splat(21.0));
            let art = match line.what { What::Folder(Some(at), true) => self.looks.get(&letter).and_then(|look| look.games.iter().find(|game| game.at == at)).and_then(|game| game.texture.as_ref()), _ => None };
            match art { Some(art) => game_cover(&painter, picture, picture.size(), round(6.0), art, 1.0, 0.0), None => sign(&painter, picture.center(), look_of(line), 16.5, ICON) }
            let end = rect.right() - 13.0;
            let wide = end - 60.0 - (METER + 9.0) * meters - picture.right() - 8.0;
            write(&painter, pos2(picture.right() + 8.0, rect.center().y), &if folder { line.name.clone() } else { shorter(&painter, &line.name, wide) }, medium(13.0), wide, TEXT);
            if answer.hovered() && let Some(at) = answer.hover_pos() && layout(&painter, &line.name, medium(13.0), 9999.0, TEXT).size().x > wide + 1.0 { cut = Some((at, line)) }
            if meters > 0.0 {
                let mut painter = painter.clone();
                painter.multiply_opacity(meters);
                meter(&painter, pos2(end - 60.0 - METER, rect.center().y), METER, line.share * there, sort_look(line.kind).1);
            }
            write_to(&painter, pos2(end, rect.center().y), &kinds::size(line.size), medium(12.5), 56.0, QUIET.lerp_to_gamma(TEXT, 0.35));
            if answer.double_clicked() && let What::Folder(Some(at), _) = line.what {
                let from = blocks.iter().find(|(_, path)| *path == line.path).map(|(block, _)| placed(block, map));
                act = Some(Act::In(Root::Folder(at), from));
            } else if answer.clicked() {
                let chosen = self.closer.inside.line.as_ref() == Some(&line.path);
                let arrow = answer.interact_pointer_pos().is_some_and(|at| at.x < left + 9.0);
                self.closer.inside.lent.clear();
                if folder {
                    let open = self.closer.inside.open.contains(&line.path);
                    if open && (chosen || arrow) { self.closer.inside.open.remove(&line.path); } else if !open {
                        self.closer.inside.open.insert(line.path.clone());
                        self.closer.inside.lent.push(line.path.clone());
                        // Nobody would see what's below the edge.
                        if rect.bottom() > body.bottom() - 2.0 * ROW && let Some(panel) = &mut self.panel { panel.scroll += 3.0 * ROW }
                    }
                    self.closer.inside.stale = true;
                }
                if !chosen { self.closer.inside.select(&ctx, line.path.clone()) }
                self.sound(Sound::Tick);
            }
        }
        scroll_bar(inside.painter(), body, all, at);
        painter.rect_stroke(area, round(13.0), Stroke::new(1.0, white(18)), egui::StrokeKind::Inside);
        (act, cut)
    }

    fn blocks(&self, letter: char, root: Root, size: Vec2) -> Vec<(Block, PathBuf)> {
        let Some(look) = self.looks.get(&letter) else { return vec![] };
        let games: HashSet<usize> = look.games.iter().map(|game| game.at).collect();
        nest::blocks(&look.drive, &games, root, size.x, size.y).into_iter().map(|block| {
            let path = match block.what { Thing::Folder(at) => look.drive.path(at), Thing::File(at, nth) => look.drive.path(at).join(&look.drive.folders[at].files[nth].name), Thing::Rest => PathBuf::new() };
            (block, path)
        }).collect()
    }

    fn map_side(&mut self, ui: &egui::Ui, area: Rect, letter: char, root: Root, blocks: &[(Block, PathBuf)]) -> (Option<Act>, Option<(Pos2, String, String)>) {
        let ctx = ui.ctx().clone();
        let answer = ui.interact(area, Id::unique("map of folders"), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Map"));
        let Some(look) = self.looks.get(&letter) else { return (None, None) };
        let name = |what: Thing| match what {
            Thing::Folder(at) => look.games.iter().find(|game| game.at == at).map_or(look.drive.folders[at].name.as_str(), |game| &game.name),
            Thing::File(at, nth) => &look.drive.folders[at].files[nth].name,
            Thing::Rest => "Smaller things",
        };
        // What's inside something comes after it.
        let under = answer.hover_pos().filter(|_| self.entering.is_none()).and_then(|at| blocks.iter().rposition(|(block, _)| placed(block, area).contains(at)).map(|nth| (at, nth)));
        if let Some((_, nth)) = under && blocks[nth].0.what != Thing::Rest { self.closer.inside.pointed = Some(blocks[nth].1.clone()) }
        let pointed = self.closer.inside.pointed.as_ref();
        let chosen = self.closer.inside.line.as_ref().and_then(|path| blocks.iter().enumerate().filter(|(_, (block, own))| block.what != Thing::Rest && path.starts_with(own)).max_by_key(|(nth, (_, own))| (own.as_os_str().len(), *nth)).map(|(nth, _)| nth));
        let from = self.panel.as_ref().and_then(|panel| panel.from);
        let inside = part(ui, area.expand(1.0));
        let outer: Vec<Rect> = blocks.iter().filter(|(block, _)| block.deep == 0).map(|(block, _)| placed(block, area)).collect();
        let outer_nth: Vec<usize> = blocks.iter().filter(|(block, _)| block.deep == 0).map(|(block, _)| block.nth).collect();
        let glowing = motion::follow(&ctx, Id::unique("glow on the map"), 1.0, motion::QUICK);
        let lit = self.closer.inside.lit;
        for (nth, (block, path)) in blocks.iter().enumerate() {
            let rest = placed(block, area);
            // Going in, all of it grows out of what was pressed. Otherwise one comes after the other.
            let (there, rect) = match from {
                Some(from) => {
                    let there = enter(self.entering, 0);
                    let place = |at: Pos2| (from.min + (at - area.min) / area.size() * from.size()).lerp(at, there);
                    (0.35 + 0.65 * there, Rect::from_min_max(place(rest.min), place(rest.max)))
                }
                None => {
                    let there = enter(self.entering, block.nth);
                    let middle = outer_nth.iter().position(|nth| *nth == block.nth).map_or(rest.center(), |at| outer[at].center());
                    let place = |at: Pos2| middle + (at - middle) * (0.93 + 0.07 * there);
                    (there, Rect::from_min_max(place(rest.min), place(rest.max)))
                }
            };
            if there <= 0.0 { continue }
            let corner = [10.0f32, 7.0, 5.0][usize::from(block.deep.min(2))].min(rest.width() / 5.0).min(rest.height() / 5.0);
            let mut painter = inside.painter().clone();
            painter.multiply_opacity(there);
            let light = if block.what != Thing::Rest && pointed == Some(path) { glowing } else { 0.0 };
            let words = rest.width() > 46.0 && rest.height() > 24.0;
            if let Some(top) = block.frame {
                painter.rect_filled(rect, round(corner), frame_ink(block.deep).lerp_to_gamma(Color32::WHITE, 0.10 * light));
                if top > 10.0 {
                    let big = block.deep == 0;
                    let (size, edge) = if big { (12.5, 9.0) } else { (11.0, 7.0) };
                    let line = rect.top() + top / 2.0 + 0.5;
                    let wide = rest.width() - 2.0 * edge;
                    let own = layout(&painter, name(block.what), bold(size), wide, TEXT).size().x;
                    write(&painter, pos2(rect.left() + edge, line), name(block.what), bold(size), wide, TEXT);
                    let much = kinds::size(block.size);
                    if own + 8.0 + layout(&painter, &much, medium(size - 1.0), 90.0, QUIET).size().x < wide { write_to(&painter, pos2(rect.right() - edge, line), &much, medium(size - 1.0), 90.0, QUIET); }
                }
            } else {
                let art = match block.what { Thing::Folder(at) => look.games.iter().find(|game| game.at == at).and_then(|game| game.texture.as_ref()), _ => None };
                if lit.is_some_and(|kind| kind != block.kind) { painter.multiply_opacity(0.22) }
                match art {
                    Some(art) if rest.width() < 50.0 && art.only_colours(&painter, rect, round(corner)) => {}
                    Some(art) => {
                        game_cover(&painter, rect, rest.size(), round(corner), art, 1.0 + 0.05 * light, if words { 40.0 } else { 0.0 });
                        if words { darken(&painter, rect, corner) }
                    }
                    None if block.what == Thing::Rest => map_art::ground(&painter, rect, corner, sort_look(block.kind).1, 0.45),
                    None => map_art::block(&painter, rect, corner, block.kind, light),
                }
                if words && block.what != Thing::Rest {
                    let size = if rest.width() > 105.0 { 12.5 } else { 11.0 };
                    let (two, left, wide) = (rest.height() > 40.0, rect.left() + 8.0, rest.width() - 14.0);
                    // On a picture they're at the bottom, where it's dark.
                    let line = if art.is_some() { rect.bottom() - if two { 26.0 } else { 12.0 } } else if two { rect.top() + 14.5 } else { rect.center().y };
                    write(&painter, pos2(left, line), name(block.what), bold(size), wide, Color32::WHITE);
                    if two { write(&painter, pos2(left, line + 15.5), &kinds::size(block.size), medium(size - 0.5), wide, white(205)); }
                }
            }
            if chosen == Some(nth) {
                let at = motion::follow(&ctx, ring(), 1.0, motion::QUICK);
                painter.rect_stroke(rect.shrink(1.5 * (1.0 - at)), round(corner), Stroke::new(2.0, Color32::WHITE.gamma_multiply(at)), egui::StrokeKind::Inside);
            }
        }
        if blocks.is_empty() { write_mid(ui.painter(), area.center(), "Nothing here", bold(14.0), 200.0, QUIET); }
        let tip = under.map(|(at, nth)| {
            let (block, _) = &blocks[nth];
            let about = match block.what {
                Thing::File(at, nth) => format!("{}, {}", kinds::size(block.size), ago(look.drive.folders[at].files[nth].changed, self.now())),
                Thing::Folder(at) => format!("{}, {}", kinds::size(block.size), plural(look.drive.folders[at].many, "file")),
                Thing::Rest => kinds::size(block.size),
            };
            (at, name(block.what).to_owned(), about)
        });
        // The wheel goes in to what's under it, and out again.
        let now = ctx.input(|i| i.time);
        let turned = if answer.contains_pointer() && self.entering.is_none() { notches(&ctx) } else { 0.0 };
        let outermost = under.and_then(|(_, nth)| blocks.iter().find(|(block, _)| block.deep == 0 && block.nth == blocks[nth].0.nth)).map(|(block, _)| (block.what, placed(block, area)));
        let wheel = &mut self.closer.inside.wheel;
        if turned != 0.0 {
            *wheel = if now - wheel.0 > 0.35 { (wheel.0, if wheel.1 * turned < 0.0 { turned } else { wheel.1 + turned }) } else { (wheel.0, 0.0) };
            if wheel.1.abs() >= 1.0 {
                let way = wheel.1;
                *wheel = (now, 0.0);
                match outermost {
                    Some((Thing::Folder(at), rect)) if way > 0.0 => return (Some(Act::In(Root::Folder(at), Some(rect))), None),
                    _ if way < 0.0 => return (Some(Act::Back), None),
                    _ => {}
                }
            }
        }
        if !answer.clicked() { return (None, tip) }
        let Some((_, nth)) = under.filter(|(_, nth)| blocks[*nth].0.what != Thing::Rest) else {
            if self.closer.inside.line.take().is_some() { self.sound(Sound::Tick) }
            return (None, tip);
        };
        let (block, path) = &blocks[nth];
        if self.closer.inside.line.as_ref() == Some(path) {
            // A second press goes in, or to the folder a file is in.
            let (into, rect) = match block.what {
                Thing::Folder(at) => (at, placed(block, area)),
                Thing::File(at, _) => (at, blocks.iter().find(|(block, _)| block.what == Thing::Folder(at)).map_or(placed(block, area), |(block, _)| placed(block, area))),
                Thing::Rest => return (None, tip),
            };
            if root != Root::Folder(into) { return (Some(Act::In(Root::Folder(into), Some(rect))), None) }
            self.closer.inside.line = None;
            self.sound(Sound::Tick);
            return (None, tip);
        }
        // The list opens down to it.
        let top = match root { Root::Folder(at) => look.drive.path(at), Root::Kind(_) => blocks.iter().filter(|(block, own)| block.deep == 0 && block.what != Thing::Rest && path.starts_with(own)).find_map(|(_, own)| own.parent()).map(Path::to_owned).unwrap_or_default() };
        let above: Vec<PathBuf> = path.ancestors().skip(1).take_while(|above| *above != top && above.starts_with(&top)).map(Path::to_owned).collect();
        // What only the last press on the map opened makes room for this. What was opened in the list stays.
        let inside = &mut self.closer.inside;
        if inside.line.as_ref().is_some_and(|line| inside.lent.contains(line)) { inside.lent.clear() }
        for lent in std::mem::take(&mut inside.lent) { if !above.contains(&lent) { inside.open.remove(&lent); } else { inside.lent.push(lent) } }
        for path in above { if inside.open.insert(path.clone()) { inside.lent.push(path) } }
        self.closer.inside.stale = true;
        self.closer.inside.reveal = Some(path.clone());
        self.closer.inside.select(&ctx, path.clone());
        self.sound(Sound::Tick);
        (None, tip)
    }

    /// The colours of the map and what they're for. Pressing one leaves only that one lit.
    fn legend(&mut self, ui: &egui::Ui, room: Rect, letter: char, root: Root) {
        let rect = Rect::from_min_size(pos2(room.left(), WINDOW.y - window::EDGE - STRIP), vec2(room.width(), STRIP));
        card(ui.painter(), rect);
        let Some(look) = self.looks.get(&letter) else { return };
        let mut sizes = [0u64; 6];
        match root {
            Root::Folder(at) => sizes = look.drive.folders[at].sizes,
            Root::Kind(kind) => sizes[kind as usize] = look.drive.folders[0].sizes[kind as usize],
        }
        let all = sizes.iter().sum::<u64>();
        let mut shown: Vec<Sort> = kinds::ALL.into_iter().filter(|kind| sizes[*kind as usize] > 0 && sizes[*kind as usize] * 200 >= all).collect();
        shown.sort_by_key(|kind| std::cmp::Reverse(sizes[*kind as usize]));
        let mut left = rect.left() + 8.0;
        for kind in shown {
            let (name, much) = (kind.name(), kinds::size(sizes[kind as usize]));
            let wide = layout(ui.painter(), name, bold(13.0), 90.0, TEXT).size().x.max(layout(ui.painter(), &much, medium(12.0), 90.0, QUIET).size().x).ceil() + 39.0;
            let chip = Rect::from_min_size(pos2(left, rect.top() + 7.0), vec2(wide, STRIP - 14.0));
            left += wide + 3.0;
            let answer = press(ui, chip, Id::unique(("legend", kind.name())), name);
            let on = self.closer.inside.lit == Some(kind);
            let there = motion::turn(ui.ctx(), answer.id.with("on"), on, motion::QUICK);
            glow(ui.painter(), chip, 9.0, 26, there.max(0.5 * near(ui.ctx(), &answer)));
            focused(ui.painter(), chip, 9.0, &answer);
            ui.painter().circle_filled(chip.left_center() + vec2(15.0, 0.0), 5.0, sort_look(kind).1);
            write(ui.painter(), chip.left_center() + vec2(28.0, -8.5), name, bold(13.0), 90.0, TEXT);
            write(ui.painter(), chip.left_center() + vec2(28.0, 9.0), &much, medium(12.0), 90.0, QUIET);
            if answer.clicked() {
                self.closer.inside.lit = (!on).then_some(kind);
                self.sound(Sound::Tick);
            }
        }
        // If there's room for it.
        if let Root::Folder(at) = root && let words = plural(self.looks[&letter].drive.folders[at].many, "file") && left + layout(ui.painter(), &words, medium(12.5), 110.0, QUIET).size().x + 26.0 < rect.right() {
            write_to(ui.painter(), rect.right_center() - vec2(18.0, 0.0), &words, medium(12.5), 110.0, QUIET);
        }
    }

    /// Whether this may go from here, and how. `at` is its place in the drive, if it's a folder that's big enough to be known.
    pub(super) fn may_go(&self, look: &Look, letter: char, path: &Path, at: Option<usize>) -> Option<Removal> {
        // There's no Recycle Bin on a stick, so nothing there could be brought back.
        if self.spaces.iter().any(|space| space.letter == letter && space.loose) { return None }
        if let Some(game) = at.and_then(|at| look.games.iter().find(|game| game.at == at)) { return Some(Removal::Uninstall(game.game.as_ref().map(|game| game.app))) }
        let parts = parts_of(path, &look.drive.root);
        if parts.is_empty() || !tiles::may_remove(&parts) { return None }
        if let Some(at) = at {
            // A folder may hold more than what it's shown for.
            let sizes = &look.drive.folders[at].sizes;
            if [Sort::Games, Sort::Apps, Sort::Windows].iter().any(|kind| sizes[*kind as usize] > 0) || look.drive.has_copies(at) { return None }
        }
        Some(Removal::Bin(path.to_owned()))
    }

    /// What's known about what's selected, and what can be done with it.
    fn line_strip(&mut self, ui: &egui::Ui, room: Rect, letter: char, root: Root, line: &Line) -> Option<Act> {
        let rect = Rect::from_min_size(pos2(room.left(), WINDOW.y - window::EDGE - STRIP), vec2(room.width(), STRIP));
        card(ui.painter(), rect);
        let look = self.looks.get(&letter)?;
        let at = if let What::Folder(at, _) = line.what { at } else { None };
        let removal = self.may_go(look, letter, &line.path, at);
        let game = match line.what { What::Folder(Some(at), true) => look.games.iter().find(|game| game.at == at), _ => None };
        let picture = Rect::from_center_size(rect.left_center() + vec2(31.0, 0.0), Vec2::splat(38.0));
        match game.and_then(|game| game.texture.as_ref()) { Some(art) => game_cover(ui.painter(), picture, picture.size(), round(10.0), art, 1.0, 0.0), None => sign(ui.painter(), picture.center(), look_of(line), 25.0, ICON) }
        let left = rect.left_center() + vec2(60.0, 0.0);
        let end = rect.right_center() - vec2(14.0, 0.0);
        let words = |first: &str, second: &str, right: f32| {
            write(ui.painter(), left - vec2(0.0, 9.5), first, bold(14.0), right - left.x - 6.0, TEXT);
            write(ui.painter(), left + vec2(0.0, 10.0), second, medium(12.5), right - left.x - 6.0, QUIET);
        };
        if self.closer.going {
            words("Moving", "This can take a moment", end.x - 40.0);
            spinner(ui, end - vec2(14.0, 0.0), 22.0, TEXT);
            return None;
        }
        let about = match (game.and_then(|game| game.game.as_ref()), line.what) {
            (Some(game), _) => window::played(game.last, self.now()),
            (_, What::Folder(Some(at), _)) => format!("{}, {}", kinds::size(line.size), plural(look.drive.folders[at].many, "file")),
            // Among others from all over, where it is says more.
            (_, What::File) if line.changed > 0 && (line.deep > 0 || !matches!(root, Root::Kind(_))) => format!("{}, changed {}", kinds::size(line.size), ago(line.changed, self.now())),
            _ => { let mut parts = parts_of(&line.path, &look.drive.root); parts.pop(); format!("{}, {}", kinds::size(line.size), place(&parts)) }
        };
        let mut x = end.x;
        let mut spot = |words: &str| { let wide = button_width(ui, words, false); x -= wide; let rect = Rect::from_min_size(pos2(x, end.y - 17.0), vec2(wide, 34.0)); x -= 8.0; rect };
        let (mut done, mut says) = (false, None);
        if let Some(removal) = &removal {
            let near;
            (done, near) = hold(ui, spot(window::REMOVE), Id::unique("remove"), window::REMOVE, Kind::Danger, held_for(removal), true);
            says = near.then(|| removal.says().to_owned());
        }
        if button(ui, spot("Show"), Id::unique("show"), "Show", None, Kind::Quiet, true) { self.machine.show(&line.path) }
        let mut act = None;
        if let What::Folder(Some(at), _) = line.what && button(ui, spot("Look inside"), Id::unique("inside"), "Look inside", None, Kind::Quiet, true) {
            let from = self.closer.inside.map.iter().flat_map(|(_, blocks)| blocks).find(|(_, path)| *path == line.path).map(|(block, _)| placed(block, map_area()));
            act = Some(Act::In(Root::Folder(at), from));
        }
        words(&line.name, &says.unwrap_or(about), x);
        match removal.filter(|_| done) {
            Some(Removal::Uninstall(app)) => self.machine.uninstall(app),
            Some(Removal::Bin(path)) => {
                self.closer.going = true;
                let size = line.size;
                self.aside(move |machine| { let end = machine.recycle(&path); News::Gone(letter, vec![(path, size, end)]) });
            }
            None => {}
        }
        act
    }
}

/// Where the map is when it's beside the list.
fn map_area() -> Rect { let all = window::map_area(); all.with_min_x(all.left() + LIST + 10.0) }

fn placed(block: &Block, area: Rect) -> Rect {
    let [x, y, w, h] = block.place;
    Rect::from_min_size(area.min + vec2(x, y), vec2(w, h))
}

fn look_of(line: &Line) -> Icon {
    match line.what {
        What::Folder(_, true) => Icon::Game,
        What::Folder(..) => Icon::Folder,
        What::File => file_look(&line.name, line.kind),
        _ => Icon::Files,
    }
}

/// A few words beside the pointer.
fn tell(ui: &egui::Ui, at: Pos2, first: &str, second: &str) {
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(Rect::from_min_size(Pos2::ZERO, WINDOW));
    let wide = layout(&painter, first, bold(13.0), 220.0, TEXT).size().x.max(layout(&painter, second, medium(12.0), 220.0, TEXT).size().x).ceil() + 24.0;
    let size = vec2(wide, 48.0);
    let limit = WINDOW - vec2(10.0, 10.0) - size;
    let left = if at.x + 16.0 > limit.x { at.x - 12.0 - size.x } else { at.x + 16.0 };
    let top = if at.y + 18.0 > limit.y { at.y - 12.0 - size.y } else { at.y + 18.0 };
    let rect = Rect::from_min_size(pos2(motion::near(ui.ctx(), left), motion::near(ui.ctx(), top)), size);
    for (grown, dark) in [(5.0, 26), (2.5, 40)] { painter.rect_filled(rect.expand(grown).translate(vec2(0.0, 2.0)), round(10.0 + grown), Color32::from_black_alpha(dark)); }
    painter.rect_filled(rect, round(10.0), RAISED);
    painter.rect_stroke(rect, round(10.0), Stroke::new(1.0, white(22)), egui::StrokeKind::Inside);
    write(&painter, rect.min + vec2(12.0, 16.0), first, bold(13.0), 220.0, TEXT);
    write(&painter, rect.min + vec2(12.0, 32.5), second, medium(12.0), 220.0, QUIET.lerp_to_gamma(TEXT, 0.3));
}
