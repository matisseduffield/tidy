//! The popup can be pulled to another size by its edges, without anything there that says so: only the pointer changes. It stays where it
//! is, right over its icon, so a side that's pulled takes the other one along. Two clicks on an edge bring back the size it came with.
//!
//! While it's pulled its window is as big as it can get, and only what's drawn in there changes. A window that grows to the top or the
//! left moves everything in it for a moment, and that would be seen with every picture.

use crate::{
    look::{ROOM, WIDTH},
    motion,
    platform::{self, Window},
    taskbar::{Aim, Screen},
};
use eframe::egui::{Context, CursorIcon, Id, InputState, PointerButton, Pos2, Rect, Sense, Ui, Vec2, pos2};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
};

/// How far the edge reaches beyond what's seen of it, and into it.
const OUT: f32 = 6.0;
const IN: f32 = 4.0;
/// From a corner it goes both ways.
const CORNER: f32 = 16.0;
/// The pointer may move this far before it counts, in the screen's own dots.
const SHAKE: i32 = 3;
const FILE: &str = "popup-size.json";

/// How small and how big what's shown can be, without its shadow. The smallest is the size it has by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub least: Vec2,
    pub most: Vec2,
}

/// What someone pulled it to. What nobody pulled follows what's in it, as ever.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pulled {
    wide: Option<f32>,
    high: Option<f32>,
}

/// Which way an edge goes: -1 for the left side or the top, 1 for the right side or the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Debug)]
enum Doing {
    /// Held by the mouse: where that was, which edge, and how big everything was. Only once it has moved does the window grow.
    Held { way: Way, at: (i32, i32), size: Vec2, moves: bool },
    /// On its way back to the size it came with.
    Back { from: Vec2, to: Vec2 },
}

#[derive(Default)]
struct State {
    file: Option<PathBuf>,
    pulled: Pulled,
    doing: Option<Doing>,
    /// The window as big as it gets, in the screen's own dots.
    big: Option<[i32; 4]>,
    /// It's over, and the window gets its own size before the next picture.
    ends: bool,
    /// What the window measures when nothing is pulled, and how wide it can get.
    size: (i32, i32),
    most: f32,
    /// The screen's.
    scale: f32,
}

thread_local! {
    /// The app and its window live on one thread.
    static STATE: RefCell<State> = RefCell::new(State { scale: 1.0, most: WIDTH, ..State::default() });
    static WIDE: Cell<f32> = const { Cell::new(WIDTH) };
}

/// Once, at the start: what it was pulled to the last time.
pub fn remember(folder: &Path) {
    let file = folder.join(FILE);
    let pulled = std::fs::read_to_string(&file).map_or(Pulled::default(), |text| read(&text));
    STATE.with_borrow_mut(|state| (state.file, state.pulled) = (Some(file), pulled));
}

fn read(text: &str) -> Pulled {
    let number = |name: &str| {
        let rest = text.split_once(&format!("\"{name}\""))?.1.trim_start().strip_prefix(':')?.trim_start();
        let end = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
        rest[..end].parse::<u16>().ok().map(f32::from)
    };
    Pulled { wide: number("wide"), high: number("high") }
}

fn written(pulled: Pulled) -> String {
    let part = |name: &str, size: Option<f32>| size.map_or(format!("\"{name}\": null"), |size| format!("\"{name}\": {}", size.round() as u16));
    format!("{{ {}, {} }}\n", part("wide", pulled.wide), part("high", pulled.high))
}

fn keep(state: &State) {
    let Some(file) = state.file.as_ref().filter(|_| !platform::is_aside()) else { return };
    if state.pulled == Pulled::default() {
        let _ = std::fs::remove_file(file);
    } else if let Some(folder) = file.parent() {
        // Only a size: if it can't be written, the popup is as it always was the next time.
        let _ = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(file, written(state.pulled)));
    }
}

/// For tests and pictures: as if someone had pulled it to that.
pub fn pull_to(wide: Option<f32>, high: Option<f32>) {
    STATE.with_borrow_mut(|state| state.pulled = Pulled { wide, high });
}

/// Back to the size it came with, as when a setting says how big it should be.
pub fn forget() {
    STATE.with_borrow_mut(|state| {
        if state.pulled != Pulled::default() {
            state.pulled = Pulled::default();
            keep(state);
        }
    });
}

