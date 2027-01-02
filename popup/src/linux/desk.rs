//! What only the operating system can do, on Linux: the same file in every app. `platform` is what an app sees of it.
//!
//! The window runs through X11, also on Wayland: there no program may say where its window goes, and this one belongs beside its icon.
//! Nothing in here does anything until the app has said what it's called, so tests can use all of it without a screen.

use crate::screen::{Aim, RECT, Screen};
use arboard::Clipboard;
use eframe::egui::{self, ViewportCommand, ViewportId};
use ksni::blocking::{Handle, TrayMethods};
use std::{
    collections::HashMap,
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::{UnixListener, UnixStream}},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event as XEvent,
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, GrabMode, KeyButMask, MapState, ModMask, PropMode, StackMode},
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// What an app hears. Each has names of its own for these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Opened { menu: bool },
    /// It was started once more while it's running.
    Again,
    Shown,
    Closed,
    Beside,
    Middle,
    /// The icon was clicked twice in a row. Only for apps that said so, see `BIG` and `TWICE`.
    Twice,
    /// The big window is wanted rather than the popup.
    Big,
    Keys(usize),
    /// Another program has these.
    Refused(usize),
    Locked,
    /// The computer is awake again.
    Back,
    Due,
    Quit,
}

static NAME: OnceLock<&'static str> = OnceLock::new();

pub fn call_it(name: &'static str) {
    let _ = NAME.set(name);
    let _ = own_program();
    // For Kit, and for anyone who wonders. Nothing else of the program has begun yet.
    if std::env::args().nth(1).is_some_and(|word| word == "--version") {
        println!("{name} {}", version());
        std::process::exit(0);
    }
}

/// The app's own version, as it's written down one folder up.
pub fn version() -> &'static str {
    include_str!("../../../Cargo.toml").lines().find_map(|line| line.strip_prefix("version = \"")).map_or("", |rest| rest.trim_end_matches('"'))
}
pub fn name() -> &'static str {
    NAME.get().copied().unwrap_or("Popup")
}
/// Where this program is. It's looked up once, at the start: when a new version has taken its place the system calls it something else.
pub fn own_program() -> Option<&'static Path> {
    static OWN: OnceLock<Option<PathBuf>> = OnceLock::new();
    OWN.get_or_init(|| std::env::current_exe().ok()).as_deref()
}
/// Whether this is the app, and not its tests.
pub fn is_real() -> bool {
    NAME.get().is_some()
}

/// `<APP>_DIR` puts the files somewhere else, for testing.
pub fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os(format!("{}_DIR", name().to_uppercase())) {
        return folder.into();
    }
    if !is_real() {
        return std::env::temp_dir().join(format!("popup-elsewhere-{}", std::process::id()));
    }
    home("XDG_DATA_HOME", ".local/share").unwrap_or_else(|| ".".into()).join(name())
}

fn home(named: &str, usual: &str) -> Option<PathBuf> {
    std::env::var_os(named).map(PathBuf::from).filter(|path| path.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)))
}

pub fn documents() -> Option<PathBuf> {
    let said = Command::new("xdg-user-dir").arg("DOCUMENTS").stderr(Stdio::null()).output().ok().and_then(|said| String::from_utf8(said.stdout).ok()).map(|path| PathBuf::from(path.trim()));
    said.filter(|path| path.is_dir()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?)))
}

/// Between the window and what's seen of the popup.
static ROOM: AtomicI32 = AtomicI32::new(crate::look::ROOM as i32);
static CTX: OnceLock<egui::Context> = OnceLock::new();
static TELL: OnceLock<Box<dyn Fn(Heard) + Send + Sync>> = OnceLock::new();
static VISIBLE: AtomicBool = AtomicBool::new(false);
static SPREAD: AtomicBool = AtomicBool::new(false);
static CENTRED: AtomicBool = AtomicBool::new(false);
static MENU: AtomicBool = AtomicBool::new(false);
static FOCUSED: AtomicBool = AtomicBool::new(false);
static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static ANCHOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Where the window belongs, and since when.
static WANTED: Mutex<Option<((i32, i32), Instant)>> = Mutex::new(None);
static SIZE: Mutex<(i32, i32)> = Mutex::new((0, 0));
static ID: AtomicU32 = AtomicU32::new(0);
/// Away from the icon: where keys opened it, if that's wanted, and how high it would like to be there.
pub(crate) static SPOT: Mutex<Option<(i32, i32)>> = Mutex::new(None);
pub(crate) static AT_MOUSE: AtomicBool = AtomicBool::new(false);
pub(crate) static WISH: AtomicU32 = AtomicU32::new(400);
/// Who was in front when it was opened by keys.
pub(crate) static WAS: AtomicU32 = AtomicU32::new(0);
/// It fades away, and counts as closed already.
pub(crate) static LEAVING: AtomicBool = AtomicBool::new(false);
/// Whether the app does that by itself once it's told.
pub(crate) static FADES: AtomicBool = AtomicBool::new(false);
/// Whether it's a cover or a card now, which one of them, where it goes once it's drawn and whether it takes the focus, and who had that.
static ALONE: AtomicBool = AtomicBool::new(false);
static RESTS: AtomicBool = AtomicBool::new(false);
static COMES: Mutex<Option<((i32, i32), bool)>> = Mutex::new(None);
static BEFORE: AtomicU32 = AtomicU32::new(0);
/// Goes up each time it's opened or put away, so that what was meant for an earlier time does nothing.
static TIMES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn tell(what: Heard) {
    if let Some(tell) = TELL.get() {
        tell(what);
    }
}

