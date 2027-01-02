//! What can go: how much of each kind, exactly which files, and which of those someone wants to go.

use super::*;
use closer_page::{ago, file_look, place};
use tidy::clean::{Item, Packed, Pile};
use window::{CLEAR, EDGE, Panel, TOP, hero, rolled, title};

const CAP: f32 = 34.0;
const TALL: f32 = 52.0;
/// This many take no room worth the trouble.
const FEW: usize = if cfg!(test) { 0 } else { 1000 };

/// How much of one kind there is, and how much of that goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    /// Old enough to go by itself.
    pub offered: u64,
    /// Also counting what's too new for that.
    pub whole: u64,
    pub going: u64,
    /// Whether some of what's offered was unpicked.
    pub part: bool,
}

/// What this remembers between two frames.
#[derive(Default)]
pub struct Sweep {
    /// What was picked by hand, of a kind that isn't picked as a whole or that's too new to go by itself.
    pub also: HashSet<PathBuf>,
    shares: HashMap<Junk, Share>,
    /// Exactly what goes, for the button that's held.
    what: u64,
    /// The list that's shown: which pile and which item in it, first what's old enough and then the rest.
    rows: Option<(Junk, [Vec<(usize, usize)>; 2])>,
    /// What was open last, while it goes.
    last: Option<Junk>,
    /// The same heaps with less room, and whether that's being made. While nobody looks, only this is kept.
    pub packed: (Option<Packed>, bool),
}

fn short(junk: Junk) -> &'static str { ["Bin", "Temporary", "Reports", "Leftovers", "Downloads", "Zips"][junk as usize] }

/// The folders something is in.
fn above(path: &Path) -> Vec<String> {
    let mut parts: Vec<String> = path.components().filter_map(|part| if let std::path::Component::Normal(name) = part { Some(name.to_string_lossy().into_owned()) } else { None }).filter(|name| !name.ends_with(':')).collect();
    parts.pop();
    parts
}

/// The tick, or a line in its place if only some of it is picked.
pub(super) fn some_tick(ctx: &egui::Context, painter: &Painter, middle: Pos2, size: f32, id: Id, on: bool, part: bool) {
    let half = motion::turn(ctx, id.with("part"), on && part, motion::QUICK);
    if half == 0.0 { return tick(ctx, painter, middle, size, id, on) }
    let mut whole = painter.clone();
    whole.multiply_opacity(1.0 - half);
    tick(ctx, &whole, middle, size, id, on);
    painter.circle_filled(middle, size / 2.0, BLUE.gamma_multiply(half));
    painter.rect_filled(Rect::from_center_size(middle, vec2(size * 0.44 * half, 2.3)), round(1.1), Color32::WHITE.gamma_multiply(half));
}

impl App {
    // ------------------------------------------------------------ what goes

    pub(super) fn share(&self, junk: Junk) -> Share { self.sweep.shares.get(&junk).copied().unwrap_or_default() }

    /// Whether this one goes. What's too new never goes along with the rest.
    fn goes(&self, junk: Junk, item: &Item, fresh: bool) -> bool {
        if !fresh && self.picked.contains(&junk) { !self.prefs.stays.contains(&item.path) } else { self.sweep.also.contains(&item.path) }
    }

    /// Adds up what goes. Needed after anything about it changed.
    pub(super) fn weigh_up(&mut self) {
        self.unpack_heaps();
        let (mut shares, mut what) = (HashMap::new(), 0u64);
        for heap in self.heaps.iter() {
            let mut share = Share { offered: heap.size, ..Share::default() };
            for (item, fresh) in heap.items() {
                share.whole += item.size;
                if self.goes(heap.junk, item, fresh) {
                    share.going += item.size;
                    what = what.wrapping_add(held_for((heap.junk, item.path.as_os_str(), item.size, item.at)));
                } else if !fresh { share.part = true }
            }
            shares.insert(heap.junk, share);
        }
        (self.sweep.shares, self.sweep.what) = (shares, what);
        if !self.open { self.pack_heaps() }
    }

    // How much there is and what of it goes is known without the lists. With them, there can be tens of thousands of names in the way.