/// Whether someone pulled it higher than it is by itself. What's in it may spread out then.
pub fn is_high() -> bool {
    STATE.with_borrow(|state| state.pulled.high.is_some())
}

/// How wide the sheet is that's drawn just now. Everything in it goes by that.
pub fn wide() -> f32 {
    WIDE.get()
}

/// At the start of each picture. `most` is how wide the popup's main page can get.
pub fn begin(ctx: &Context, most: f32) {
    STATE.with_borrow_mut(|state| {
        (state.scale, state.most) = (ctx.pixels_per_point(), most);
        if let Some(Doing::Back { from, to }) = state.doing {
            state.pulled = match motion::run(ctx, going(), motion::SMOOTH) {
                Some(gone) => {
                    let now = from + (to - from) * motion::ease(gone / motion::SMOOTH);
                    Pulled { wide: Some(now.x), high: Some(now.y) }
                }
                None => {
                    (state.doing, state.ends) = (None, true);
                    Pulled::default()
                }
            };
        }
    });
    WIDE.set(across());
}

/// How wide the popup is pulled, as far as there's room for that.
pub fn across() -> f32 {
    let (wide, most, scale) = STATE.with_borrow(|state| (state.pulled.wide, state.most, state.scale));
    wide.map_or(WIDTH, |wide| wide.min(most).min(free().0 / scale).max(WIDTH))
}

/// For a page that's always as wide as it came.
pub fn plain() {
    WIDE.set(WIDTH);
}

/// How high the sheet is: what it was pulled to, between these two and as far as there's room for it. By itself it's `least`.
pub fn high(least: f32, most: f32) -> f32 {
    let (high, scale) = STATE.with_borrow(|state| (state.pulled.high, state.scale));
    high.map_or(least, |high| high.min(most).min(free().1 / scale).max(least))
}

/// How wide and high it can get where it is, in the screen's own dots.
fn free() -> (f32, f32) {
    platform::stand().map_or((f32::INFINITY, f32::INFINITY), |(screen, aim)| {
        ((screen.work.right - screen.work.left - 2 * screen.gap) as f32, screen.free(&aim) as f32)
    })
}

/// Whether it's being pulled, or on its way back.
pub fn busy() -> bool {
    STATE.with_borrow(|state| state.doing.is_some_and(|doing| !matches!(doing, Doing::Held { moves: false, .. })) || state.ends)
}

/// It's closing, so whoever held it holds nothing any more.
pub fn let_go() {
    STATE.with_borrow_mut(|state| {
        if state.doing.take().is_some() {
            keep(state);
        }
        (state.big, state.ends) = (None, false);
    });
}

/// Where the upper left corner of what's drawn is in the window, that being `size` with its shadow. Usually it fills the window.
pub fn corner(ctx: &Context, size: Vec2) -> Option<Pos2> {
    let scale = ctx.pixels_per_point();
    let big = STATE.with_borrow(|state| state.big)?;
    let (screen, aim) = platform::stand()?;
    let (x, y) = screen.put(&aim, dots(size, scale));
    Some(pos2((x - big[0]) as f32, (y - big[1]) as f32) / scale)
}

fn dots(size: Vec2, scale: f32) -> (i32, i32) {
    let size = (size * scale).round();
    (size.x as i32, size.y as i32)
}

/// The edge that's there, if the pointer is on one.
fn way_at(sheet: Rect, at: Pos2) -> Option<Way> {
    if !sheet.expand(OUT).contains(at) || sheet.shrink(IN).contains(at) {
        return None;
    }
    let corner = CORNER;
    let side = |at: f32, low: f32, high: f32, far: f32| if at < low + far { -1 } else if at > high - far { 1 } else { 0 };
    let near = (side(at.x, sheet.left(), sheet.right(), IN), side(at.y, sheet.top(), sheet.bottom(), IN));
    // Close to the end of an edge it's the corner.
    let x = if near.1 != 0 { side(at.x, sheet.left(), sheet.right(), corner) } else { near.0 };
    let y = if near.0 != 0 { side(at.y, sheet.top(), sheet.bottom(), corner) } else { near.1 };
    Some(Way { x, y })
}