fn command(command: ViewportCommand) {
    if let Some(ctx) = CTX.get() {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn scale() -> f32 {
    CTX.get().map_or(1.0, |ctx| ctx.pixels_per_point())
}

// ------------------------------------------------------------ the screen

pub(crate) struct X {
    pub(crate) line: RustConnection,
    pub(crate) root: u32,
}

pub(crate) fn x() -> Option<&'static X> {
    static X11: OnceLock<X> = OnceLock::new();
    if !is_real() {
        return None;
    }
    X11.get().or_else(|| {
        let (line, screen) = x11rb::connect(None).ok()?;
        let root = line.setup().roots[screen].root;
        let _ = X11.set(X { line, root });
        X11.get()
    })
}

/// Started along with the computer, it may be there before the screen is.
pub fn wait_for_screen() -> bool {
    let there = (0..40).any(|_| x().is_some() || { std::thread::sleep(Duration::from_millis(250)); false });
    // A desktop says how big things should be. One that doesn't shows all of them as they are, and working it out from how big a screen
    // claims to be would make ours alone twice as big.
    if std::env::var_os(SIZED).is_none() && x().is_some_and(|x| !x.says_how_big()) {
        // SAFETY: before the window's there, and nothing else of ours reads or changes these.
        unsafe { std::env::set_var(SIZED, "1") };
    }
    there
}
/// What the part that makes the window goes by first.
pub const SIZED: &str = "WINIT_X11_SCALE_FACTOR";

impl X {
    fn says_how_big(&self) -> bool {
        let read = |window: u32, name: &str| {
            let found = self.line.get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 1 << 16).ok()?.reply().ok()?.value;
            Some(found)
        };
        let has = |text: Option<Vec<u8>>, what: &[u8]| text.is_some_and(|text| text.windows(what.len()).any(|part| part == what));
        let keeper = self.atom("_XSETTINGS_S0").and_then(|name| Some(self.line.get_selection_owner(name).ok()?.reply().ok()?.owner)).filter(|window| *window != 0);
        has(keeper.and_then(|window| read(window, "_XSETTINGS_SETTINGS")), b"Xft/DPI") || has(read(self.root, "RESOURCE_MANAGER"), b"Xft.dpi")
    }

    pub(crate) fn atom(&self, name: &str) -> Option<u32> {
        Some(self.line.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    pub(crate) fn numbers(&self, window: u32, name: &str) -> Option<Vec<u32>> {
        let found = self.line.get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 64).ok()?.reply().ok()?;
        Some(found.value32()?.collect())
    }

    /// Asks whoever looks after the windows for something about ours.
    fn ask(&self, name: &str, data: [u32; 5]) {
        let (id, Some(kind)) = (ID.load(Relaxed), self.atom(name)) else { return };
        let _ = self.line.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ClientMessageEvent::new(32, id, kind, data));
        let _ = self.line.flush();
    }

    /// The popup stays out of the taskbar and over everything. The settings are an ordinary window.
    fn ordinary(&self, on: bool) {
        const STATES: [&str; 3] = ["_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER", "_NET_WM_STATE_ABOVE"];
        // Asking only counts for a window that's there. One that's still to come says it by itself.
        let id = ID.load(Relaxed);
        let away = self.line.get_window_attributes(id).ok().and_then(|asked| asked.reply().ok()).is_some_and(|now| now.map_state == MapState::UNMAPPED);
        if let (true, Some(all)) = (away, self.atom("_NET_WM_STATE")) {
            let states: Vec<u32> = STATES.iter().filter(|_| !on).filter_map(|name| self.atom(name)).collect();
            let _ = self.line.change_property32(PropMode::REPLACE, id, all, AtomEnum::ATOM, &states);
            let _ = self.line.flush();
            return;
        }
        for name in STATES {
            if let Some(state) = self.atom(name) {
                self.ask("_NET_WM_STATE", [u32::from(!on), state, 0, 1, 0]);
            }
        }
    }

    /// How much around the popup is only its shadow. Without that said, all of the window is kept off the bar, and the popup would be that
    /// much further from it.
    fn shadow(&self, some: bool) {
        let (Some(name), id) = (self.atom("_GTK_FRAME_EXTENTS"), ID.load(Relaxed)) else { return };
        let room = if some { (ROOM.load(Relaxed) as f32 * scale()).round() as u32 } else { 0 };
        let _ = self.line.change_property32(PropMode::REPLACE, id, name, AtomEnum::CARDINAL, &[room; 4]);
        let _ = self.line.flush();
    }

    fn front(&self) {
        self.ask("_NET_ACTIVE_WINDOW", [2, x11rb::CURRENT_TIME, 0, 0, 0]);
    }

    /// Who has the focus now, if that's known.
    pub(crate) fn in_front(&self) -> Option<u32> {
        self.numbers(self.root, "_NET_ACTIVE_WINDOW")?.first().copied().filter(|id| *id != 0)
    }

    /// Whether a button of the mouse is down, somewhere beside our window.
    fn pressed_beside(&self) -> bool {
        let Some(at) = self.line.query_pointer(ID.load(Relaxed)).ok().and_then(|asked| asked.reply().ok()) else { return false };
        let size = *SIZE.lock().unwrap();
        let inside = (0..size.0).contains(&at.win_x.into()) && (0..size.1).contains(&at.win_y.into());
        !inside && at.mask & (KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3) != KeyButMask::default()
    }

    fn pointer(&self) -> Option<(i32, i32)> {
        let at = self.line.query_pointer(self.root).ok()?.reply().ok()?;
        Some((at.root_x.into(), at.root_y.into()))
    }

    /// The screen this is on, and how much of it bars leave free.
    fn screen(&self, at: Option<(i32, i32)>) -> Option<Screen> {
        let all = self.line.randr_get_monitors(self.root, true).ok()?.reply().ok()?.monitors;
        let edges = |m: &x11rb::protocol::randr::MonitorInfo| RECT { left: m.x.into(), top: m.y.into(), right: i32::from(m.x) + i32::from(m.width), bottom: i32::from(m.y) + i32::from(m.height) };
        let holds = |e: &RECT| at.is_some_and(|(x, y)| (e.left..e.right).contains(&x) && (e.top..e.bottom).contains(&y));
        let whole = all.iter().map(edges).find(holds).or_else(|| all.iter().find(|m| m.primary).or(all.first()).map(edges))?;
        let work = self.numbers(self.root, "_NET_WORKAREA").filter(|all| all.len() >= 4).map_or(whole, |all| {
            let [x, y, w, h] = [all[0], all[1], all[2], all[3]].map(|n| n as i32);
            RECT { left: whole.left.max(x), top: whole.top.max(y), right: whole.right.min(x + w), bottom: whole.bottom.min(y + h) }
        });
        // Nothing sensible was said.
        let work = if work.right - work.left < 200 || work.bottom - work.top < 200 { whole } else { work };
        let scale = scale();
        Some(Screen { work, whole, gap: (crate::screen::GAP * scale).round() as i32, room: (ROOM.load(Relaxed) as f32 * scale).round() as i32 })
    }

    fn place_of(&self) -> Option<(i32, i32)> {
        let at = self.line.translate_coordinates(ID.load(Relaxed), self.root, 0, 0).ok()?.reply().ok()?;
        Some((at.dst_x.into(), at.dst_y.into()))
    }

    fn put(&self, (x, y): (i32, i32)) {
        let _ = self.line.configure_window(ID.load(Relaxed), &ConfigureWindowAux::new().x(x).y(y).stack_mode(StackMode::ABOVE));
        let _ = self.line.flush();
    }
}


/// The screen the popup is on and where it goes there. Nothing where there's no screen.
pub fn stand() -> Option<(Screen, Aim)> {
    let screen = x()?.screen(SPOT.lock().unwrap().or_else(anchor).or_else(|| x()?.pointer()))?;
    let aim = (*SPOT.lock().unwrap()).map_or_else(|| screen.aim(anchor()), |spot| screen.aim_beside(spot, WISH.load(Relaxed) as i32));
    Some((screen, aim))
}
pub fn pointer_at() -> Option<(i32, i32)> {
    x()?.pointer()
}
/// How high the popup can be, and whether it hangs down from a bar along the top.
pub fn room() -> (i32, bool) {
    stand().map_or((852, false), |(screen, aim)| (screen.free(&aim), aim.hangs))
}
pub fn free_height() -> i32 {
    room().0
}
pub fn free_room() -> (i32, i32) {
    stand().map_or((1264, 852), |(screen, aim)| (screen.work.right - screen.work.left - 2 * screen.gap, screen.free(&aim)))
}
pub fn hangs() -> bool {
    room().1
}
pub fn screen_in_use() -> (i32, i32, i32, i32) {
    x().and_then(|x| x.screen(x.pointer())).map_or((0, 0, 1280, 720), |screen| (screen.whole.left, screen.whole.top, screen.whole.right - screen.whole.left, screen.whole.bottom - screen.whole.top))
}

// ------------------------------------------------------------ the window

#[derive(Clone, Copy)]
pub struct Window;