    /// Nobody looks at the lists now, so they can take less room. Looking for all of it again can take seconds, and unpacking takes a blink.
    pub(super) fn pack_heaps(&mut self) {
        if self.sweep.packed.0.is_some() {
            if self.heaps.iter().flat_map(Heap::items).next().is_some() {
                self.heaps = self.heaps.iter().map(|heap| Heap { junk: heap.junk, size: heap.size, piles: heap.piles.iter().map(|pile| Pile { place: pile.place.clone(), files: vec![], ..*pile }).collect() }).collect::<Vec<_>>().into();
            }
            self.sweep.rows = None;
        } else if self.heaps.iter().flat_map(Heap::items).nth(FEW).is_some() && !std::mem::replace(&mut self.sweep.packed.1, true) {
            let heaps = self.heaps.clone();
            self.aside(move |_| {
                let packed = Packed::of(heaps.iter().flat_map(|heap| &heap.piles));
                News::PackedHeaps(heaps, packed)
            });
        }
    }

    pub(super) fn packed_heaps(&mut self, heaps: Arc<Vec<Heap>>, packed: Option<Packed>) {
        self.sweep.packed.1 = false;
        // Others may have come meanwhile.
        let same = Arc::ptr_eq(&heaps, &self.heaps);
        // One that can't be packed never will be.
        let done = same && packed.is_none();
        if same { self.sweep.packed.0 = packed }
        drop(heaps);
        if !self.open && !done {
            self.pack_heaps();
            self.machine.rest();
        }
    }

    /// The lists, if only the packed ones are there. None in it if they can't be unpacked.
    fn unpacked(&self) -> Option<Option<Vec<Heap>>> {
        let packed = self.sweep.packed.0.as_ref().filter(|_| self.heaps.iter().flat_map(Heap::items).next().is_none())?;
        Some(packed.open().map(|files| {
            let mut files = files.into_iter();
            let mut filled = |pile: &Pile| Pile { place: pile.place.clone(), files: files.next().unwrap_or_default(), ..*pile };
            self.heaps.iter().map(|heap| Heap { junk: heap.junk, size: heap.size, piles: heap.piles.iter().map(&mut filled).collect() }).collect()
        }))
    }

    /// Has to come before anything that needs to know what's in them.
    pub(super) fn unpack_heaps(&mut self) {
        match self.unpacked() {
            None => {}
            Some(Some(heaps)) => self.heaps = heaps.into(),
            Some(None) => {
                self.forget_heaps();
                self.known.0 = false;
                self.refresh(true);
            }
        }
    }

    /// The lists as they are, packed or not.
    #[cfg(test)]
    pub(super) fn lists(&self) -> Vec<Heap> { self.unpacked().map_or_else(|| self.heaps.to_vec(), Option::unwrap) }

    /// Until it's known again, nothing can be cleared.
    pub(super) fn forget_heaps(&mut self) { (self.heaps, self.sweep.packed.0, self.sweep.rows) = (Default::default(), None, None) }

    /// What can go was looked for again.
    pub(super) fn take_heaps(&mut self, heaps: Vec<Heap>) {
        (self.heaps, self.sweep.packed.0, self.sweep.rows) = (heaps.into(), None, None);
        // Most of what was unpicked went by itself long ago.
        if self.prefs.stays.len() > 500 {
            let there: HashSet<&PathBuf> = self.heaps.iter().flat_map(Heap::items).map(|(item, _)| &item.path).collect();
            self.prefs.stays.retain(|path| there.contains(path));
            self.keep_prefs();
        }
        self.weigh_up();
    }

    /// Exactly what goes of each kind, and nothing else.
    pub(super) fn going(&self) -> Vec<Heap> {
        let unpacked = self.unpacked().flatten();
        unpacked.as_ref().unwrap_or(&self.heaps).iter().filter(|heap| self.is_picked(heap.junk)).map(|heap| {
            let piles = heap.piles.iter().map(|pile| Pile { files: pile.files.iter().filter(|item| self.goes(heap.junk, item, pile.fresh)).cloned().collect(), place: pile.place.clone(), ..*pile });
            let piles: Vec<_> = piles.filter(|pile| !pile.files.is_empty()).collect();
            Heap { junk: heap.junk, size: piles.iter().map(Pile::total).sum(), piles }
        }).collect()
    }

    /// What's picked right now, for the button that's held to clear it.
    pub(super) fn held_heaps(&self) -> u64 { self.sweep.what }