/// Only the ways it can go: not down through the bar, and not where the screen ends.
fn can(way: Way, screen: &Screen, aim: &Aim, size: (i32, i32)) -> Option<Way> {
    let edge = |w: i32| {
        let x = screen.put(aim, (w, size.1)).0;
        if way.x < 0 { x } else { x + w }
    };
    let x = if way.x != 0 && edge(size.0 + 40) != edge(size.0) { way.x } else { 0 };
    let y = if way.y == if aim.hangs { 1 } else { -1 } { way.y } else { 0 };
    (x != 0 || y != 0).then_some(Way { x, y })
}

/// How wide the window is once that side is as far along as the mouse took it. Over the middle of the icon the other side goes along,
/// until that's at the end of the screen.
fn wide_for(way: i32, screen: &Screen, aim: &Aim, from: i32, by: i32) -> i32 {
    let edge = |w: i32| {
        let x = screen.put(aim, (w, 0)).0;
        if way < 0 { -x } else { x + w }
    };
    let want = edge(from) + by * way;
    // Further out with every dot it gets wider, or not at all.
    let (mut low, mut high) = (0, from + 2 * by.abs() + 2);
    while low < high {
        let mid = (low + high) / 2;
        if edge(mid) < want { low = mid + 1 } else { high = mid }
    }
    low
}

/// The edge that's there and can be pulled.
fn edge(sheet: Rect, at: Pos2, scale: f32) -> Option<Way> {
    let way = way_at(sheet, at)?;
    let (screen, aim) = platform::stand()?;
    can(way, &screen, &aim, dots(sheet.size() + Vec2::splat(2.0 * ROOM), scale))
}

/// Whether a press there is meant for the edge. A press beside the popup otherwise closes it.
/// Asked while the app looks at its input, so it's handed that: looking twice at the same time may never end.
pub fn holds(i: &InputState, sheet: Rect, at: Pos2) -> bool {
    // On a busy PC it has gone on by the time anyone looks.
    let at = i.pointer.press_origin().unwrap_or(at);
    busy() || edge(sheet, at, i.pixels_per_point).is_some()
}