impl Window {
    pub fn of(cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if !is_real() {
            return Self;
        }
        let id = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
            Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
            _ => 0,
        };
        ID.store(id, Relaxed);
        let _ = CTX.set(cc.egui_ctx.clone());
        VISIBLE.store(true, Relaxed);
        Self.tell_bar();
        Self
    }

    pub fn id(self) -> u32 {
        ID.load(Relaxed)
    }

    /// Where its corner is.
    pub fn corner(self) -> Option<(i32, i32)> {
        x()?.place_of()
    }

    pub fn visible(self) -> bool {
        VISIBLE.load(Relaxed)
    }

    pub fn is_spread(self) -> bool {
        is_spread()
    }

    /// It's about to fade away. From now on it counts as closed.
    pub fn leave(self) {
        if VISIBLE.swap(false, Relaxed) {
            *HIDDEN_AT.lock().unwrap() = Some(Instant::now());
            LEAVING.store(true, Relaxed);
        }
    }

    /// It has faded away. Not if it was opened again meanwhile.
    pub fn gone(self) {
        if LEAVING.swap(false, Relaxed) {
            TIMES.fetch_add(1, Relaxed);
            command(ViewportCommand::Visible(false));
        }
    }

    pub fn hide(self) {
        LEAVING.store(false, Relaxed);
        if VISIBLE.swap(false, Relaxed) {
            *HIDDEN_AT.lock().unwrap() = Some(Instant::now());
        }
        TIMES.fetch_add(1, Relaxed);
        RESTS.store(false, Relaxed);
        *COMES.lock().unwrap() = None;
        self.give_back();
        command(ViewportCommand::Visible(false));
    }

    /// The first picture brings the window up by itself, and then this puts it away.
    pub fn hide_once_drawn(self) {
        self.hide();
    }

    /// Nothing on Linux keeps one window out of pictures.
    pub fn hide_from_capture(self, on: bool) -> bool {
        !on || !is_real()
    }

    /// Turns the popup into an ordinary window in the middle of the screen.
    pub fn spread(self) {
        self.tighten();
        SPREAD.store(true, Relaxed);
        CENTRED.store(false, Relaxed);
        *WANTED.lock().unwrap() = None;
        // The bar only looks at what kind of window it is when it appears.
        command(ViewportCommand::Visible(false));
        self.show();
    }

    /// Puts the settings away. What opens next is the popup.
    pub fn gather(self) {
        self.tighten();
        self.hide();
        SPREAD.store(false, Relaxed);
        *WANTED.lock().unwrap() = None;
        *SIZE.lock().unwrap() = (0, 0);
    }

    fn tighten(self) {
        if LOOSE.swap(false, Relaxed) {
            command(ViewportCommand::MinInnerSize(egui::vec2(1.0, 1.0)));
            command(ViewportCommand::Resizable(false));
            *SIZE.lock().unwrap() = (0, 0);
        }
    }

    /// The app's big window: an ordinary one, which can be pulled to any size down to `least`. It goes where it was the last time, or to the
    /// middle of the screen that's in use, `size` big. Both sizes are before scaling.
    pub(crate) fn loosen(self, last: Option<(i32, i32, i32, i32)>, size: (f32, f32), least: (f32, f32), minimised: bool) {
        LOOSE.store(true, Relaxed);
        SPREAD.store(true, Relaxed);
        CENTRED.store(true, Relaxed);
        *WANTED.lock().unwrap() = None;
        let scale = scale();
        command(ViewportCommand::Visible(false));
        command(ViewportCommand::Resizable(true));
        command(ViewportCommand::MinInnerSize(egui::vec2(least.0, least.1)));
        let work = x().and_then(|x| x.screen(last.map(|last| (last.0 + last.2 / 2, last.1 + last.3 / 2)).or_else(|| x.pointer()))).map(|screen| screen.work);
        let (mut w, mut h) = last.map_or(((size.0 * scale) as i32, (size.1 * scale) as i32), |last| (last.2, last.3));
        if let Some(work) = work {
            (w, h) = (w.min(work.right - work.left), h.min(work.bottom - work.top));
        }
        *SIZE.lock().unwrap() = (w, h);
        command(ViewportCommand::InnerSize(egui::vec2(w as f32, h as f32) / scale));
        self.show();
        if let Some(work) = work {
            // A screen may have gone since, so it's always all on one that's there.
            let at = last.map_or(((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2), |last| (last.0.clamp(work.left, work.right - w), last.1.clamp(work.top, work.bottom - h)));
            self.keep(at);
        }
        if minimised {
            command(ViewportCommand::Minimized(true));
        }
    }

    pub fn minimise(self) {
        command(ViewportCommand::Minimized(true));
    }

    pub fn minimised(self) -> bool {
        let Some(x) = x() else { return false };
        x.atom("_NET_WM_STATE_HIDDEN").zip(x.numbers(self.id(), "_NET_WM_STATE")).is_some_and(|(hidden, all)| all.contains(&hidden)) && self.visible()
    }

    /// Where it is and how big.
    pub(crate) fn whole(self) -> Option<(i32, i32, i32, i32)> {
        let x = x()?;
        let size = x.line.get_geometry(self.id()).ok()?.reply().ok()?;
        let (left, top) = x.place_of()?;
        Some((left, top, size.width.into(), size.height.into()))
    }

    /// How big the settings can be, in the screen's own dots.
    pub fn room(self) -> Option<(i32, i32)> {
        let x = x()?;
        let screen = x.screen(if CENTRED.load(Relaxed) { x.place_of() } else { x.pointer() })?;
        Some((screen.work.right - screen.work.left, screen.work.bottom - screen.work.top))
    }

    fn resize(self, size: (i32, i32)) {
        let mut now = SIZE.lock().unwrap();
        if *now != size {
            *now = size;
            let scale = scale();
            command(ViewportCommand::InnerSize(egui::vec2(size.0 as f32, size.1 as f32) / scale));
        }
    }

    /// Gives the settings their size, at first in the middle of the screen. After that they stay where they were dragged.
    pub fn centre(self, (w, h): (i32, i32)) {
        let Some(most) = self.room() else { return };
        let (w, h) = (w.min(most.0), h.min(most.1));
        self.resize((w, h));
        if CENTRED.swap(true, Relaxed) {
            return;
        }
        let Some(work) = x().and_then(|x| x.screen(x.pointer())).map(|screen| screen.work) else { return };
        self.keep(((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2));
    }

    /// Covers and cards are put there by the app itself. Whoever looks after the windows would give them the focus, or a place of its own.
    fn alone(self, on: bool) {
        ALONE.store(on, Relaxed);
        let Some(x) = x() else { return };
        let how = x11rb::protocol::xproto::ChangeWindowAttributesAux::new().override_redirect(u32::from(on));
        let _ = x.line.change_window_attributes(self.id(), &how);
        let _ = x.line.flush();
    }

    /// Brings it up somewhere that nobody sees, so that it can be drawn. `uncover` puts it where it belongs.
    fn aside(self, at: (i32, i32), size: (i32, i32), takes: bool) {
        self.alone(true);
        *COMES.lock().unwrap() = Some((at, takes));
        *WANTED.lock().unwrap() = None;
        self.resize(size);
        VISIBLE.store(true, Relaxed);
        TIMES.fetch_add(1, Relaxed);
        command(ViewportCommand::Visible(false));
        command(ViewportCommand::Visible(true));
        self.keep((-size.0 - 200, -size.1 - 200));
    }

    /// Lies over these dots of the desktop, without a frame, and takes the focus. Nobody sees it until `uncover`.
    pub fn cover(self, (x, y, w, h): (i32, i32, i32, i32)) {
        has_focus();
        SPREAD.store(false, Relaxed);
        RESTS.store(false, Relaxed);
        if let Some(x) = self::x() {
            BEFORE.store(x.in_front().filter(|id| *id != self.id()).unwrap_or(0), Relaxed);
        }
        self.aside((x, y), (w, h), true);
    }

    /// Once what it covers has been drawn.
    pub fn uncover(self) {
        let Some((at, takes)) = COMES.lock().unwrap().take() else { return };
        self.keep(at);
        let times = TIMES.load(Relaxed);
        if takes {
            std::thread::spawn(move || {
                // It can only have the focus once it's there.
                for _ in 0..25 {
                    let Some(x) = x().filter(|_| ALONE.load(Relaxed) && self.visible() && TIMES.load(Relaxed) == times) else { return };
                    let _ = x.line.set_input_focus(x11rb::protocol::xproto::InputFocus::PARENT, self.id(), x11rb::CURRENT_TIME).map(|asked| asked.check());
                    if x.line.get_input_focus().ok().and_then(|asked| asked.reply().ok()).is_some_and(|now| now.focus == self.id()) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
        }
    }

    /// A small card in a corner of the screen that's in use. It leaves the focus where it is. `size` has the shadow's room in it.
    pub fn rest(self, size: (i32, i32), right: bool, bottom: bool) {
        let shown = self.visible() && RESTS.load(Relaxed);
        let Some(screen) = x().and_then(|x| x.screen(if shown { x.place_of() } else { x.pointer() })) else { return };
        let edge = screen.gap * 2 - screen.room;
        let at = (if right { screen.work.right - size.0 - edge } else { screen.work.left + edge }, if bottom { screen.work.bottom - size.1 - edge } else { screen.work.top + edge });
        self.lie(at, size, shown, true);
    }

    /// The same at a place of the app's own, such as beside what's being recorded. Once it's there it may be moved, and stays where it
    /// was put until `again`.
    pub fn rest_at(self, at: (i32, i32), size: (i32, i32), again: bool) {
        self.lie(at, size, self.visible() && RESTS.load(Relaxed), again);
    }

    fn lie(self, at: (i32, i32), size: (i32, i32), shown: bool, again: bool) {
        has_focus();
        SPREAD.store(false, Relaxed);
        if !shown {
            RESTS.store(true, Relaxed);
            self.aside(at, size, false);
        } else if again {
            self.resize(size);
            let mut comes = COMES.lock().unwrap();
            match comes.as_mut() {
                Some((to, _)) => *to = at,
                None => self.keep(at),
            }
        }
    }

    /// About to go: typing goes on where it was.
    pub fn give_back(self) {
        let before = BEFORE.swap(0, Relaxed);
        let Some(x) = x().filter(|_| before != 0 && ALONE.load(Relaxed)) else { return };
        if let Some(kind) = x.atom("_NET_ACTIVE_WINDOW") {
            let _ = x.line.send_event(false, x.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ClientMessageEvent::new(32, before, kind, [2, x11rb::CURRENT_TIME, 0, 0, 0]));
            let _ = x.line.flush();
        }
    }

    /// For when the app takes up `Opened`, in an app whose window is a card or a cover as well. What it did with the window right before
    /// that was still about those.
    pub fn stay(self) {
        if is_spread() {
            return;
        }
        if RESTS.swap(false, Relaxed) || ALONE.load(Relaxed) || !self.visible() {
            watch();
            self.show();
        }
    }

    fn show(self) {
        if ALONE.load(Relaxed) {
            self.alone(false);
            *COMES.lock().unwrap() = None;
            *WANTED.lock().unwrap() = None;
            RESTS.store(false, Relaxed);
            command(ViewportCommand::Visible(false));
        }
        VISIBLE.store(true, Relaxed);
        TIMES.fetch_add(1, Relaxed);
        command(ViewportCommand::Visible(true));
        self.tell_bar();
    }

    /// What kind of window it is, and that it should be in front. Whoever looks after the windows only listens about those that are there,
    /// which takes a moment, and a longer one at the start.
    fn tell_bar(self) {
        if let Some(x) = x() {
            x.shadow(!SPREAD.load(Relaxed));
            x.ordinary(SPREAD.load(Relaxed));
        }
        let times = TIMES.load(Relaxed);
        std::thread::spawn(move || {
            for wait in [30, 120, 600] {
                std::thread::sleep(Duration::from_millis(wait));
                let Some(x) = x().filter(|_| self.visible() && TIMES.load(Relaxed) == times) else { return };
                x.ordinary(SPREAD.load(Relaxed));
                if wait < 600 {
                    x.front();
                }
            }
        });
    }

    /// Sizes the popup, shadow included, and keeps it against its icon.
    pub fn place(self, size: Option<(i32, i32)>) {
        let Some(size) = size.filter(|_| self.visible()) else { return };
        let Some((screen, aim)) = stand() else { return };
        self.keep(screen.put(&aim, size));
        self.resize(size);
    }

    /// Puts it there. Its new size comes a moment later, and until then it may be held elsewhere, so that's looked at for a while.
    fn keep(self, at: (i32, i32)) {
        let mut wanted = WANTED.lock().unwrap();
        if wanted.is_some_and(|(old, _)| old == at) {
            return;
        }
        let began = Instant::now();
        *wanted = Some((at, began));
        drop(wanted);
        if let Some(x) = x() {
            x.put(at);
        }
        std::thread::spawn(move || {
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(40));
                let Some(x) = x().filter(|_| *WANTED.lock().unwrap() == Some((at, began))) else { return };
                if x.place_of().is_some_and(|now| now != at) {
                    x.put(at);
                }
            }
        });
    }
}

/// Whether the window is the settings now.
pub fn is_spread() -> bool {
    SPREAD.load(Relaxed)
}

pub fn is_open() -> bool {
    VISIBLE.load(Relaxed)
}

pub fn anchor() -> Option<(i32, i32)> {
    *ANCHOR.lock().unwrap()
}
pub fn set_anchor(at: Option<(i32, i32)>) {
    *ANCHOR.lock().unwrap() = at;
}

/// The popup is about to open. Until it has the focus, a click beside it is looked for, as nothing else would say so.
pub fn watch() {
    FOCUSED.store(false, Relaxed);
    let Some(x) = x() else { return };
    let times = TIMES.load(Relaxed);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        while !FOCUSED.load(Relaxed) && is_open() && !is_spread() && TIMES.load(Relaxed) <= times + 1 {
            if x.pressed_beside() {
                return tell(Heard::Beside);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}
pub fn has_focus() {
    FOCUSED.store(true, Relaxed);
}
/// The popup was opened as its menu, and shows its main page now.
pub fn left_menu() {
    MENU.store(false, Relaxed);
}

fn open(what: Heard) {
    if is_spread() {
        if matches!(what, Heard::Opened { menu: false } | Heard::Again) {
            return Window.show();
        }
        Window.gather();
    }
    MENU.store(what == Heard::Opened { menu: true }, Relaxed);
    *WANTED.lock().unwrap() = None;
    let keys = matches!(what, Heard::Keys(_) | Heard::Again);
    WAS.store(x().and_then(X::in_front).filter(|id| keys && *id != Window.id()).unwrap_or(0), Relaxed);
    *SPOT.lock().unwrap() = if keys && AT_MOUSE.load(Relaxed) { pointer_at() } else { None };
    watch();
    *OPENED_AT.lock().unwrap() = Some(Instant::now());
    Window.show();
    tell(what);
    std::thread::spawn(check_icon);
    let times = TIMES.load(Relaxed);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        if is_open() && TIMES.load(Relaxed) == times {
            tell(Heard::Shown);
        }
    });
}

/// The app has a big window of its own, and that's what the icon opens.
pub(crate) static BIG: AtomicBool = AtomicBool::new(false);
/// That window is up now: an ordinary one that can be pulled to any size.
pub(crate) static LOOSE: AtomicBool = AtomicBool::new(false);
pub(crate) static TWICE: AtomicBool = AtomicBool::new(false);
static OPENED_AT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn is_loose() -> bool {
    LOOSE.load(Relaxed)
}

/// The icon, the keys, or another start: opens it, or puts it away if it's there.
fn toggle(what: Heard) {
    if is_aside() {
        return;
    }
    if let (Heard::Opened { .. }, Some(run)) = (what, POINTED.get()) {
        run();
    }
    if BIG.load(Relaxed) && matches!(what, Heard::Opened { menu: false } | Heard::Again | Heard::Keys(_)) {
        return tell(Heard::Big);
    }
    if TWICE.load(Relaxed) && what == (Heard::Opened { menu: false }) && is_open() && !is_spread() && OPENED_AT.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_millis(450)) {
        return tell(Heard::Twice);
    }
    // The click may already have taken the focus, which closed it: that was the whole point of it.
    let just_closed = HIDDEN_AT.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_millis(300));
    if (is_open() || just_closed) && !is_spread() {
        if !FADES.load(Relaxed) {
            Window.hide();
        }
        tell(Heard::Closed);
    } else {
        open(what);
    }
}