    /// Picks a whole kind, or none of it. What was unpicked by hand stays that way. False if there's nothing that may go by itself.
    pub(super) fn flip_junk(&mut self, junk: Junk) -> bool {
        let share = self.share(junk);
        if share.going == 0 && share.offered == 0 { return false }
        self.unpack_heaps();
        let all: Vec<PathBuf> = self.heaps.iter().filter(|heap| heap.junk == junk).flat_map(Heap::items).map(|(item, _)| item.path.clone()).collect();
        all.iter().for_each(|path| { self.sweep.also.remove(path); });
        if share.going > 0 {
            self.picked.remove(&junk);
        } else {
            self.picked.insert(junk);
            self.weigh_up();
            // Nothing's left of it, so someone wants all of it after all.
            if self.share(junk).going == 0 {
                all.iter().for_each(|path| { self.prefs.stays.remove(path); });
                self.keep_prefs();
            }
        }
        self.weigh_up();
        self.sound(Sound::Tick);
        true
    }

    fn flip_item(&mut self, junk: Junk, path: PathBuf, fresh: bool) {
        if !fresh && self.picked.contains(&junk) {
            if !self.prefs.stays.remove(&path) { self.prefs.stays.insert(path); }
            self.keep_prefs();
        } else if !self.sweep.also.remove(&path) {
            if self.prefs.stays.remove(&path) { self.keep_prefs() }
            self.sweep.also.insert(path);
        }
        self.weigh_up();
        self.sound(Sound::Tick);
    }

    // ------------------------------------------------------------ the page

    /// Opens the list of one kind, or puts it away again.
    pub(super) fn see_junk(&mut self, junk: Option<Junk>) {
        let ctx = self.ctx.clone();
        let Some(panel) = &mut self.panel else { return };
        if panel.junk == junk { return }
        (panel.junk, panel.scroll) = (junk, 0.0);
        motion::jump(&ctx, rolled(), 0.0);
        self.sound(Sound::Page);
    }

    pub(super) fn clean_page(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        // Once all of it went, there's nothing to show any more.
        if self.known.0 && !self.clearing && let Some(panel) = &mut self.panel && panel.junk.is_some_and(|junk| self.sweep.shares.get(&junk).is_none_or(|share| share.whole == 0)) { panel.junk = None }
        let open = self.panel.as_ref().and_then(|panel: &Panel| panel.junk);
        match open {
            None => title(ui, room, "Clean up"),
            Some(junk) => {
                if icon_button(ui, pos2(room.left() + 10.0, 33.0), 30.0, Icon::Left, "Back").clicked() { self.see_junk(None) }
                write(ui.painter(), pos2(room.left() + 34.0, 33.0), junk.name(), bold(20.0), 230.0, TEXT);
            }
        }
        let card = self.clean_hero(ui, room);
        let below = Rect::from_min_max(pos2(room.left(), card.bottom() + 12.0), pos2(room.right(), WINDOW.y - EDGE));
        // First the ones go and then the others come, or they'd run through each other.
        let gone = motion::turn(&ctx, Id::unique("clean list"), open.is_some(), motion::SMOOTH);
        if gone < 0.5 { self.big_tiles(ui, below, 1.0 - 2.0 * gone) }
        if gone > 0.5 || open.is_some() {
            if open.is_some() { self.sweep.last = open }
            let Some(junk) = self.sweep.last else { return };
            let there = (2.0 * gone - 1.0).max(0.0);
            let row = below.with_max_y(below.top() + 88.0);
            self.small_tiles(ui, row, junk, there);
            self.items(ui, below.with_min_y(row.bottom() + 12.0), junk, there);
        }
    }

    /// The green card on top, with the button that's held.
    fn clean_hero(&mut self, ui: &egui::Ui, room: Rect) -> Rect {
        let ctx = ui.ctx().clone();
        let size = self.picked_size();
        let (words, below) = match () {
            () if self.clearing => ("Clearing".to_owned(), "This can take a moment"),
            () if !self.known.0 => ("Looking".into(), "This can take a moment"),
            () if size > 0 => (format!("{} picked", kinds::size(counting(&ctx, "picked", size))), self.what_goes()),
            () if self.heaps.iter().all(|heap| heap.size == 0) => ("All clean".into(), if self.sweep.shares.values().any(|share| share.whole > 0) { "What’s left is new" } else { "Nothing to clear" }),
            () => ("Nothing picked".into(), "Tick what can go"),
        };
        let card = hero(ui, room, Icon::Sparkles, LEAF, &words, below);
        debug_assert_eq!(card.top(), TOP);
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
        card
    }