/// The edges, after everything else on the sheet, as they're over all of it. `limits` are those of the page that's shown, and `taken`
/// says whether something else is there.
pub fn edges(ui: &Ui, sheet: Rect, limits: Limits, taken: impl Fn(Pos2) -> bool) {
    let (ctx, scale) = (ui.ctx(), ui.ctx().pixels_per_point());
    let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    // On a busy PC it has gone on by the time anyone looks where it was pressed.
    let origin = ctx.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_pressed())).unwrap_or(pointer);
    let doing = STATE.with_borrow(|state| state.doing);
    let (pressed, down, twice) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.any_down(), i.pointer.button_double_clicked(PointerButton::Primary)));
    let way = match doing {
        Some(Doing::Held { way, .. }) => way,
        Some(Doing::Back { .. }) => return,
        // What's held elsewhere goes on past it.
        None if down && !pressed || taken(origin) => return,
        None => match edge(sheet, origin, scale) {
            Some(way) => way,
            None => return,
        },
    };
    // So that nothing under it is pointed at or pressed.
    ui.interact(Rect::from_center_size(pointer, Vec2::splat(2.0)), Id::unique("the popup's edge"), Sense::click_and_drag());
    ctx.set_cursor_icon(match (way.x, way.y) {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (x, y) if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    });
    let (Some(mouse), Some((screen, aim))) = (platform::pointer_at(), platform::stand()) else { return };
    STATE.with_borrow_mut(|state| {
        match &mut state.doing {
            _ if twice => {
                state.pulled = Pulled::default();
                keep(state);
                if sheet.size() != limits.least {
                    state.doing = Some(Doing::Back { from: sheet.size(), to: limits.least });
                    motion::begin(ctx, going());
                } else {
                    state.doing = None;
                }
            }
            None if pressed => {
                let gone = (pointer - origin) * scale;
                let at = (mouse.0 - gone.x.round() as i32, mouse.1 - gone.y.round() as i32);
                state.doing = Some(Doing::Held { way, at, size: sheet.size(), moves: false });
                ctx.request_repaint();
            }
            Some(Doing::Held { at, size, moves, .. }) if down => {
                let by = (mouse.0 - at.0, mouse.1 - at.1);
                if !*moves && by.0.abs().max(by.1.abs()) < SHAKE {
                    return;
                }
                *moves = true;
                if way.x != 0 {
                    let wide = wide_for(way.x, &screen, &aim, dots(*size + Vec2::splat(2.0 * ROOM), scale).0, by.0);
                    state.pulled.wide = Some((wide as f32 / scale - 2.0 * ROOM).clamp(limits.least.x, limits.most.x));
                }
                if way.y != 0 {
                    state.pulled.high = Some((size.y + (by.1 * way.y) as f32 / scale).clamp(limits.least.y, limits.most.y));
                }
                ctx.request_repaint();
            }
            Some(Doing::Held { moves, .. }) => {
                let moved = *moves;
                state.doing = None;
                if moved {
                    // Pulled all the way back it's as it came, and follows what's in it again.
                    if way.x != 0 && state.pulled.wide.is_some_and(|wide| wide <= limits.least.x + 1.0) {
                        state.pulled.wide = None;
                    }
                    if way.y != 0 && state.pulled.high.is_some_and(|high| high <= limits.least.y + 1.0) {
                        state.pulled.high = None;
                    }
                    keep(state);
                    state.ends = true;
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
    });
}

fn going() -> Id {
    Id::unique("the popup's size")
}

/// Gives the window its size, shadow and all that's over the sheet included, in the screen's own dots.
pub fn place(window: Window, size: (i32, i32)) {
    // On Linux the window itself follows the mouse: nothing there tells the app right before a picture.
    STATE.with_borrow_mut(|state| (state.size, state.ends) = (size, state.ends && cfg!(windows)));
    if !busy() || cfg!(target_os = "linux") {
        window.place(Some(size));
    }
}

/// Just before each picture. What changes about the window is done together with the picture that goes with it. True if it was.
#[cfg(windows)]
pub(crate) fn before(ctx: &Context) -> bool {
    if !busy() {
        return false;
    }
    let Some((screen, aim)) = platform::stand() else { return false };
    let rect = |size: (i32, i32)| {
        let (x, y) = screen.put(&aim, size);
        [x, y, size.0, size.1]
    };
    let to = STATE.with_borrow_mut(|state| {
        if state.ends {
            (state.ends, state.big) = (false, None);
            Some(rect(state.size))
        } else if state.big.is_none() {
            // As high as there's room for, as what's in it may come and go meanwhile.
            let wide = (((state.most + 2.0 * ROOM) * state.scale).round() as i32).min(screen.work.right - screen.work.left - 2 * screen.gap + 2 * screen.room);
            state.big = Some(rect((wide.max(state.size.0), (screen.free(&aim) + 2 * screen.room).max(state.size.1))));
            state.big
        } else {
            None
        }
    });
    let Some(to) = to else { return false };
    // Windows tells the window at once, and whoever hears of it may ask about the size.
    platform::put_at(to);
    ctx.request_repaint();
    true
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::RECT;

    const SHEET: Rect = Rect { min: Pos2 { x: 28.0, y: 28.0 }, max: Pos2 { x: 332.0, y: 428.0 } };
    const SIZE: (i32, i32) = (360, 456);

    /// A screen of 2560 x 1440 at 100% with Windows' own bar at the bottom, and a popup over an icon whose middle is at `x`.
    fn over(x: i32) -> (Screen, Aim) {
        let screen = Screen { work: RECT { left: 0, top: 0, right: 2560, bottom: 1392 }, whole: RECT { left: 0, top: 0, right: 2560, bottom: 1440 }, gap: 8, room: 28, own: true };
        (screen, Aim { x, middle: true, edge: 1384, hangs: false })
    }

    fn way(x: i32, y: i32) -> Option<Way> {
        Some(Way { x, y })
    }

    #[test]
    fn an_edge_is_found_on_the_edge_only() {
        let at = |x, y| way_at(SHEET, pos2(x, y));
        assert_eq!((at(28.0, 200.0), at(332.0, 200.0)), (way(-1, 0), way(1, 0)));
        assert_eq!((at(180.0, 28.0), at(180.0, 428.0)), (way(0, -1), way(0, 1)));
        // A little beside it counts too, and what's in the sheet or further away doesn't.
        assert_eq!((at(23.0, 200.0), at(31.0, 200.0)), (way(-1, 0), way(-1, 0)));
        assert_eq!((at(33.0, 200.0), at(20.0, 200.0), at(180.0, 200.0)), (None, None, None));
        // Near its end it's the corner, from both sides.
        assert_eq!((at(28.0, 40.0), at(40.0, 28.0), at(320.0, 28.0)), (way(-1, -1), way(-1, -1), way(1, -1)));
    }

    #[test]
    fn it_only_goes_where_there_is_room() {
        // Over the middle both sides go, and up. Never down through the bar.
        let (screen, aim) = over(1280);
        let to = |x, y| can(Way { x, y }, &screen, &aim, SIZE);
        assert_eq!((to(-1, 0), to(1, 0), to(0, -1), to(0, 1)), (way(-1, 0), way(1, 0), way(0, -1), None));
        assert_eq!(to(-1, 1), way(-1, 0), "a lower corner is a side");
        // At the right end of the screen the right side can't go further.
        let (screen, aim) = over(2500);
        let to = |x, y| can(Way { x, y }, &screen, &aim, SIZE);
        assert_eq!((to(-1, 0), to(1, 0), to(1, -1)), (way(-1, 0), None, way(0, -1)));
        // Under a bar at the top it's the other way round.
        let aim = Aim { x: 1280, middle: true, edge: 56, hangs: true };
        assert_eq!((can(Way { x: 0, y: 1 }, &screen, &aim, SIZE), can(Way { x: 0, y: -1 }, &screen, &aim, SIZE)), (way(0, 1), None));
    }

    #[test]
    fn the_edge_stays_under_the_mouse() {
        for (x, twice) in [(1280, true), (2500, false)] {
            let (screen, aim) = over(x);
            let left = |w| screen.put(&aim, (w, 0)).0;
            for by in [-120, -37, -4, 30] {
                let wide = wide_for(-1, &screen, &aim, 360, by);
                assert!((left(wide) - left(360) - by).abs() <= 1, "pulled by {by} over {x} the side went by {}", left(wide) - left(360));
                assert!((wide - 360 + by * if twice { 2 } else { 1 }).abs() <= 1, "pulled by {by} over {x} it's {wide} wide");
            }
        }
        let (screen, aim) = over(1280);
        assert!((wide_for(1, &screen, &aim, 360, 50) - 460).abs() <= 1);
    }

    #[test]
    fn what_it_was_pulled_to_is_read_again() {
        for pulled in [Pulled { wide: Some(480.0), high: Some(612.0) }, Pulled { wide: Some(480.0), high: None }, Pulled { wide: None, high: Some(612.0) }] {
            assert_eq!(read(&written(pulled)), pulled);
        }
        for broken in ["", "{", "{ \"wide\": }", "{ \"wide\": -5, \"high\": \"big\" }", "{ \"wide\": 99999999 }"] {
            assert_eq!(read(broken), Pulled::default(), "{broken}");
        }
    }

    #[test]
    fn it_keeps_its_size_and_is_never_too_big_or_small() {
        let folder = std::env::temp_dir().join(format!("pulled-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        remember(&folder);
        // Nobody pulled it, so it's as it ever was.
        let ctx = Context::default();
        begin(&ctx, 600.0);
        assert_eq!((wide(), high(300.0, 500.0), is_high()), (WIDTH, 300.0, false));
        std::fs::write(folder.join(FILE), written(Pulled { wide: Some(5000.0), high: Some(5000.0) })).unwrap();
        remember(&folder);
        begin(&ctx, 600.0);
        assert_eq!((wide(), high(300.0, 500.0), is_high()), (600.0, 500.0, true));
        pull_to(Some(10.0), Some(10.0));
        begin(&ctx, 600.0);
        assert_eq!((wide(), high(300.0, 500.0)), (WIDTH, 300.0));
        // Back to how it came, nothing is left of it.
        forget();
        assert!(!folder.join(FILE).exists());
        assert_eq!(high(300.0, 500.0), 300.0);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