/// Opens the popup, as a click on the icon would.
pub fn open_popup() {
    if !is_open() {
        open(Heard::Opened { menu: false });
    }
}

fn to_settings() {
    if is_spread() {
        Window.show();
    } else {
        MENU.store(false, Relaxed);
        tell(Heard::Middle);
    }
}

// ------------------------------------------------------------ the icon

/// Red, green, blue and how solid, for each dot, from the top.
#[derive(Clone)]
pub struct Picture {
    pub size: usize,
    pub dots: Vec<u8>,
}

static PICTURE: Mutex<Option<(Picture, String)>> = Mutex::new(None);
static DOT: AtomicBool = AtomicBool::new(false);
static DOT_LOW: AtomicBool = AtomicBool::new(false);

/// Where that dot goes: low, for an icon with something to read above. Said before `set_icon`.
pub fn set_dot_low(low: bool) {
    DOT_LOW.store(low, Relaxed);
}

/// The app's logo, for the bar that shows open windows: 64 by 64 dots.
pub fn own_picture() -> Option<egui::IconData> {
    Some(egui::IconData { rgba: include_bytes!("logo.rgba").to_vec(), width: 64, height: 64 })
}

/// Bars ask for 22 to 24 dots, and twice that where everything is bigger.
pub fn icon_size() -> usize {
    48
}