    /// A press on the tick picks, and one anywhere else shows what's in it.
    fn pressed(&mut self, junk: Junk, tile: bool, ticked: bool) {
        if self.share(junk).whole == 0 || self.clearing { return }
        if ticked && self.flip_junk(junk) { return }
        if tile || ticked {
            let open = self.panel.as_ref().and_then(|panel| panel.junk);
            self.see_junk(if open == Some(junk) && !ticked { None } else { Some(junk) });
        }
    }

    fn how_much(&self, ctx: &egui::Context, junk: Junk) -> String {
        let share = self.share(junk);
        let size = |size: u64| kinds::size(counting(ctx, junk.name(), size));
        let over = match junk { Junk::Bin => self.prefs.bin_days, Junk::Temporary => self.prefs.rest_days.max(2), Junk::Downloads => self.prefs.old_days.max(30), _ => 0 };
        match () {
            () if !self.known.0 => String::new(),
            () if share.whole == 0 => "Nothing".into(),
            () if share.going > 0 && share.going != share.offered => format!("{} of {}", size(share.going), kinds::size(share.whole)),
            () if share.offered == 0 => format!("{}, all new", size(share.whole)),
            // There's more, but what's new may still be needed.
            () if over > 0 => format!("{}, over {} old", size(share.offered), settings::days(over)),
            () => size(share.offered),
        }
    }