pub fn set_icon(picture: Picture, words: String) {
    *PICTURE.lock().unwrap() = Some((picture, words));
    renew_icon();
}
pub fn set_dot(on: bool) {
    if DOT.swap(on, Relaxed) != on {
        renew_icon();
    }
}
fn renew_icon() {
    // Not from here: the bar may be asking for the old one just now.
    std::thread::spawn(|| {
        if let Some(handle) = TRAY.lock().unwrap().as_ref() {
            handle.update(|_| {});
        }
    });
}
/// The bar may have become light or dark since the icon was drawn.
pub fn check_icon() {
    let light = bar_is_light();
    if LIGHT.swap(light, Relaxed) != light {
        renew_icon();
    }
}

fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Whether the icon is on a light bar, where white couldn't be seen.
static LIGHT: AtomicBool = AtomicBool::new(false);

/// No desktop says it, so it looks at the bar itself: the middle one of many dots along it. Where that can't be seen, it goes by what the
/// whole desktop was set to. Gnome's bar is always dark.
fn bar_is_light() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    if desktop.contains("gnome") {
        return false;
    }
    if !is_wayland() && let Some(light) = x().and_then(X::bar_light) {
        return light;
    }
    let asked = || -> zbus::Result<u32> {
        let bus = zbus::blocking::Connection::session()?;
        let desk = zbus::blocking::Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
        Ok(desk.call::<_, _, zbus::zvariant::OwnedValue>("ReadOne", &("org.freedesktop.appearance", "color-scheme"))?.try_into()?)
    };
    asked().is_ok_and(|scheme| scheme == 2)
}

/// White becomes nearly black. Colours and greys stay as they are.
fn ink(dots: &mut [u8]) {
    const INK: f32 = 26.0;
    const FROM: f32 = 180.0;
    for dot in dots.chunks_exact_mut(4) {
        let white = ((f32::from(dot[0].min(dot[1]).min(dot[2])) - FROM) / (255.0 - FROM)).max(0.0);
        dot[..3].iter_mut().for_each(|c| *c = (f32::from(*c) - white * (255.0 - INK)).round().max(0.0) as u8);
    }
}

impl X {
    fn bar_light(&self) -> Option<bool> {
        let dock = self.atom("_NET_WM_WINDOW_TYPE_DOCK")?;
        let bars = self.numbers(self.root, "_NET_CLIENT_LIST")?.into_iter().filter(|id| self.numbers(*id, "_NET_WM_WINDOW_TYPE").is_some_and(|kinds| kinds.contains(&dock)));
        // The one the icon was pressed on, or the longest.
        let anchor = *ANCHOR.lock().unwrap();
        let (x, y, w, h) = bars.filter_map(|id| {
            let size = self.line.get_geometry(id).ok()?.reply().ok()?;
            let at = self.line.translate_coordinates(id, self.root, 0, 0).ok()?.reply().ok()?;
            Some((at.dst_x, at.dst_y, size.width, size.height))
        }).max_by_key(|(x, y, w, h)| {
            let holds = anchor.is_some_and(|(ax, ay)| (i32::from(*x)..i32::from(*x) + i32::from(*w)).contains(&ax) && (i32::from(*y)..i32::from(*y) + i32::from(*h)).contains(&ay));
            (holds, *w.max(h))
        })?;
        let whole = self.line.get_geometry(self.root).ok()?.reply().ok()?;
        // A line along it, a little beside its edge, where the fewest letters are.
        let (x, y, w, h) = if w >= h { (x, y + h as i16 / 8, w, 1) } else { (x + w as i16 / 8, y, 1, h) };
        if x < 0 || y < 0 || x as u32 + u32::from(w) > whole.width.into() || y as u32 + u32::from(h) > whole.height.into() {
            return None;
        }
        let seen = self.line.get_image(x11rb::protocol::xproto::ImageFormat::Z_PIXMAP, self.root, x, y, w, h, !0).ok()?.reply().ok()?;
        let mut all: Vec<u32> = seen.data.chunks_exact(4).map(|dot| (u32::from(dot[0]) + 6 * u32::from(dot[1]) + 3 * u32::from(dot[2])) / 10).collect();
        all.sort_unstable();
        all.get(all.len() / 2).map(|middle| *middle > 140)
    }
}

struct Tray;

/// Where it was pressed. Some bars don't say, and then it's where the pointer is.
fn beside(at: (i32, i32)) {
    if let Some(at) = Some(at).filter(|at| at.0 > 0 || at.1 > 0).or_else(|| x()?.pointer()) {
        set_anchor(Some(at));
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        name().to_lowercase()
    }
    fn title(&self) -> String {
        name().into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let Some((mut picture, _)) = PICTURE.lock().unwrap().clone() else { return Vec::new() };
        if LIGHT.load(Relaxed) {
            ink(&mut picture.dots);
        }
        if DOT.load(Relaxed) {
            crate::notice::dot(&mut picture);
        }
        let size = picture.size as i32;
        vec![ksni::Icon { width: size, height: size, data: picture.dots.chunks_exact(4).flat_map(|dot| [dot[3], dot[0], dot[1], dot[2]]).collect() }]
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        let title = PICTURE.lock().unwrap().as_ref().map_or_else(|| name().to_owned(), |(_, words)| words.clone());
        ksni::ToolTip { title, ..Default::default() }
    }
    fn activate(&mut self, x: i32, y: i32, _: Option<String>) {
        beside((x, y));
        toggle(Heard::Opened { menu: false });
    }
    fn secondary_activate(&mut self, x: i32, y: i32, _: Option<String>) {
        beside((x, y));
        to_settings();
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |label: &str, what: fn()| StandardItem { label: label.into(), activate: Box::new(move |_: &mut Self, _| what()), ..Default::default() }.into();
        vec![item(&format!("Open {}", name()), open_popup), item("Settings", to_settings), ksni::MenuItem::Separator, item("Quit", quit)]
    }
}

static TRAY: Mutex<Option<Handle<Tray>>> = Mutex::new(None);

/// Whether the icon is there at all.
pub fn want_icon(on: bool) {
    if !is_real() {
        return;
    }
    std::thread::spawn(move || {
        let mut tray = TRAY.lock().unwrap();
        if on == tray.is_some() {
            return;
        }
        if !on {
            if let Some(handle) = tray.take() {
                handle.shutdown().wait();
            }
            return;
        }
        LIGHT.store(bar_is_light(), Relaxed);
        // The bar may still be on its way, right after someone has signed in.
        std::thread::spawn(|| [5, 30].into_iter().for_each(|long| {
            std::thread::sleep(Duration::from_secs(long));
            check_icon();
        }));
        match Tray.assume_sni_available(true).spawn() {
            Ok(handle) => *tray = Some(handle),
            Err(why) => eprintln!("{} has no icon in the bar: {why}", name()),
        }
    });
}

static POINTED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Bars don't say when they're pointed at, only when the icon was clicked, and somebody's hand is on the mouse then just as well.
pub fn when_pointed(run: impl Fn() + Send + Sync + 'static) {
    let _ = POINTED.set(Box::new(run));
}

fn quit() {
    tell(Heard::Quit);
    std::thread::spawn(|| crate::ending::asked(false));
}

pub fn start(_: Window, heard: impl Fn(Heard) + Send + Sync + 'static) {
    if !is_real() {
        return;
    }
    let _ = TELL.set(Box::new(heard));
    want_icon(true);
    for what in [hear_others, hear_keys, hear_sleep, hear_lock] {
        std::thread::spawn(what);
    }
}

pub fn leave() -> ! {
    crate::ending::last_words();
    if let Ok(mut tray) = TRAY.try_lock()
        && let Some(handle) = tray.take()
    {
        handle.shutdown().wait();
    }
    std::process::exit(0)
}

/// Goes on until that's so, without anything else waiting for it.
pub(crate) fn answer_until(done: impl Fn() -> bool) {
    while !done() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

static DUE: (Mutex<Option<Instant>>, Condvar) = (Mutex::new(None), Condvar::new());

/// Asks for `Due` once, this many milliseconds from now. Asking again puts it off.
pub fn wake_in(milliseconds: u32) {
    static RUNS: OnceLock<()> = OnceLock::new();
    if !is_real() {
        return;
    }
    *DUE.0.lock().unwrap() = Some(Instant::now() + Duration::from_millis(milliseconds.into()));
    DUE.1.notify_one();
    RUNS.get_or_init(|| {
        std::thread::spawn(|| {
            let mut due = DUE.0.lock().unwrap();
            loop {
                due = match *due {
                    None => DUE.1.wait(due).unwrap(),
                    Some(at) => match at.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
                        // Time that the computer slept doesn't count here, so it's looked at now and then.
                        Some(left) => DUE.1.wait_timeout(due, left).unwrap().0,
                        None => {
                            *due = None;
                            drop(due);
                            tell(Heard::Due);
                            DUE.0.lock().unwrap()
                        }
                    },
                }
            }
        });
    });
}

// ------------------------------------------------------------ messages

fn session() -> Option<&'static zbus::blocking::Connection> {
    static LINE: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
    LINE.get_or_init(|| zbus::blocking::Connection::session().ok()).as_ref()
}

const MESSAGES: (&str, &str) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");

/// One message from the desktop, in place of `old` if that's still there. Gives its number.
pub fn say(picture: Option<Picture>, title: &str, text: &str, old: u32) -> Option<u32> {
    use zbus::zvariant::Value;
    let line = session().filter(|_| is_real())?;
    let picture = picture.or_else(|| PICTURE.lock().unwrap().as_ref().map(|(picture, _)| picture.clone()));
    let mut more: HashMap<&str, Value<'_>> = HashMap::from([("suppress-sound", Value::from(true))]);
    if let Some(picture) = &picture {
        let size = picture.size as i32;
        more.insert("image-data", Value::from((size, size, size * 4, true, 8, 4, picture.dots.clone())));
    }
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let told = line.call_method(Some(MESSAGES.0), MESSAGES.1, Some(MESSAGES.0), "Notify", &(name(), old, "", title, text, Vec::<&str>::new(), more, -1i32)).ok()?;
    told.body().deserialize().ok()
}
pub fn unsay(number: u32) {
    if let Some(line) = session().filter(|_| is_real()) {
        let _ = line.call_method(Some(MESSAGES.0), MESSAGES.1, Some(MESSAGES.0), "CloseNotification", &(number,));
    }
}
pub fn notify(picture: Picture, title: String, text: String) {
    std::thread::spawn(move || say(Some(picture), &title, &text, 0));
}
/// The desktop holds its messages back by itself.
pub fn may_disturb() -> bool {
    true
}

// ------------------------------------------------------------ locking along

fn locked() {
    tell(Heard::Locked);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// Locks before the computer sleeps: it's asked to wait a moment for that.
fn hear_sleep() {
    let heard = || -> zbus::Result<()> {
        const AT: (&str, &str, &str) = ("org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager");
        let line = zbus::blocking::Connection::system()?;
        let manager = zbus::blocking::Proxy::new(&line, AT.0, AT.1, AT.2)?;
        let hold = || manager.call::<_, _, zbus::zvariant::OwnedFd>("Inhibit", &("sleep", name(), "Locks first", "delay")).ok();
        let own = manager.call::<_, _, zbus::zvariant::OwnedObjectPath>("GetSessionByPID", &(std::process::id(),)).ok();
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(AT.0)?.build();
        let mut held = hold();
        for message in zbus::blocking::MessageIterator::for_match_rule(rule, &line, None)? {
            let message = message?;
            let header = message.header();
            match header.member().map(|name| name.as_str()) {
                Some("PrepareForSleep") if message.body().deserialize::<bool>()? => {
                    locked();
                    std::thread::sleep(Duration::from_millis(300));
                    held = None;
                }
                Some("PrepareForSleep") => {
                    held = hold();
                    tell(Heard::Back);
                }
                // If it isn't known which session is this one, any of them will do: locking once too often does no harm.
                Some("Lock") if own.as_ref().is_none_or(|own| header.path().is_some_and(|path| path.as_str() == own.as_str())) => locked(),
                _ => {}
            }
        }
        drop(held);
        Ok(())
    };
    if let Err(why) = heard() {
        eprintln!("{} won't hear when the computer sleeps: {why}", name());
    }
}

/// Most desktops say on a line of their own that the screen was locked.
fn hear_lock() {
    let heard = || -> zbus::Result<()> {
        let line = zbus::blocking::Connection::session()?;
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).member("ActiveChanged")?.build();
        for message in zbus::blocking::MessageIterator::for_match_rule(rule, &line, None)? {
            let message = message?;
            let saver = message.header().interface().is_some_and(|name| name.as_str().ends_with(".ScreenSaver"));
            if saver && message.body().deserialize::<bool>().unwrap_or(false) {
                locked();
            }
        }
        Ok(())
    };
    if let Err(why) = heard() {
        eprintln!("{} won't hear when the screen is locked: {why}", name());
    }
}

// ------------------------------------------------------------ the keys

/// What was asked for, each what's held down and the key, as Windows numbers them, and what that is here.
type Keys = Vec<Option<((u32, u32), (u8, u16))>>;
static KEYS: Mutex<Keys> = Mutex::new(Vec::new());
static REFUSED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub const fn plain(key: u32) -> Option<u32> {
    Some(match key {
        0x30..=0x39 => key,
        0x41..=0x5A => key + 0x20,
        0x70..=0x87 => 0xFFBE + key - 0x70,
        0x60..=0x69 => 0xFFB0 + key - 0x60,
        0x08 => 0xFF08,
        0x09 => 0xFF09,
        0x0D => 0xFF0D,
        0x13 => 0xFF13,
        0x1B => 0xFF1B,
        0x20 => 0x20,
        0x21 => 0xFF55,
        0x22 => 0xFF56,
        0x23 => 0xFF57,
        0x24 => 0xFF50,
        0x25..=0x28 => 0xFF51 + key - 0x25,
        0x2C => 0xFF61,
        0x2D => 0xFF63,
        0x2E => 0xFFFF,
        0x6A => 0xFFAA,
        0x6B => 0xFFAB,
        0x6D => 0xFFAD,
        0x6E => 0xFFAE,
        0x6F => 0xFFAF,
        0xAD => 0x1008FF12,
        0xAE => 0x1008FF11,
        0xAF => 0x1008FF13,
        0xB0 => 0x1008FF17,
        0xB1 => 0x1008FF16,
        0xB2 => 0x1008FF15,
        0xB3 => 0x1008FF14,
        0xBA => 0x3B,
        0xBB => 0x3D,
        0xBC => 0x2C,
        0xBD => 0x2D,
        0xBE => 0x2E,
        0xBF => 0x2F,
        0xC0 => 0x60,
        0xDB => 0x5B,
        0xDC => 0x5C,
        0xDD => 0x5D,
        0xDE => 0x27,
        _ => return None,
    })
}