    fn big_tiles(&mut self, ui: &egui::Ui, area: Rect, here: f32) {
        let ctx = ui.ctx().clone();
        const GAP: f32 = 12.0;
        let (wide, high) = ((area.width() - 2.0 * GAP) / 3.0, (area.height() - GAP) / 2.0);
        for (at, junk) in Junk::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2((at % 3) as f32 * (wide + GAP), (at / 3) as f32 * (high + GAP)), vec2(wide, high));
            let share = self.share(junk);
            let answer = press(ui, rect, Id::unique(("junk", junk)), junk.name());
            // Asked about after the tile, so that it's the one that's pressed.
            let corner = pos2(rect.right() - 26.0, rect.top() + 27.0);
            let mark = (share.whole > 0).then(|| press(ui, Rect::from_center_size(corner, Vec2::splat(44.0)), answer.id.with("pick"), &format!("Pick {}", junk.name())));
            let there = enter(self.entering, at + 1) * here;
            let rect = Rect::from_center_size(rect.center(), rect.size() * (0.93 + 0.07 * there));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(there);
            let painter = &painter;
            painter.rect_filled(rect, round(14.0), CARD);
            let on = share.going > 0;
            let (icon, colour) = junk_look(junk);
            // What's picked lights up in its own colour.
            let mut light = painter.clone();
            light.multiply_opacity(0.42 * motion::turn(&ctx, answer.id.with("light"), on, motion::SMOOTH));
            coloured(&light, rect, 14.0, colour);
            if share.whole > 0 { glow(painter, rect, 14.0, 13, near(&ctx, &answer)) }
            focused(painter, rect, 14.0, &answer);
            let bright = motion::turn(&ctx, answer.id.with("on"), share.whole > 0, motion::SMOOTH);
            let mut inside = painter.clone();
            inside.multiply_opacity(0.45 + 0.55 * bright);
            sign(&inside, rect.min + vec2(37.0, 37.0), icon, 26.0, ICON);
            write(&inside, rect.left_bottom() + vec2(16.0, -43.0), junk.name(), bold(14.5), wide - 30.0, TEXT);
            write(&inside, rect.left_bottom() + vec2(16.0, -22.0), &self.how_much(&ctx, junk), medium(13.0), wide - 30.0, QUIET);
            if let Some(mark) = &mark {
                glow_round(painter, corner, 17.0, near(&ctx, mark));
                some_tick(&ctx, painter, corner, 22.0, answer.id, on, share.part);
            }
            self.pressed(junk, answer.clicked(), mark.is_some_and(|mark| mark.clicked()));
        }
    }

    /// All six in a row, while one of them shows what's in it.
    fn small_tiles(&mut self, ui: &egui::Ui, area: Rect, open: Junk, here: f32) {
        let ctx = ui.ctx().clone();
        const GAP: f32 = 8.0;
        let wide = (area.width() - 5.0 * GAP) / 6.0;
        for (at, junk) in Junk::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(at as f32 * (wide + GAP), 0.0), vec2(wide, area.height()));
            let share = self.share(junk);
            let answer = press(ui, rect, Id::unique(("small junk", junk)), junk.name());
            let corner = rect.right_top() + vec2(-21.0, 23.0);
            let mark = (share.whole > 0).then(|| press(ui, Rect::from_center_size(corner, Vec2::splat(38.0)), answer.id.with("pick"), &format!("Pick {}", junk.name())));
            let rect = Rect::from_center_size(rect.center(), rect.size() * (0.93 + 0.07 * here));
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(here);
            let painter = &painter;
            painter.rect_filled(rect, round(12.0), CARD);
            let on = share.going > 0;
            let (icon, colour) = junk_look(junk);
            let mut light = painter.clone();
            light.multiply_opacity(0.42 * motion::turn(&ctx, answer.id.with("light"), on, motion::SMOOTH));
            coloured(&light, rect, 12.0, colour);
            if share.whole > 0 { glow(painter, rect, 12.0, 13, near(&ctx, &answer)) }
            let chosen = motion::turn(&ctx, answer.id.with("open"), junk == open, motion::QUICK);
            if chosen > 0.0 { painter.rect_stroke(rect.shrink(1.5 * (1.0 - chosen)), round(12.0), Stroke::new(2.0, white(215).gamma_multiply(chosen)), egui::StrokeKind::Inside); }
            focused(painter, rect, 12.0, &answer);
            let mut inside = painter.clone();
            inside.multiply_opacity(if share.whole > 0 { 1.0 } else { 0.45 });
            sign(&inside, rect.min + vec2(24.0, 23.0), icon, 18.0, ICON);
            write(&inside, rect.left_bottom() + vec2(12.0, -35.0), short(junk), bold(12.5), wide - 20.0, TEXT);
            let size = if share.going > 0 { share.going } else if share.offered > 0 { share.offered } else { share.whole };
            let words = if size == 0 { "Nothing".into() } else { kinds::size(counting(&ctx, short(junk), size)) };
            write(&inside, rect.left_bottom() + vec2(12.0, -18.0), &words, medium(12.0), wide - 20.0, QUIET);
            if let Some(mark) = &mark {
                glow_round(painter, corner, 14.0, near(&ctx, mark));
                some_tick(&ctx, painter, corner, 18.0, answer.id, on, share.part);
            }
            self.pressed(junk, answer.clicked(), mark.is_some_and(|mark| mark.clicked()));
        }
    }

    /// Every one of them with a tick, the biggest first. What's too new to go by itself comes below.
    fn items(&mut self, ui: &egui::Ui, list: Rect, junk: Junk, here: f32) {
        self.unpack_heaps();
        let list = list.translate(vec2(0.0, motion::near(ui.ctx(), 12.0 * (1.0 - here))));
        let mut page = part(ui, list.expand2(vec2(14.0, 0.0)));
        page.multiply_opacity(here);
        let ui = &page;
        card(ui.painter(), list);
        let Some(heap) = self.heaps.iter().position(|heap| heap.junk == junk) else { return };
        if self.sweep.rows.as_ref().is_none_or(|(which, _)| *which != junk) {
            let piles = &self.heaps[heap].piles;
            let of = |fresh: bool| {
                let mut all: Vec<(usize, usize)> = piles.iter().enumerate().filter(|(_, pile)| pile.fresh == fresh).flat_map(|(at, pile)| (0..pile.files.len()).map(move |item| (at, item))).collect();
                all.sort_by_key(|(pile, item)| { let item = &piles[*pile].files[*item]; (std::cmp::Reverse(item.size), item.known().as_os_str()) });
                all
            };
            self.sweep.rows = Some((junk, [of(false), of(true)]));
        }
        let Some((_, rows)) = self.sweep.rows.take() else { return };
        // Only the Recycle Bin has both.
        let caps = !rows[1].is_empty();
        let high = |part: &Vec<(usize, usize)>| if part.is_empty() { 0.0 } else { part.len() as f32 * TALL + if caps { CAP } else { 0.0 } };
        let all = rows.iter().map(high).sum::<f32>() + 10.0;
        let Some(panel) = &mut self.panel else { return };
        let at = roll(ui, rolled(), &mut panel.scroll, list, all, TALL);
        scroll_bar(ui.painter(), list.translate(vec2(12.0, 0.0)), all, at);
        let inside = part(ui, list);
        let (mut top, mut show, mut toggled) = (list.top() + 5.0 - at, None, None);
        for (fresh, part) in [(false, &rows[0]), (true, &rows[1])] {
            if part.is_empty() { continue }
            if caps {
                let days = settings::days(self.prefs.bin_days);
                let middle = top + CAP / 2.0 + 2.0;
                let words = if fresh { format!("Newer than {days}, stays") } else { format!("Over {days} ago") };
                write(inside.painter(), pos2(list.left() + 17.0, middle), &words, medium(12.5), 300.0, QUIET);
                let size = part.iter().map(|(pile, item)| self.heaps[heap].piles[*pile].files[*item].size).sum();
                write_to(inside.painter(), pos2(list.right() - 17.0, middle), &kinds::size(size), medium(12.5), 100.0, QUIET);
                top += CAP;
            }
            let first = ((list.top() - top) / TALL).floor().max(0.0) as usize;
            let last = (((list.bottom() - top) / TALL).ceil().max(0.0) as usize).min(part.len());
            for (nth, (pile, which)) in part.iter().enumerate().take(last).skip(first) {
                let item = &self.heaps[heap].piles[*pile].files[*which];
                let rect = Rect::from_min_size(pos2(list.left() + 5.0, top + nth as f32 * TALL + 1.0), vec2(list.width() - 10.0, TALL - 2.0));
                let id = Id::unique(("goes", &item.path));
                let known = item.known();
                let name = known.file_name().unwrap_or(known.as_os_str()).to_string_lossy();
                let answer = press(&inside, rect, id, &name);
                let painter = inside.painter();
                glow(painter, rect, 10.0, 14, near(ui.ctx(), &answer));
                focused(painter, rect, 10.0, &answer);
                let icon = if junk == Junk::Leftovers { Icon::Game } else if item.folder { Icon::Folder } else { file_look(&name, kinds::of_file(&name)) };
                sign(painter, rect.left_center() + vec2(27.0, 0.0), icon, 21.0, ICON);
                let left = rect.left_center() + vec2(54.0, 0.0);
                // Of games the folders are all the same, but for the drive.
                let whose = if junk == Junk::Leftovers { steam_on(known) } else { place(&above(known)) };
                let wide = rect.width() - 212.0;
                write(painter, left - vec2(0.0, 8.5), &name, bold(13.5), wide, TEXT);
                write(painter, left + vec2(0.0, 9.0), &format!("{}, {} {}", whose, if junk == Junk::Bin { "deleted" } else { "changed" }, ago(item.at, self.now())), medium(12.0), wide, QUIET);
                let end = rect.right_center() - vec2(14.0, 0.0);
                tick(ui.ctx(), painter, end - vec2(10.0, 0.0), 21.0, id, self.goes(junk, item, fresh));
                write_to(painter, end - vec2(34.0, 0.0), &kinds::size(item.size), medium(13.0), 80.0, QUIET.lerp_to_gamma(TEXT, 0.35));
                // In the Recycle Bin there's no folder to show it in.
                if junk != Junk::Bin && inside.rect_contains_pointer(rect) && icon_button(&inside, end - vec2(124.0, 0.0), 30.0, Icon::Folder, "Show in its folder").clicked() {
                    show = Some(item.path.clone());
                } else if answer.clicked() {
                    toggled = Some((item.path.clone(), fresh));
                }
            }
            top += part.len() as f32 * TALL;
        }
        self.sweep.rows = Some((junk, rows));
        if let Some(path) = show { self.machine.show(&path) }
        if let Some((path, fresh)) = toggled.filter(|_| !self.clearing && self.known.0) { self.flip_item(junk, path, fresh) }
    }
}

/// The highlight behind a tick.
fn glow_round(painter: &Painter, middle: Pos2, size: f32, at: f32) {
    if at > 0.0 { painter.circle_filled(middle, size * (0.6 + 0.4 * at), white(26).gamma_multiply(at)); }
}


/// Which drive that Steam folder is on.
fn steam_on(path: &std::path::Path) -> String {
    #[cfg(target_os = "linux")]
    if let Some(letter) = tidy::linux::letter_of(path) { return format!("Steam on {}", tidy::machine::called(letter)) }
    format!("Steam on {}:", path.to_string_lossy().trim_start_matches(r"\\?\").chars().next().unwrap_or('C'))
}