impl X {
    pub(crate) fn key_for(&self, sign: u32) -> Option<u8> {
        let (first, last) = (self.line.setup().min_keycode, self.line.setup().max_keycode);
        let map = self.line.get_keyboard_mapping(first, last - first + 1).ok()?.reply().ok()?;
        let many = usize::from(map.keysyms_per_keycode.max(1));
        let at = map.keysyms.chunks(many).position(|signs| signs.iter().take(2).any(|one| *one == sign))?;
        Some(first + at as u8)
    }
    fn grab(&self, key: u8, held: u16) -> bool {
        with_locks(held).into_iter().all(|mask| self.line.grab_key(true, self.root, mask, key, GrabMode::ASYNC, GrabMode::ASYNC).is_ok_and(|asked| asked.check().is_ok()))
    }
    fn let_go(&self, key: u8, held: u16) {
        for mask in with_locks(held) {
            let _ = self.line.ungrab_key(key, self.root, mask).map(|asked| asked.check());
        }
    }
}

/// 1 Alt, 2 Ctrl, 4 Shift, 8 the Windows key.
fn held_here(held: u32) -> u16 {
    [(1, ModMask::M1), (2, ModMask::CONTROL), (4, ModMask::SHIFT), (8, ModMask::M4)].into_iter().filter(|(one, _)| held & one != 0).map(|(_, its)| u16::from(its)).sum()
}

/// With Caps Lock and Num Lock, which count as keys that are held.
fn with_locks(held: u16) -> [ModMask; 4] {
    let [lock, num] = [ModMask::LOCK, ModMask::M2].map(u16::from);
    [held, held | lock, held | num, held | lock | num].map(ModMask::from)
}

/// Asks for `Keys` with their place in here whenever they're pressed, whatever has the focus. Gives the places of those that another
/// program has.
pub fn set_all_keys(keys: &[Option<(u32, u32)>]) -> Vec<usize> {
    let Some(x) = x() else { return Vec::new() };
    let mut now = KEYS.lock().unwrap();
    let same = now.len() == keys.len() && now.iter().zip(keys).all(|(now, new)| now.as_ref().map(|(asked, _)| *asked) == *new);
    if !same {
        for (_, (key, held)) in now.drain(..).flatten() {
            x.let_go(key, held);
        }
        let mut refused = Vec::new();
        *now = keys.iter().enumerate().map(|(at, asked)| {
            let (held, key) = (*asked)?;
            let here = plain(key).and_then(|sign| x.key_for(sign)).map(|key| (key, held_here(held)));
            let got = here.filter(|(key, held)| x.grab(*key, *held) || { x.let_go(*key, *held); false });
            if got.is_none() {
                refused.push(at);
            }
            Some(((held, key), got?))
        }).collect();
        *REFUSED.lock().unwrap() = refused.clone();
        if !refused.is_empty() {
            std::thread::spawn(move || refused.into_iter().for_each(|at| tell(Heard::Refused(at))));
        }
    }
    REFUSED.lock().unwrap().clone()
}
pub fn keys_taken() -> bool {
    !REFUSED.lock().unwrap().is_empty()
}

/// Whether the keys open the popup by themselves, or the app only hears of them.
static OPENS: AtomicBool = AtomicBool::new(false);
/// Only the first of them does.
pub(crate) static FIRST: AtomicBool = AtomicBool::new(false);
pub fn keys_open(on: bool) {
    OPENS.store(on, Relaxed);
}

fn hear_keys() {
    let Some(x) = x() else { return };
    while let Ok(event) = x.line.wait_for_event() {
        let XEvent::KeyPress(pressed) = event else { continue };
        let held = u16::from(pressed.state) & [ModMask::M1, ModMask::CONTROL, ModMask::SHIFT, ModMask::M4].map(u16::from).iter().sum::<u16>();
        let at = KEYS.lock().unwrap().iter().position(|one| one.is_some_and(|(_, here)| here == (pressed.detail, held)));
        match at {
            Some(at) if OPENS.load(Relaxed) && (at == 0 || !FIRST.load(Relaxed)) => toggle(Heard::Keys(at)),
            Some(at) => tell(Heard::Keys(at)),
            None => {}
        }
    }
}

// ------------------------------------------------------------ one at a time

/// A folder only this person can look into.
fn meeting_place() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_dir()).unwrap_or_else(data_folder)
}

fn line_to_it() -> PathBuf {
    meeting_place().join(format!("{}.sock", name().to_lowercase()))
}

static ONLY: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn alone() -> Option<std::fs::File> {
    let _ = std::fs::create_dir_all(meeting_place());
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(meeting_place().join(format!("{}.lock", name().to_lowercase()))).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

fn tell_it(what: &[u8]) -> bool {
    UnixStream::connect(line_to_it()).and_then(|mut line| line.write_all(what)).is_ok()
}

/// False if it's already running, in which case its popup has been opened, unless this was a quiet start. So its name can be put on any
/// key in the desktop's own settings, which is the way on Wayland.
pub fn first_instance(quietly: bool) -> bool {
    for _ in 0..50 {
        if let Some(file) = alone() {
            *ONLY.lock().unwrap() = Some(file);
            return true;
        }
        if quietly || tell_it(b"open") {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Asks the copy that's running to stop, and waits until it has. One that's finishing something takes as long as that does.
pub fn quit_other() {
    if alone().is_none() && tell_it(b"quit") {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(90) && alone().is_none() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

static TOLD: OnceLock<Box<dyn Fn(&str) + Send + Sync>> = OnceLock::new();
/// What `snap area` and the like do in the copy that runs, so that any desktop can put them on keys of its own.
pub fn when_told(told: impl Fn(&str) + Send + Sync + 'static) {
    let _ = TOLD.set(Box::new(told));
}
/// Hands a word to the copy that runs. Not if there's none.
pub fn tell_word(word: &str) -> bool {
    tell_it(format!("does{word}").as_bytes())
}

fn hear_others() {
    let path = line_to_it();
    // Left behind by one that was stopped: this is the only one that runs.
    let _ = std::fs::remove_file(&path);
    let Ok(door) = UnixListener::bind(&path) else { return };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    for line in door.incoming().flatten() {
        let _ = line.set_read_timeout(Some(Duration::from_millis(500)));
        let mut said = [0; 4];
        if (&line).read_exact(&mut said).is_ok() {
            if said == *b"does" {
                let mut word = String::new();
                let _ = (&line).take(64).read_to_string(&mut word);
                if let Some(told) = TOLD.get() {
                    told(&word);
                }
                continue;
            }
            match &said {
                b"open" => toggle(Heard::Again),
                b"quit" => quit(),
                _ => {}
            }
        }
    }
}

// ------------------------------------------------------------ the clipboard

/// What's copied is only there as long as the program it's from holds on to it. So this one is kept, and never handed to another program
/// that would keep a password for longer.
static BOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

#[allow(dead_code, unused_imports)]
mod board {
    pub use arboard::ImageData;
    use arboard::{Clipboard, LinuxClipboardKind, Set, SetExtLinux};
    /// Something's about to be copied, which the desktop's lists of what was copied leave out if it's `quiet`.
    pub fn hushed(board: &mut Clipboard, quiet: bool) -> Set<'_> {
        let set = board.set().clipboard(LinuxClipboardKind::Clipboard);
        if quiet { set.exclude_from_history() } else { set }
    }
}
#[allow(unused_imports)]
pub use board::{ImageData, hushed};

pub fn with_board<T>(what: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>) -> Result<T, String> {
    if !is_real() {
        return Err("There's no clipboard.".into());
    }
    let mut board = BOARD.lock().unwrap();
    if board.is_none() {
        *board = Some(Clipboard::new().map_err(|why| why.to_string())?);
    }
    let holder = || x().and_then(X::holds_board).unwrap_or(0);
    let before = holder();
    let done = what(board.as_mut().unwrap()).map_err(|why| why.to_string());
    // Only reading it changes nothing about whose it is.
    let now = holder();
    if now != before {
        board_is_from(now);
    }
    done
}

// ------------------------------------------------------------ starting along

fn entry_of(name: &str) -> Option<PathBuf> {
    Some(home("XDG_CONFIG_HOME", ".config").filter(|_| is_real())?.join("autostart").join(format!("{}.desktop", name.to_lowercase())))
}

pub fn starts_with_windows() -> bool {
    entry_of(name()).and_then(|entry| std::fs::read_to_string(entry).ok()).is_some_and(|text| !text.lines().any(|line| line.trim() == "Hidden=true"))
}

/// As the desktop wants a program's path written down.
fn quoted(path: &str) -> String {
    let mut all = String::from("\"");
    for letter in path.chars() {
        match letter {
            '"' | '`' | '$' | '\\' => all.extend(['\\', '\\', letter]),
            '%' => all.push_str("%%"),
            _ => all.push(letter),
        }
    }
    all + "\""
}

pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
    let program = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| own_program().map(PathBuf::from)).ok_or("The program can't be found.")?;
    starts_along(name(), &program, on)
}

/// The same for any of the apps: Kit does it for the others.
pub fn starts_along(name: &str, program: &Path, on: bool) -> Result<(), String> {
    if !is_real() {
        return Ok(());
    }
    let entry = entry_of(name).ok_or("There's no folder for that.")?;
    if !on {
        return if entry.exists() { std::fs::remove_file(entry).map_err(|why| why.to_string()) } else { Ok(()) };
    }
    let program = program.to_str().filter(|path| !path.contains('\n')).ok_or("The program is in a folder with an unusual name.")?;
    let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec={} --minimized\nTerminal=false\n", quoted(program));
    std::fs::create_dir_all(entry.parent().unwrap()).and_then(|()| std::fs::write(&entry, text)).map_err(|why| why.to_string())
}

/// The program may have been moved since.
pub fn follow_move() {
    if starts_with_windows() {
        let _ = set_starts_with_windows(true);
    }
}

// ------------------------------------------------------------ and the rest

pub fn alert(text: &str) {
    eprintln!("{text}");
    let shown = |program: &str, before: &[&str]| Command::new(program).args(before).arg(text).status().is_ok();
    let _ = is_real() && (shown("zenity", &["--error", "--no-markup", "--text"]) || shown("kdialog", &["--error"]));
}

/// Opens a page, a folder or a file with what this person uses for it.
pub fn give(what: &std::ffi::OsStr) -> bool {
    if !is_real() {
        return false;
    }
    let Ok(mut child) = Command::new("xdg-open").arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    std::thread::spawn(move || child.wait());
    true
}
pub fn show_folder(folder: &Path) {
    give(folder.as_os_str());
}
pub fn open_page(address: &str) {
    if ["https://", "mailto:"].iter().any(|start| address.starts_with(start)) {
        give(address.as_ref());
    }
}

/// Plays a whole WAV file while everything else goes on.
pub fn play(file: impl Into<Vec<u8>>) {
    static PLAYER: OnceLock<mpsc::Sender<Vec<u8>>> = OnceLock::new();
    if !is_real() {
        return;
    }
    let player = PLAYER.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || receive.into_iter().for_each(|file| _ = play_through(&file)));
        send
    });
    let _ = player.send(file.into());
}
/// The same, and comes back when it's over.
pub fn play_through(file: &[u8]) -> bool {
    // What newer and older systems have for that.
    [("pw-play", &["-"][..]), ("paplay", &[]), ("aplay", &["-q", "-"])].into_iter().any(|(program, how)| {
        let Ok(mut child) = Command::new(program).args(how).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
        let _ = child.stdin.take().map(|mut to| to.write_all(file));
        child.wait().is_ok_and(|how| how.success())
    })
}

/// Gnome and those after it have a switch for animations.
pub fn wants_calm() -> bool {
    static CALM: OnceLock<bool> = OnceLock::new();
    is_real() && *CALM.get_or_init(|| Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).stderr(Stdio::null()).output().is_ok_and(|said| said.stdout.starts_with(b"false")))
}

// ------------------------------------------------------------ for a new version

static ASIDE: AtomicBool = AtomicBool::new(false);
/// Whether the icon was there, and which keys were asked for.
type Had = (bool, Vec<Option<(u32, u32)>>);
static HAD: Mutex<Option<Had>> = Mutex::new(None);

/// Lets go of all that only one copy can have, for a new version that's about to start: the icon, the keys, and being the only one.
/// Nothing should be written to the app's files from here on, see `is_aside`.
pub fn step_aside() {
    ASIDE.store(true, Relaxed);
    if is_open() {
        Window.hide();
    }
    let keys = KEYS.lock().unwrap().iter().map(|one| one.as_ref().map(|(asked, _)| *asked)).collect();
    set_all_keys(&[]);
    let icon = TRAY.lock().unwrap().take();
    *HAD.lock().unwrap() = Some((icon.is_some(), keys));
    if let Some(icon) = icon {
        icon.shutdown().wait();
    }
    *ONLY.lock().unwrap() = None;
}

/// The new version didn't start, so this one goes on. `open` brings the popup back for whoever had it open.
pub fn come_back(open: bool) {
    *ONLY.lock().unwrap() = alone();
    ASIDE.store(false, Relaxed);
    if let Some((icon, keys)) = HAD.lock().unwrap().take() {
        want_icon(icon);
        set_all_keys(&keys);
    }
    // The other one may have taken the door.
    std::thread::spawn(hear_others);
    if open {
        open_popup();
    }
}

/// Whether a new version is taking over just now. The files are its own then.
pub fn is_aside() -> bool {
    ASIDE.load(Relaxed)
}

/// Whether someone would notice if this one went for a moment: something fills the whole screen, or what was copied here would be gone, as
/// it's only there as long as the program that it's from.
pub fn is_needed() -> bool {
    let Some(x) = x() else { return false };
    let fills = || Some(x.numbers(x.in_front()?, "_NET_WM_STATE")?.contains(&x.atom("_NET_WM_STATE_FULLSCREEN")?));
    let ours = BOARD_IS.load(Relaxed);
    fills() == Some(true) || ours != 0 && !is_wayland() && x.holds_board() == Some(ours)
}

/// The window that what was copied here is from. Every desktop with Wayland keeps what was copied by itself.
static BOARD_IS: AtomicU32 = AtomicU32::new(0);

/// Something was copied from this window of ours.
pub fn board_is_from(window: u32) {
    BOARD_IS.store(window, Relaxed);
}

impl X {
    fn holds_board(&self) -> Option<u32> {
        Some(self.line.get_selection_owner(self.atom("CLIPBOARD")?).ok()?.reply().ok()?.owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_down_so_that_it_starts_that_and_nothing_else() {
        assert_eq!(quoted("/home/sam/My apps/clips"), "\"/home/sam/My apps/clips\"");
        assert_eq!(quoted("/a$b%c\"d"), "\"/a\\\\$b%%c\\\\\"d\"");
    }

    #[test]
    fn nothing_happens_before_it_has_a_name() {
        assert!(x().is_none() && session_is_left_alone() && entry_of(name()).is_none() && !starts_with_windows());
        assert!(data_folder().starts_with(std::env::temp_dir()));
    }

    fn session_is_left_alone() -> bool {
        say(None, "a", "b", 0).is_none() && with_board(|board| board.get_text()).is_err()
    }

    #[test]
    fn keys_are_the_same_ones_as_on_windows() {
        assert_eq!([0x41, 0x32, 0x70, 0x2C, 0x25, 0x07].map(plain), [Some(0x61), Some(0x32), Some(0xFFBE), Some(0xFF61), Some(0xFF51), None]);
        assert_eq!(held_here(1 | 2), 8 | 4);
        assert_eq!(with_locks(4).map(u16::from), [4, 6, 20, 22]);
    }
}

/// Opens the folder that something is in, with it picked where the desktop can do that.
pub fn show_in_folder(path: &Path) {
    if !is_real() {
        return;
    }
    let path = path.to_owned();
    std::thread::spawn(move || {
        let address = format!("file://{}", path.to_string_lossy().bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect::<String>());
        let asked = zbus::blocking::Connection::session().and_then(|bus| bus.call_method(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", Some("org.freedesktop.FileManager1"), "ShowItems", &(vec![address], "")));
        if asked.is_err() && let Some(folder) = path.parent() {
            give(folder.as_os_str());
        }
    });
}

/// What was set aside for a big job goes back to the computer.
pub fn give_memory_back() {
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}
