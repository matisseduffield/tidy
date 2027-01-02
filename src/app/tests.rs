//! The windows without a window: frames are run by hand on a made-up PC, and what's drawn is read back.

use super::pictures::Paper;
use super::*;
use eframe::egui::{Event as E, RawInput, Shape};
use machine::MadeUp;
use renew::Stage;
use tidy::backup::To;
use window::Section;

pub struct Screen {
    pub ctx: egui::Context,
    pub app: App,
    pub pc: Arc<MadeUp>,
    pub tell: mpsc::Sender<Event>,
    time: f64,
    pub texts: Vec<(String, Rect)>,
    pub paper: Paper,
    pub delay: Duration,
    /// When the last picture was done, by the real clock.
    drawn: Instant,
    /// Whether messages go by the real clock even so.
    real: bool,
    /// Whether the window was told to go along with the mouse.
    moved: bool,
    pub folder: PathBuf,
}

impl Screen {
    pub fn new(scale: f32) -> Self {
        static MANY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("tidy-app-{}-{}", std::process::id(), MANY.fetch_add(1, Ordering::Relaxed)));
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        look::style(&ctx);
        ctx.options_mut(|o| o.warn_on_id_clash = true);
        let (tell, events) = mpsc::channel();
        let window = Window::of(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let pc = Arc::new(MadeUp::default());
        let mut app = App::with(ctx.clone(), window, folder.clone(), pc.clone(), events);
        app.frozen = Some(pc.now);
        Self { ctx, app, pc, tell, time: 0.0, texts: Vec::new(), paper: Paper::default(), delay: Duration::MAX, drawn: Instant::now(), real: false, moved: false, folder }
    }

    pub fn open(&mut self, menu: bool) {
        self.tell.send(Event::Opened { menu }).unwrap();
        self.frame(Vec::new());
        self.tell.send(Event::Shown).unwrap();
        self.settle();
    }

    /// Until what's done on the side is done, and nothing moves.
    pub fn settle(&mut self) {
        // By the clock, as some machines are slow and busy.
        let since = Instant::now();
        loop {
            self.wait(0.1);
            if self.app.asked == 0 && self.app.looking.is_none() && self.app.readying.is_none() && !self.app.clearing && self.app.busy.load(Ordering::Relaxed) == 0 {
                break;
            }
            assert!(since.elapsed() < Duration::from_secs(120), "it never comes to rest");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.wait(0.7);
    }

    pub fn window(&mut self, section: Section) {
        self.open(false);
        self.app.open_window(section, None);
        self.settle();
    }

    pub fn size(&self) -> Vec2 {
        if self.app.panel.is_some() { WINDOW } else { self.app.whole() + vec2(0.0, self.app.extra()) }
    }

    pub fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            self.frame(Vec::new());
        }
    }

    pub fn frame(&mut self, events: Vec<E>) {
        self.time += 1.0 / 60.0;
        let begun = Instant::now();
        self.hold_message((begun - self.drawn).saturating_sub(Duration::from_secs(1) / 60));
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size())), time: Some(self.time), events, focused: true, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(true);
        self.app.take_events();
        let out = self.ctx.clone().run_ui(input, |ui| self.app.draw(ui));
        self.delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.moved |= out.viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::StartDrag)));
        self.texts.clear();
        fn read(shape: &Shape, clip: Rect, texts: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| read(s, clip, texts)),
                Shape::Text(t) if !t.galley.text().is_empty() && t.opacity_factor > 0.05 && clip.intersects(t.visual_bounding_rect()) => texts.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => {}
            }
        }
        for shape in &out.shapes {
            read(&shape.shape, shape.clip_rect, &mut self.texts);
        }
        self.paper.take(out.textures_delta, out.shapes);
        assert!(!self.texts.iter().any(|(t, _)| t.contains('🔥') || t.contains("use of")), "two things share an id: {:?}", self.words());
        self.hold_message(begun.elapsed());
        self.drawn = Instant::now();
    }

    /// A message goes by the real clock, and a slow machine takes so long for a picture that it would be gone before anyone looked. So drawing
    /// takes none of its time, and what's between two pictures at most as much as it does here.
    fn hold_message(&mut self, late: Duration) {
        if let Some(toast) = self.app.toast.as_mut().filter(|_| !self.real) { toast.since = (toast.since + late).min(Instant::now()) }
    }

    pub fn point(&mut self, at: Pos2) {
        self.frame(vec![E::PointerMoved(at)]);
        self.wait(0.4);
    }

    pub fn click(&mut self, at: Pos2) {
        self.point(at);
        for pressed in [true, false] {
            self.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
        self.settle();
    }

    pub fn double(&mut self, at: Pos2) {
        self.point(at);
        for pressed in [true, false, true, false] { self.button(at, pressed) }
        self.settle();
    }

    /// The last one that says so: a page is drawn after the sidebar.
    pub fn place(&self, words: &str) -> Pos2 {
        self.texts.iter().rfind(|(t, _)| t == words).unwrap_or_else(|| panic!("{words} isn't in {:?}", self.words())).1.center()
    }

    /// The tick on the big tile with this name.
    pub fn press_tick(&mut self, name: &str) {
        let tile = self.texts.iter().rfind(|(words, _)| words == name).unwrap().1;
        self.click(pos2(tile.left() - 16.0 + 170.0, tile.center().y - 118.0));
    }

    /// The tick on the small one.
    pub fn press_small(&mut self, name: &str) {
        let tile = self.texts.iter().rfind(|(words, _)| words == name).unwrap().1;
        self.click(pos2(tile.left() - 12.0 + 75.0, tile.center().y - 30.0));
    }

    pub fn press(&mut self, words: &str) {
        self.click(self.place(words));
    }

    /// Where the line with this name is in the list beside the map.
    pub fn line(&self, words: &str) -> Pos2 {
        let list = Rect::from_min_max(pos2(216.0, 98.0), pos2(516.0, 482.0));
        self.texts.iter().find(|(t, place)| t == words && list.contains(place.center())).unwrap_or_else(|| panic!("{words} isn't in the list: {:?}", self.words())).1.center()
    }

    /// Presses what takes until `end`, and nobody waits for it meanwhile.
    pub fn begin(&mut self, words: &str) {
        let at = self.place(words);
        self.point(at);
        for pressed in [true, false] { self.button(at, pressed) }
        self.wait(0.1);
        self.app.busy.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn end(&mut self) {
        self.app.busy.fetch_add(1, Ordering::Relaxed);
        self.settle();
    }

    pub fn button(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }

    /// Presses, waits that long, and lets go.
    pub fn hold_for(&mut self, words: &str, seconds: f32) {
        let at = self.place(words);
        self.point(at);
        self.button(at, true);
        self.wait(seconds);
        self.button(at, false);
        self.settle();
    }

    pub fn hold(&mut self, words: &str) {
        self.hold_for(words, HOLD + 0.1);
    }

    pub fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![E::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
        }
        self.wait(0.4);
    }

    /// The keys that open Find.
    pub fn keys(&mut self) {
        self.tell.send(Event::Keys).unwrap();
        self.frame(Vec::new());
        self.tell.send(Event::Shown).unwrap();
        self.settle();
    }

    pub fn write(&mut self, words: &str) {
        self.frame(vec![E::Text(words.into())]);
        self.settle();
    }

    pub fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(t, _)| t.as_str()).collect()
    }

    pub fn has(&self, words: &str) -> bool {
        self.words().contains(&words)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn popup() -> Screen {
    let mut screen = Screen::new(1.0);
    screen.open(false);
    screen
}

fn window(section: Section) -> Screen {
    let mut screen = Screen::new(1.0);
    screen.window(section);
    screen
}

#[test]
fn the_popup_says_what_matters() {
    let screen = popup();
    for words in ["C:", "189 GB", "D:", "809 GB", "Clean up", "14.9 GB", "Startup", "3 heavy apps"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    let sheet = Rect::from_min_size(Pos2::ZERO, screen.size()).shrink(ROOM);
    assert!(screen.texts.iter().all(|(_, r)| r.left() >= sheet.left() && r.right() <= sheet.right()));
}

#[test]
fn the_buttons_are_two_and_a_long_one_and_backup_is_only_in_the_window() {
    let mut screen = popup();
    assert!(!screen.has("Backup"), "{:?}", screen.words());
    let place = |screen: &Screen, words: &str| screen.texts.iter().find(|(text, _)| text == words).unwrap_or_else(|| panic!("{words} isn't in {:?}", screen.words())).1;
    // Beside each other, and the same way in from the edge of their own half.
    let (one, two, long) = (place(&screen, "Clean up"), place(&screen, "Startup"), place(&screen, "Find anything"));
    assert!((one.top() - two.top()).abs() < 1.0 && (two.left() - one.left() - 148.0).abs() < 1.0 && long.top() > one.bottom());
    // Many apps still fit in front of the drawing.
    let mut first = screen.app.starts[0].clone();
    (first.on, first.weight) = (true, Some(Weight::Heavy));
    screen.app.starts = vec![first; 15];
    screen.wait(0.3);
    assert!(place(&screen, "15 heavy apps").right() < screen.size().x - ROOM - 8.0 - 42.0);
    // The keys are only there if they do something.
    assert!(place(&screen, "Win").left() > long.right() && screen.has("Alt") && screen.has("Space"));
    screen.app.prefs.keys = tidy::prefs::Keys::None;
    screen.wait(0.3);
    assert!(!screen.has("Win") && !screen.has("Space") && screen.has("Find anything"));
    screen.press("Find anything");
    assert!(screen.app.page == Page::Find);
    assert!(window(Section::Settings).has("Backup"));
}

#[test]
fn nothing_moves_once_it_has_settled() {
    for screen in [popup(), window(Section::Drives), window(Section::Clean), window(Section::Apps), window(Section::Startup), window(Section::Settings), window(Section::About)] {
        assert!(screen.delay > Duration::from_secs(60), "{:?} {:?}", screen.delay, screen.words());
    }
}

#[test]
fn clearing_is_held_and_cancel_means_no() {
    let mut screen = popup();
    screen.press("Clean up");
    assert!(screen.has("Clear 14.9 GB?") && screen.has("Recycle Bin") && !screen.has("Old downloads"));
    screen.press("Cancel");
    assert_eq!(screen.app.heap(Junk::Bin), 92 * (1 << 30) / 10);
    screen.press("Clean up");
    screen.press("Temporary files");
    assert!(screen.has("Clear 10.1 GB?"));
    for _ in 0..3 { screen.press("Hold to clear") }
    assert_eq!(screen.app.heap(Junk::Bin), 92 * (1 << 30) / 10, "a press isn't enough");
    screen.hold("Hold to clear");
    assert_eq!((screen.app.heap(Junk::Bin), screen.app.heap(Junk::Reports)), (0, 0));
    assert!(screen.app.heap(Junk::Temporary) > 0 && screen.app.heap(Junk::Downloads) > 0);
}

#[test]
fn personal_files_are_never_picked_for_anyone() {
    let mut screen = window(Section::Clean);
    assert!(screen.has("14.9 GB picked"));
    assert!([Junk::Leftovers, Junk::Downloads, Junk::Zips].iter().all(|junk| !screen.app.is_picked(*junk)));
    screen.press_tick("Old downloads");
    assert!(screen.has("Your own files go to the Recycle Bin") && screen.has("19.3 GB picked"));
}

/// The names of what was cleared.
fn cleared(screen: &Screen) -> Vec<String> {
    let mut all: Vec<String> = screen.pc.cleared.lock().unwrap().keys().map(|path| path.to_string_lossy().replace("C:/Users/sam/", "")).collect();
    all.sort();
    all
}

#[test]
fn a_tile_shows_its_files_and_only_the_ticked_ones_go() {
    let mut screen = window(Section::Clean);
    screen.press("Old downloads");
    assert!(screen.has("photos-2019.7z") && screen.has("ticket Lisbon.pdf") && screen.has("14.9 GB picked"), "looking picks nothing: {:?}", screen.words());
    // One by one, while the rest stays as it is.
    screen.press("photos-2019.7z");
    screen.press("Orbiter soundtrack.flac");
    screen.press("photos-2019.7z");
    assert!(screen.app.share(Junk::Downloads).going == 640 << 20 && screen.app.share(Junk::Downloads).part);
    // The same the other way around, for a kind that's picked as a whole.
    screen.press("Temporary");
    screen.press("preview.tmp");
    let share = screen.app.share(Junk::Temporary);
    assert!(share.part && share.going > 0 && share.going < share.offered);
    screen.hold("Hold to clear");
    let gone = cleared(&screen);
    assert!(gone.contains(&"Downloads/Orbiter soundtrack.flac".into()) && gone.contains(&"AppData/Local/Temp/kart-install.exe".into()), "{gone:?}");
    assert!(!gone.iter().any(|name| name.ends_with("photos-2019.7z") || name.ends_with("preview.tmp")), "{gone:?}");
    // It's still unpicked, also after a new start, and says so.
    assert!(screen.has("preview.tmp") && !screen.app.is_picked(Junk::Temporary) && !screen.app.is_picked(Junk::Downloads));
    assert_eq!(Prefs::load(&screen.folder.join("settings.json")).stays, screen.app.prefs.stays);
    assert_eq!(screen.app.prefs.stays.len(), 1);
    screen.press("preview.tmp");
    assert!(screen.app.is_picked(Junk::Temporary) && screen.app.prefs.stays.is_empty());
}

#[test]
fn what_was_just_thrown_away_stays_in_the_bin() {
    let mut screen = window(Section::Clean);
    assert!(screen.has("9.2 GB, over 1 month old"), "{:?}", screen.words());
    screen.press("Recycle Bin");
    assert!(screen.has("Over 1 month ago") && screen.has("lisbon raw.mkv"), "{:?}", screen.words());
    screen.hold("Hold to clear");
    assert_eq!(cleared(&screen).iter().filter(|name| name.contains("$Recycle.Bin")).count(), 5);
    // What's new is still there and can only go by hand, one by one.
    assert!(screen.has("Newer than 1 month, stays") && screen.has("birthday raw.mov") && screen.has("shopping.txt"), "{:?}", screen.words());
    assert_eq!((screen.app.share(Junk::Bin).offered, screen.app.picked_size()), (0, 0));
    screen.press_small("Bin");
    assert_eq!(screen.app.picked_size(), 0, "not all at once");
    screen.press("birthday raw.mov");
    assert_eq!(screen.app.picked_size(), 5940 << 20);
    screen.hold("Hold to clear");
    assert!(!screen.has("birthday raw.mov") && screen.has("shopping.txt"));
}

#[test]
fn how_long_the_bin_keeps_things_can_be_changed() {
    let mut screen = window(Section::Settings);
    let bin = |screen: &Screen| { let share = screen.app.share(Junk::Bin); (share.offered == share.whole, share.going == share.whole) };
    assert_eq!(bin(&screen), (false, false));
    screen.app.panel.as_mut().unwrap().scroll = 250.0;
    screen.wait(0.6);
    screen.press("Any time");
    assert_eq!((screen.app.prefs.bin_days, bin(&screen)), (0, (true, true)));
    screen.app.open_window(Section::Clean, Some('C'));
    screen.settle();
    screen.press("Recycle Bin");
    assert!(!screen.words().iter().any(|words| words.starts_with("Newer") || words.starts_with("Over ")) && screen.has("birthday raw.mov"));
}

#[test]
fn a_tick_picks_all_or_none_and_remembers_what_stays() {
    let mut screen = window(Section::Clean);
    let whole = screen.app.share(Junk::Temporary);
    screen.press("Temporary files");
    screen.press("kart-install.exe");
    let part = screen.app.share(Junk::Temporary);
    screen.press_small("Temporary");
    assert_eq!(screen.app.share(Junk::Temporary).going, 0);
    screen.press_small("Temporary");
    assert_eq!(screen.app.share(Junk::Temporary), part, "what was unpicked by hand stays that way");
    // Nothing's left of it: another press picks all of it.
    for name in ["preview.tmp", "orbiter-update.pak", "undo-7731.tmp", "clip-19.mp4", "setup_8841.log", "a81f.png"] {
        let at = screen.app.heaps[1].items().position(|(item, _)| item.path.ends_with(name)).unwrap();
        let path = screen.app.heaps[1].piles[0].files[at].path.clone();
        screen.app.prefs.stays.insert(path);
    }
    screen.app.weigh_up();
    screen.settle();
    assert_eq!(screen.app.share(Junk::Temporary).going, 0);
    screen.press_small("Temporary");
    assert_eq!(screen.app.share(Junk::Temporary), whole);
}

#[test]
fn escape_and_back_put_the_files_away() {
    let mut screen = window(Section::Clean);
    for way in 0..3 {
        screen.press("Crash reports");
        assert!(screen.has("Ridgeline.exe.4120.dmp") && !screen.has("Game leftovers"));
        match way { 0 => screen.key(Key::Escape), 1 => screen.click(pos2(226.0, 33.0)), _ => screen.press("Reports") }
        screen.wait(0.5);
        assert!(!screen.has("Ridgeline.exe.4120.dmp") && screen.has("Game leftovers") && screen.app.open, "way {way}: {:?}", screen.words());
    }
}

#[test]
fn the_popup_leads_to_the_files() {
    let mut screen = popup();
    screen.press("Clean up");
    let at = pos2(ROOM + WIDTH - 8.0 - 4.0 - 13.0, ROOM + 8.0 + 4.0 + 13.0);
    screen.click(at);
    assert!(screen.app.panel.is_some() && screen.has("lisbon raw.mkv"), "{:?}", screen.words());
}

#[test]
fn a_game_is_removed_by_steam_and_only_when_held() {
    let mut screen = window(Section::Drives);
    screen.press("Bladewake");
    assert!(screen.has("Not played since June"), "{:?}", screen.words());
    for _ in 0..2 { screen.press("Hold to remove") }
    assert!(screen.has("Bladewake") && screen.has("Steam asks once more"));
    assert!(screen.pc.removed.lock().unwrap().is_empty());
    screen.hold("Hold to remove");
    assert_eq!(screen.pc.removed.lock().unwrap().len(), 1);
}

#[test]
fn looking_inside_and_putting_a_video_in_the_bin() {
    let mut screen = window(Section::Drives);
    screen.press("Videos");
    // The way here, the folders in the list, and what each colour is.
    assert!(screen.has("C:") && screen.has("Holidays") && screen.has("100 GB") && screen.has("124 GB"), "{:?}", screen.words());
    screen.click(screen.line("Videos"));
    screen.line("Holidays");
    screen.press("Look inside");
    for words in ["C:", "Users", "sam", "Holidays", "birthday.mov"] { assert!(screen.has(words), "{words}: {:?}", screen.words()) }
    screen.click(screen.line("birthday.mov"));
    screen.press("Hold to remove");
    assert!(screen.has("Goes to the Recycle Bin") && screen.pc.removed.lock().unwrap().is_empty());
    screen.hold("Hold to remove");
    assert_eq!(*screen.pc.removed.lock().unwrap(), [PathBuf::from("C:/Users/sam/Videos/birthday.mov")]);
    assert!(!screen.has("birthday.mov") && screen.has("Holidays"), "{:?}", screen.words());
    screen.double(screen.line("Holidays"));
    assert!(screen.app.panel.as_ref().unwrap().path.len() == 3 && screen.has("lisbon.mkv"), "{:?}", screen.words());
    for _ in 0..3 { screen.key(Key::Escape) }
    assert!(screen.has("Orbiter") && screen.has("104 GB"), "{:?}", screen.words());
}

#[test]
fn windows_and_apps_cannot_be_put_in_the_bin() {
    let mut screen = window(Section::Drives);
    for kind in ["Windows", "Apps"] {
        screen.press(kind);
        // Every line there is, one after the other.
        let lines: Vec<Pos2> = screen.texts.iter().filter(|(words, place)| !words.ends_with('B') && place.left() > 240.0 && place.left() < 420.0 && place.top() > 100.0 && place.bottom() < 480.0).map(|(_, place)| place.center()).collect();
        assert!(!lines.is_empty(), "{kind}: {:?}", screen.words());
        for at in lines {
            screen.click(at);
            assert!(!screen.has("Hold to remove"), "{kind}: {:?}", screen.words());
        }
        while !screen.app.panel.as_ref().unwrap().is_calm() { screen.key(Key::Escape) }
    }
}

#[test]
fn starting_along_is_switched_after_a_yes() {
    let mut screen = window(Section::Startup);
    assert!(screen.has("3 heavy apps") && screen.has("6 start with Windows"));
    screen.press("Studio");
    assert!(screen.has("Stop starting Studio?"));
    screen.press("Cancel");
    assert!(screen.has("3 heavy apps"));
    screen.press("Studio");
    screen.press("Turn off");
    assert!(screen.has("2 heavy apps") && screen.has("5 start with Windows"));
    let start = screen.pc.starts(&HashMap::new()).into_iter().find(|start| start.name == "Studio").unwrap();
    assert!(!start.on);
}

#[test]
fn only_looking_changes_nothing() {
    let pc = machine::OnlyLooking(MadeUp::default());
    for heap in pc.heaps(Default::default()) { assert!(pc.clear(&heap).is_err()) }
    assert!(pc.recycle(Path::new("C:/x")).is_err());
    pc.uninstall(Some(101));
    assert!(!pc.may_start_along());
    let start = pc.starts(&HashMap::new()).remove(0);
    assert!(pc.set_start(&start, false).is_err() && pc.0.removed.lock().unwrap().is_empty());
}

#[test]
fn the_months_are_right() {
    let day = 86_400;
    let now = 1_798_300_012;
    assert_eq!(window::played(now - 190 * day, now), "Not played since June");
    assert_eq!(window::played(now - 400 * day, now), "Not played since 2025");
    assert_eq!(window::played(now - 3 * day, now), "Played this week");
    assert_eq!(window::played(0, now), "Never played");
    assert_eq!(window::played(now - 300 * day, now), "Not played since March");
}

#[test]
fn settings_do_what_they_say_and_are_kept() {
    let mut screen = window(Section::Settings);
    screen.press("Used");
    screen.press("USB drives");
    screen.app.panel.as_mut().unwrap().scroll = 250.0;
    screen.wait(0.6);
    screen.press("1 week");
    screen.press("Crash reports");
    assert!(screen.app.prefs.used && screen.app.prefs.usb && screen.app.prefs.rest_days == 7);
    assert_eq!(Prefs::load(&screen.folder.join("settings.json")), screen.app.prefs);
    assert!(!screen.app.is_picked(Junk::Reports) && screen.app.is_picked(Junk::Bin));
    // The one in the sidebar, not the choice on this page.
    let side = screen.texts.iter().find(|(words, _)| words == "Clean up").unwrap().1.center();
    screen.click(side);
    assert!(screen.words().iter().any(|words| words.ends_with("over 1 week old")), "{:?}", screen.words());
    screen.app.close();
    screen.open(false);
    assert!(screen.has("used") && screen.has("E:"));
}

#[test]
fn nothing_on_a_stick_can_be_removed() {
    let mut screen = Screen::new(1.0);
    screen.app.prefs.usb = true;
    screen.open(false);
    screen.press("E:");
    assert!(screen.has("21 GB free"));
    screen.app.see(closer_page::View::Folders);
    screen.settle();
    let whole = &screen.app.looks[&'E'].drive;
    let names: Vec<String> = whole.folders[0].inside.iter().map(|&at| whole.folders[at].name.to_string()).chain(whole.folders[0].files.iter().map(|file| file.name.to_string())).collect();
    for name in names {
        screen.click(screen.line(&name));
        assert!(screen.has("Show") && !screen.has("Hold to remove"), "{name}: {:?}", screen.words());
    }
}

#[test]
fn the_settings_say_that_nothing_goes_by_itself() {
    let mut screen = window(Section::Settings);
    screen.app.panel.as_mut().unwrap().scroll = 250.0;
    screen.wait(0.6);
    for words in ["Nothing goes by itself", "Recycle Bin", "Deleted over 1 month ago", "Temporary files", "Older than 2 days", "Crash reports", "Older than 3 months, you tick them"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    // That row only says what it is.
    let before = (screen.app.prefs.clone(), screen.app.picked.clone());
    screen.press("Old downloads");
    assert!((screen.app.prefs.clone(), screen.app.picked.clone()) == before && !screen.app.is_picked(Junk::Downloads));
    // The list below has one of those as well.
    let first = screen.texts.iter().find(|(words, _)| words == "6 months").unwrap().1.center();
    screen.click(first);
    assert!(screen.has("Older than 6 months, you tick them") && screen.app.prefs.old_days == 180);
    screen.app.panel.as_mut().unwrap().scroll = 600.0;
    screen.wait(0.6);
    for words in ["Lists in Drives", "Your photos, videos and documents", "The same file in two places, from 1 MB", "Folders that got bigger"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
}

#[test]
fn the_tile_says_how_old_downloads_are_and_has_room_for_it() {
    let mut screen = window(Section::Clean);
    assert!(screen.has("4.4 GB, over 3 months old"), "{:?}", screen.words());
    let mut heaps = screen.app.lists();
    for heap in &mut heaps { if heap.junk == Junk::Downloads { heap.size = (88 << 30) + (800 << 20); } }
    screen.app.take_heaps(heaps);
    screen.settle();
    assert!(screen.has("88.8 GB, over 3 months old"), "{:?}", screen.words());
}

#[test]
fn resetting_is_asked_about() {
    let mut screen = window(Section::Settings);
    (screen.app.prefs.still, screen.app.prefs.full_at, screen.app.prefs.twins_from) = (true, 10, 100);
    screen.app.closer.twins.insert('C', vec![]);
    for _ in 0..2 {
        screen.app.panel.as_mut().unwrap().scroll = 9999.0;
        screen.wait(0.5);
    }
    screen.press("Reset settings");
    assert!(screen.has("Reset all settings?"));
    screen.press("Cancel");
    assert_eq!(screen.app.prefs.full_at, 10);
    screen.press("Reset settings");
    screen.press("Reset");
    assert_eq!((screen.app.prefs.full_at, screen.app.prefs.still), (0, false));
    assert!(screen.app.closer.twins.is_empty(), "those are only the ones over 100 MB");
}

#[test]
fn it_tells_once() {
    let mut screen = popup();
    let app = &mut screen.app;
    (app.prefs.full_at, app.prefs.tell_starts, app.prefs.clear_at) = (10, true, 5);
    let space = |free: u64| Space { letter: 'C', name: "Windows".into(), free: free << 30, total: 100 << 30, loose: false };
    let start = |name: &str| Start { place: tidy::startup::Place::Mine, key: name.into(), name: name.into(), on: true, weight: None, picture: None };
    let found = |free: u64, names: &[&str], can_go: u64| settings::Found { spaces: vec![space(free)], starts: Some(names.iter().map(|name| start(name)).collect()), can_go: Some(can_go << 30) };
    assert!(app.judge(found(50, &["Studio"], 1)).is_empty(), "what's there at first isn't news");
    let told = app.judge(found(8, &["Studio", "Orbiter"], 9));
    assert_eq!(told.iter().map(|(title, _)| title.as_str()).collect::<Vec<_>>(), ["C: is nearly full", "Orbiter starts with Windows now", "9 GB can be cleared"]);
    assert!(app.judge(found(8, &["Studio", "Orbiter"], 9)).is_empty());
    assert!(app.judge(found(11, &["Studio"], 9)).is_empty(), "a little more room isn't enough to start over");
    assert!(app.judge(found(9, &["Studio"], 9)).is_empty());
    assert!(app.judge(found(40, &["Studio"], 1)).is_empty());
    assert_eq!(app.judge(found(9, &["Studio"], 6)).len(), 2);
}

#[test]
fn sounds_are_off_until_they_are_wanted() {
    let mut screen = window(Section::Clean);
    screen.press_tick("Old downloads");
    assert!(screen.app.heard.borrow().is_empty());
    screen.app.prefs.sounds = 35;
    screen.press_tick("Old downloads");
    screen.hold("Hold to clear");
    screen.press("Startup");
    assert_eq!(*screen.app.heard.borrow(), [Sound::Tick, Sound::Done, Sound::Page]);
}

#[test]
fn without_animations_everything_is_in_place_at_once() {
    let mut screen = Screen::new(1.0);
    screen.app.prefs.still = true;
    screen.window(Section::Drives);
    screen.press("Clean up");
    assert!(screen.app.entering.is_none() && screen.has("Recycle Bin"));
    motion::settle(false);
}

#[test]
fn a_popup_without_the_focus_goes_when_someone_clicks_beside_it() {
    let mut s = popup();
    assert!(s.app.open);
    s.tell.send(Event::Beside).unwrap();
    s.frame(Vec::new());
    assert!(!s.app.open);
    // The big one is an ordinary window, and stays.
    let mut s = window(Section::Settings);
    s.tell.send(Event::Beside).unwrap();
    s.wait(0.2);
    assert!(s.app.open && s.app.panel.is_some());
}

#[test]
fn it_finds_and_opens_with_only_the_keys() {
    let mut screen = popup();
    screen.keys();
    assert!(screen.has("Find anything") && screen.app.page == Page::Find);
    screen.write("orbi");
    assert!(!screen.has("Find anything"));
    let first = screen.app.finder.hits.0[0].clone();
    assert_eq!(first.name, "Orbiter");
    screen.key(Key::Enter);
    screen.settle();
    assert_eq!(*screen.pc.opened.lock().unwrap(), [first.target.clone()]);
    assert!(!screen.app.open);
    assert_eq!(screen.app.prefs.opened[&first.target.id()].0, 1);
    screen.keys();
    assert!(screen.app.finder.typed.is_empty() && screen.has("Orbiter"), "what was opened last comes first");
}

#[test]
fn the_arrows_go_through_what_was_found() {
    let mut screen = popup();
    screen.keys();
    let (apps, rest) = (screen.app.finder.hits.0.len(), screen.app.finder.hits.1.len());
    assert!(apps == 3 && rest > 1, "{apps} {rest}");
    screen.key(Key::ArrowRight);
    assert_eq!(screen.app.finder.at, 1);
    screen.key(Key::ArrowDown);
    assert_eq!(screen.app.finder.at, apps);
    screen.key(Key::ArrowDown);
    screen.key(Key::ArrowUp);
    screen.key(Key::ArrowUp);
    assert_eq!(screen.app.finder.at, 0);
    screen.write("d");
    screen.key(Key::Escape);
    assert!(screen.app.open && screen.app.finder.typed.is_empty());
    screen.key(Key::Escape);
    assert!(!screen.app.open);
}

#[test]
fn what_is_typed_before_find_is_drawn_counts() {
    let mut screen = popup();
    screen.keys();
    screen.app.close();
    screen.wait(0.5);
    screen.tell.send(Event::Keys).unwrap();
    // The window has the keyboard before the page has been drawn even once.
    screen.frame(vec![E::Text("cal".into())]);
    assert_eq!(screen.app.finder.typed, "cal");
}

#[test]
fn a_right_click_opens_the_menu_also_while_the_window_is_open() {
    let mut screen = popup();
    screen.window(Section::Settings);
    screen.open(true);
    assert!(screen.app.panel.is_none() && screen.words().iter().any(|word| word.starts_with("Quit")), "{:?}", screen.words());
}

/// Find while the files aren't there yet, and how they come.
fn before_files(typed: &str) -> Screen {
    let mut screen = popup();
    screen.keys();
    screen.write(typed);
    screen.app.finder.without_files();
    screen.wait(0.6);
    screen
}

fn files_come(screen: &mut Screen) {
    let still = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let files = screen.app.machine.files(false, &still);
    screen.app.tell.send(News::Files(still, Box::new(files))).unwrap();
    screen.wait(0.6);
}

#[test]
fn apps_do_not_wait_for_the_files() {
    let mut screen = before_files("");
    assert!(screen.has("Orbiter") && !screen.has("Looking") && !screen.has("Nothing found"));
    assert_eq!((screen.app.finder.hits.0.len(), screen.app.finder.hits.1.len()), (3, 0));
    files_come(&mut screen);
    assert_eq!((screen.app.finder.hits.0.len(), screen.app.finder.hits.1.len()), (3, 4));
    assert!(screen.delay > Duration::from_secs(5), "and then it's still: {:?}", screen.delay);
    screen.write("orb");
    screen.key(Key::Enter);
    screen.settle();
    assert_eq!(screen.pc.opened.lock().unwrap().len(), 1);
}

#[test]
fn what_is_there_already_stays_where_it_is_when_the_files_come() {
    let mut screen = before_files("or");
    let ids = |screen: &Screen| screen.app.finder.hits.0.iter().chain(&screen.app.finder.hits.1).map(|hit| hit.target.id()).collect::<Vec<_>>();
    let before = ids(&screen);
    assert_eq!(before.len(), 5, "there's room for files: {before:?}");
    screen.key(Key::ArrowDown);
    screen.key(Key::ArrowDown);
    assert_eq!(screen.app.finder.at, 4);
    files_come(&mut screen);
    let after = ids(&screen);
    assert!(after.len() == 7 && after[..5] == before, "{before:?} {after:?}");
    assert!(screen.app.finder.hits.1[2..].iter().all(|hit| hit.target.path().is_some()), "{after:?}");
    screen.key(Key::Enter);
    screen.settle();
    assert_eq!(screen.pc.opened.lock().unwrap()[0].id(), before[4]);
    // The next letters sort everything as always.
    screen.keys();
    screen.write("or");
    assert_ne!(ids(&screen)[3..5], before[3..]);
}

#[test]
fn it_only_says_that_nothing_is_found_once_the_files_are_there() {
    for only_apps in [false, true] {
        for (typed, there) in [("tram", true), ("zzqq", false)] {
            let mut screen = popup();
            screen.app.prefs.only_apps = only_apps;
            screen.keys();
            screen.write(typed);
            screen.app.finder.without_files();
            screen.wait(0.6);
            assert!(!screen.has("Nothing found"), "{typed}");
            screen.key(Key::Enter);
            screen.settle();
            assert!(screen.pc.opened.lock().unwrap().is_empty() && screen.app.open);
            files_come(&mut screen);
            assert_eq!((screen.has("Nothing found"), !screen.app.finder.hits.1.is_empty()), (!there, there), "{typed}");
        }
    }
}

#[test]
fn what_can_go_is_packed_while_it_is_closed() {
    let mut screen = window(Section::Clean);
    screen.press("Temporary files");
    screen.press("kart-install.exe");
    let look = |screen: &Screen| (screen.app.going().iter().map(|heap| (heap.junk, heap.items().map(|(item, fresh)| (item.clone(), fresh)).collect::<Vec<_>>())).collect::<Vec<_>>(), Junk::ALL.map(|junk| screen.app.share(junk)), screen.app.held_heaps());
    let before = look(&screen);
    let many = screen.app.heaps.iter().flat_map(Heap::items).count();
    let hollow = |screen: &Screen| screen.app.heaps.iter().flat_map(Heap::items).count() == 0;
    for round in 0..3 {
        screen.app.close();
        screen.settle();
        assert!(hollow(&screen) && screen.app.sweep.packed.0.as_ref().unwrap().takes() < 4000);
        assert_eq!(look(&screen), before);
        // Something about what goes changed while nobody looked.
        if round == 1 {
            screen.app.weigh_up();
            screen.settle();
            assert!(hollow(&screen));
        }
        screen.app.open_window(Section::Clean, None);
        screen.settle();
        assert_eq!(look(&screen), before);
        screen.press("Temporary files");
        assert!(screen.has("preview.tmp") && screen.app.heaps.iter().flat_map(Heap::items).count() == many);
    }
    // Straight from being packed to being cleared.
    screen.app.close();
    screen.settle();
    assert!(hollow(&screen));
    screen.app.clear();
    screen.settle();
    assert_eq!(screen.app.share(Junk::Temporary).going, 0);
    assert_eq!(*screen.pc.cleared.lock().unwrap(), before.0.iter().flat_map(|(_, items)| items.iter().map(|(item, _)| (item.path.clone(), item.size))).collect::<HashMap<_, _>>());
}

#[test]
fn the_files_are_packed_while_it_is_closed() {
    let mut screen = popup();
    screen.keys();
    screen.write("or");
    let found = |screen: &Screen| screen.app.finder.hits.1.iter().map(|hit| (hit.name.clone(), hit.target.id())).collect::<Vec<_>>();
    let before = found(&screen);
    assert!(before.iter().any(|(name, _)| name == "Orbit notes.pdf"));
    // They're packed beside everything else, so that's waited for by the clock.
    let packed = |screen: &mut Screen| {
        screen.settle();
        let since = Instant::now();
        while !screen.app.finder.index.files.is_empty() {
            assert!(since.elapsed() < Duration::from_secs(60), "they're never packed");
            std::thread::sleep(Duration::from_millis(5));
            screen.wait(0.1);
        }
    };
    for _ in 0..3 {
        screen.app.close();
        packed(&mut screen);
        assert!(screen.app.finder.known == (true, true));
        screen.keys();
        screen.write("or");
        assert_eq!(found(&screen), before);
    }
    // Closed and opened again before they were packed.
    screen.app.finder.without_files();
    files_come(&mut screen);
    screen.app.close();
    screen.keys();
    screen.write("or");
    screen.settle();
    assert_eq!(found(&screen), before);
    // Ones that come while it's closed.
    screen.app.close();
    screen.settle();
    screen.app.finder.without_files();
    files_come(&mut screen);
    packed(&mut screen);
    screen.keys();
    screen.write("or");
    assert_eq!(found(&screen), before);
}

#[test]
fn files_that_are_there_before_the_apps_wait_for_them() {
    let mut screen = popup();
    screen.keys();
    screen.app.finder.known.0 = false;
    screen.app.begin_find();
    screen.write("or");
    assert!(screen.has("Looking") && screen.app.finder.hits.1.is_empty());
    screen.key(Key::Enter);
    screen.settle();
    assert!(screen.pc.opened.lock().unwrap().is_empty());
}

#[test]
fn find_is_still_while_nothing_is_typed() {
    let mut screen = popup();
    screen.keys();
    screen.frame(Vec::new());
    assert!(screen.delay > Duration::from_secs(5), "{:?}", screen.delay);
}

#[test]
fn the_keys_put_the_settings_away() {
    let mut screen = window(Section::Settings);
    screen.keys();
    assert!(screen.app.panel.is_none() && screen.has("Find anything"));
}

#[test]
fn going_back_is_asked_about() {
    let mut screen = window(Section::Backup);
    assert!(screen.has("What you picked is safe"), "{:?}", screen.words());
    screen.press("Ridgeline");
    screen.press("Go back");
    screen.press("Cancel");
    assert!(screen.pc.went_back.lock().unwrap().is_empty());
    screen.press("Go back");
    screen.press("Go back");
    assert_eq!(screen.pc.went_back.lock().unwrap().len(), 1);
    screen.key(Key::Escape);
    screen.settle();
    assert!(screen.has("What you picked is safe"));
}

#[test]
fn stopping_is_asked_about_and_only_forgets() {
    let mut screen = window(Section::Backup);
    screen.press("Orbiter");
    screen.press("Stop copying");
    screen.press("Cancel");
    assert_eq!(screen.app.keeping.kept.items.len(), 5);
    screen.press("Stop copying");
    screen.press("Stop");
    assert!(screen.app.keeping.kept.items.len() == 4 && screen.app.keeping.kept.items.iter().all(|item| item.name != "Orbiter"));
    assert!(screen.app.folder.join("backup.json").exists());
}

#[test]
fn what_is_taken_off_the_list_is_not_copied_any_more() {
    let mut screen = window(Section::Backup);
    screen.app.prefs.often = tidy::prefs::Often::ByHand;
    let pc = screen.pc.clone();
    let copied = || std::mem::take(&mut *pc.copied.lock().unwrap());
    // One that's still to come, while the first one is copied.
    let first = pc.gate.lock().unwrap();
    screen.begin("Copy now");
    screen.press("Orbiter");
    screen.press("Stop copying");
    screen.press("Stop");
    drop(first);
    screen.end();
    assert_eq!(copied(), ["Ridgeline", "Bladewake", "Documents", "Pictures"]);
    // The one that's being copied. The others are copied all the same.
    let first = pc.gate.lock().unwrap();
    screen.begin("Copy now");
    screen.press("Ridgeline");
    screen.press("Stop copying");
    screen.press("Stop");
    assert!(screen.app.keeping.copying.as_ref().unwrap().1.stop.load(Ordering::Relaxed));
    drop(first);
    screen.end();
    assert_eq!(copied(), ["Ridgeline", "Bladewake", "Documents", "Pictures"]);
    assert!(screen.app.keeping.copying.is_none() && screen.app.keeping.kept.items.iter().all(|item| item.trouble.is_none()));
}

#[test]
fn what_is_added_while_something_is_copied_comes_after_it() {
    let mut screen = window(Section::Backup);
    screen.app.prefs.often = tidy::prefs::Often::ByHand;
    let pc = screen.pc.clone();
    let first = pc.gate.lock().unwrap();
    screen.begin("Copy now");
    screen.press("Add");
    screen.press("Kart Club");
    let button = screen.texts.iter().filter(|(words, _)| words == "Add").map(|(_, at)| at.center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    screen.click(button);
    assert_eq!(screen.app.keeping.kept.items.len(), 6);
    drop(first);
    screen.end();
    assert_eq!(pc.copied.lock().unwrap().iter().filter(|folder| *folder == "Kart Club").count(), 1);
    assert!(screen.app.keeping.copying.is_none() && screen.app.keeping.kept.items[5].sure > 0);
}

#[test]
fn nothing_is_copied_until_something_is_picked() {
    let mut screen = Screen::new(1.0);
    screen.app.keeping.kept.items.clear();
    screen.app.copy_if_due();
    assert!(screen.app.keeping.copying.is_none() && !screen.app.copies_by_itself());
    screen.window(Section::Backup);
    assert!(screen.has("Keep it safe") && !screen.has("Start"));
    let name = screen.app.keeping.offers.as_ref().unwrap()[0].name.clone();
    screen.press(&name);
    screen.press("Start");
    assert_eq!(screen.app.keeping.kept.items.len(), 1);
    assert!(screen.app.keeping.kept.items[0].sure > 0 && screen.app.prefs.copy_to == Some('D'));
}

#[test]
fn it_says_once_that_copying_stopped() {
    let mut screen = popup();
    screen.app.keeping.kept.items[0].sure = 1000;
    screen.app.keeping.kept.items[0].trouble = Some(tidy::backup::Trouble::Away);
    screen.app.copied_all(false);
    assert!(screen.app.prefs.told_copies);
    for item in &mut screen.app.keeping.kept.items {
        (item.sure, item.trouble) = (screen.pc.now, None);
    }
    screen.app.copied_all(false);
    assert!(!screen.app.prefs.told_copies);
}

#[test]
fn another_drive_knows_nothing_yet() {
    let mut screen = popup();
    screen.app.prefs.often = tidy::prefs::Often::ByHand;
    screen.app.move_copies(To::Drive('E'));
    assert!(screen.app.keeping.kept.items.iter().all(|item| item.sure == 0 && item.copies == 0));
}

#[test]
fn before_typing_it_can_show_only_apps() {
    let mut screen = popup();
    screen.app.prefs.only_apps = true;
    screen.keys();
    assert_eq!((screen.app.finder.hits.0.len(), screen.app.finder.hits.1.len()), (9, 0));
    screen.key(Key::ArrowDown);
    screen.key(Key::ArrowDown);
    screen.key(Key::ArrowDown);
    assert_eq!(screen.app.finder.at, 6);
    screen.key(Key::ArrowUp);
    assert_eq!(screen.app.finder.at, 3);
    screen.write("orb");
    assert!(!screen.app.finder.hits.1.is_empty(), "files are still found");
}

#[test]
fn a_name_too_long_for_a_tile_keeps_its_last_words() {
    let kept = |name: &str| {
        let letters: Vec<char> = name.chars().collect();
        find_page::last_words(&letters, |words| words.chars().count() <= 13).map(|at| letters[at..].iter().collect::<String>())
    };
    assert_eq!(kept("Age of Mythology: Extended Edition").as_deref(), Some("Edition"));
    assert_eq!(kept("Age of Mythology: Retold").as_deref(), Some("Retold"));
    assert_eq!(kept("Call of Duty: Black Ops II - Multiplayer").as_deref(), Some("Multiplayer"));
    assert_eq!(kept("Onelongwordwithoutanybreaks"), None);
}

#[test]
fn a_folder_that_went_while_the_drive_was_gone_through_again() {
    let mut screen = window(Section::Drives);
    // It isn't there any more, so nothing else may be taken for it.
    let many = |screen: &Screen| screen.app.looks[&'C'].drive.folders.iter().filter(|folder| folder.total() > 0).count();
    let before = many(&screen);
    screen.app.tell.send(News::Gone('C', vec![("C:/Users/sam/Videos/Old trips".into(), 1 << 30, Ok(()))])).unwrap();
    screen.settle();
    assert_eq!(many(&screen), before);
    assert!(screen.has("Orbiter"), "{:?}", screen.words());
}

#[test]
fn nothing_goes_by_rules_that_were_just_changed() {
    let mut screen = window(Section::Settings);
    screen.app.panel.as_mut().unwrap().scroll = 250.0;
    screen.wait(0.6);
    // Answers for the old rules are still on their way.
    (screen.app.asked, screen.app.fresh) = (2, Some(Instant::now()));
    let at = screen.place("1 week");
    screen.point(at);
    for pressed in [true, false] {
        screen.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }
    assert!(screen.app.prefs.rest_days == 7 && screen.app.picked_size() == 0);
    let old = screen.pc.heaps(Default::default());
    screen.app.tell.send(News::Heaps(old)).unwrap();
    screen.frame(Vec::new());
    assert_eq!(screen.app.picked_size(), 0, "these were counted by the old ones");
    screen.app.tell.send(News::Starts(vec![])).unwrap();
    screen.settle();
    assert!(screen.app.picked_size() > 0 && !screen.app.starts.is_empty(), "and then it's asked again");
}

#[test]
fn a_folder_picked_while_it_still_looks_for_saves_stays_picked() {
    let mut screen = window(Section::Backup);
    screen.press("Add");
    let found = screen.app.keeping.offers.take().unwrap();
    screen.app.picked_folder(Some(("C:/Users/sam/Projects".into(), 5)));
    screen.app.offered(found.clone());
    let names = |screen: &Screen| screen.app.keeping.picked.iter().map(|at| screen.app.keeping.offers.as_ref().unwrap()[*at].name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&screen), ["Projects"]);
    screen.app.offered(found.clone());
    assert_eq!((names(&screen), screen.app.keeping.offers.as_ref().unwrap().len()), (vec!["Projects".to_owned()], found.len() + 1));
}

#[test]
fn the_version_that_was_chosen_stays_chosen() {
    let mut screen = window(Section::Backup);
    screen.press("Ridgeline");
    let (folder, before) = screen.app.keeping.copies.clone().unwrap();
    screen.app.keeping.chosen = 2;
    let new = tidy::backup::Copy { at: before[0].at + 99, ..before[0].clone() };
    screen.app.seen_copies(folder.clone(), [vec![new], before.clone()].concat());
    assert_eq!(screen.app.keeping.copies.as_ref().unwrap().1[screen.app.keeping.chosen], before[2]);
    // A late answer about another one doesn't leave this page looking for ever.
    screen.app.seen_copies("Orbiter".into(), vec![]);
    assert_eq!(screen.app.keeping.copies.as_ref().unwrap().0, folder);
}

#[test]
fn nothing_goes_back_while_something_is_copied() {
    let mut screen = window(Section::Backup);
    screen.press("Ridgeline");
    screen.press("Go back");
    let yes = screen.place("Go back");
    // The hour is over just now.
    screen.app.keeping.copying = Some(("Orbiter".into(), Default::default()));
    screen.click(yes);
    assert!(screen.pc.went_back.lock().unwrap().is_empty());
}

#[test]
fn another_drive_gets_its_copies_once_the_last_ones_have_stopped() {
    let mut screen = popup();
    let progress = Arc::new(Progress::default());
    screen.app.keeping.copying = Some(("Ridgeline".into(), progress.clone()));
    screen.app.move_copies(To::Drive('E'));
    assert!(progress.stop.load(Ordering::Relaxed));
    let folder = screen.app.keeping.kept.items[0].folder.clone();
    // This one was done already, but on the other drive.
    let done = tidy::backup::Done { new: true, missed: 0, size: 1, copies: 1 };
    screen.app.tell.send(News::Copied(folder, To::Drive('D'), Ok(done))).unwrap();
    screen.frame(Vec::new());
    assert_eq!(screen.app.keeping.kept.items[0].sure, 0, "nothing's on the new one yet");
    screen.app.tell.send(News::CopiedAll(true)).unwrap();
    screen.settle();
    assert!(screen.app.keeping.copying.is_none() && screen.app.keeping.kept.items.iter().all(|item| item.sure > 0));
}

#[test]
fn one_that_cannot_be_copied_does_not_make_every_day_every_hour() {
    let mut screen = popup();
    screen.app.prefs.often = tidy::prefs::Often::Daily;
    let hour_ago = screen.pc.now - 3600;
    for item in &mut screen.app.keeping.kept.items { item.sure = hour_ago }
    screen.app.keeping.kept.items[0].sure = 1000;
    screen.app.copy_if_due();
    screen.settle();
    let sure: Vec<u64> = screen.app.keeping.kept.items.iter().map(|item| item.sure).collect();
    assert_eq!(sure, [screen.pc.now, hour_ago, hour_ago, hour_ago, hour_ago]);
}

#[test]
fn what_was_cleared_while_it_was_counted_is_counted_again() {
    let mut screen = popup();
    // An answer from before the clearing is still on its way.
    let old = screen.pc.heaps(Default::default());
    (screen.app.asked, screen.app.fresh) = (2, Some(Instant::now()));
    for heap in &old { screen.pc.clear(heap).unwrap(); }
    for news in [News::Cleared(Ok(1)), News::Heaps(old), News::Starts(vec![])] { screen.app.tell.send(news).unwrap(); }
    screen.settle();
    assert_eq!(screen.app.picked_size(), 0);
}

#[test]
fn the_rings_fill_from_empty_each_time_it_opens() {
    let mut s = popup();
    let space = s.app.spaces[0].clone();
    let part = space.used() as f32 / space.total as f32;
    let full = |s: &Screen| motion::follow(&s.ctx, Id::unique(("ring", space.letter)).with("full"), part, 0.5);
    assert_eq!(full(&s), part);
    s.tell.send(Event::Closed).unwrap();
    s.frame(Vec::new());
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(Vec::new());
    s.tell.send(Event::Shown).unwrap();
    s.frame(Vec::new());
    s.frame(Vec::new());
    assert!(full(&s) < part * 0.5, "{} of {part}", full(&s));
    s.wait(0.6);
    assert_eq!(full(&s), part);
}

/// The tiles reach down to the bottom of the big window, so a message there would hide one of the sizes.
#[test]
fn a_message_covers_nothing_on_a_page() {
    for section in [Section::Drives, Section::Clean, Section::Apps, Section::Startup, Section::Backup, Section::Settings, Section::About] {
        let mut s = window(section);
        for words in ["Cleared 14.9 GB", "Some of it is in use, and that couldn’t be moved to the Recycle Bin just now"] {
            s.app.say(words);
            s.app.toast.as_mut().unwrap().since -= Duration::from_millis(500);
            s.frame(Vec::new());
            let own = s.texts.iter().find(|(t, _)| t == words).unwrap().1.expand2(vec2(15.0, 8.5));
            let under: Vec<_> = s.texts.iter().filter(|(t, place)| t != words && place.intersects(own)).collect();
            assert!(under.is_empty(), "{section:?}: {under:?}");
        }
    }
}

fn seeing(view: closer_page::View) -> Screen {
    let mut screen = window(Section::Drives);
    screen.app.see(view);
    screen.settle();
    screen
}

#[test]
fn a_drive_can_be_seen_in_every_way() {
    use closer_page::View;
    for (view, words) in [(View::Folders, "Program Files (x86)"), (View::Kinds, ".pak"), (View::Biggest, "world.pak"), (View::Twins, "Pick the sure ones"), (View::Untouched, "pc-old.zip"), (View::Grew, "38 GB more")] {
        let mut screen = seeing(view);
        assert!(screen.has(words), "{view:?}: {:?}", screen.words());
        if view != View::Biggest { assert!(screen.delay > Duration::from_secs(60), "{view:?} keeps moving") }
        screen.press("D:");
        assert!(!screen.has("Clips") && screen.app.panel.as_ref().unwrap().letter == 'D');
        screen.key(Key::Escape);
        assert_eq!(screen.app.panel.is_some(), !view.is_whole(), "Escape goes back from a list first");
    }
}

#[test]
fn a_file_goes_to_the_bin_from_the_list_when_held() {
    let mut screen = seeing(closer_page::View::Biggest);
    // It can be typed right away.
    screen.write("lisbon");
    assert!(screen.has("lisbon.mkv") && !screen.has("world.pak"), "{:?}", screen.words());
    screen.press("lisbon.mkv");
    assert!(screen.has("14 GB picked"));
    assert!(screen.has("1 file, to the Recycle Bin"));
    screen.press("Hold to remove");
    assert!(screen.pc.removed.lock().unwrap().is_empty());
    screen.hold("Hold to remove");
    assert_eq!(*screen.pc.removed.lock().unwrap(), [PathBuf::from("C:/Users/sam/Videos/Holidays/lisbon.mkv")]);
    assert!(!screen.has("lisbon.mkv") && screen.has("14 GB in the Recycle Bin"), "{:?}", screen.words());
    screen.key(Key::Escape);
    assert!(screen.has("world.pak"), "Escape clears what's typed first: {:?}", screen.words());
    screen.key(Key::Escape);
    assert!(screen.has("110 GB"), "the map knows it too: {:?}", screen.words());
}

#[test]
fn what_windows_and_games_need_cannot_be_picked() {
    let mut screen = seeing(closer_page::View::Biggest);
    for words in ["all.dll", "world.pak", "studio.bin"] {
        screen.press(words);
        assert!(screen.app.closer.picked.is_empty(), "{words}");
    }
}

#[test]
fn one_of_the_same_files_always_stays() {
    let mut screen = seeing(closer_page::View::Twins);
    assert!(screen.has("28 GB is there twice"), "{:?}", screen.words());
    screen.press("Downloads");
    screen.press("Documents / Orbiter");
    assert_eq!(screen.words().iter().filter(|words| **words == "Stays").count(), 1);
    screen.press("Desktop / Old");
    assert!(screen.has("One of them has to stay") && screen.app.closer.picked.len() == 2);
    screen.press("Desktop / Old");
    assert_eq!(screen.app.closer.picked.len(), 2);
    screen.hold("Hold to remove");
    assert_eq!(screen.pc.removed.lock().unwrap().len(), 2);
    assert!(!screen.has("mods.zip") && screen.has("alps.mkv") && screen.has("24 GB is there twice"));
}

#[test]
fn picking_the_sure_ones_leaves_the_best() {
    let mut screen = seeing(closer_page::View::Twins);
    screen.press("Pick the sure ones");
    let mut picked: Vec<String> = screen.app.closer.picked.keys().map(|path| path.to_string_lossy().replace('\\', "/")).collect();
    picked.sort();
    assert_eq!(picked, ["C:/Users/sam/Desktop/Old/mods.zip", "C:/Users/sam/Downloads/alps (1).mkv", "C:/Users/sam/Downloads/mods.zip"]);
}

#[test]
fn folders_open_down_to_their_files() {
    let mut screen = seeing(closer_page::View::Folders);
    for name in ["Users", "sam", "Videos", "Clips"] { screen.click(screen.line(name)) }
    screen.click(screen.line("best of.mp4"));
    screen.hold("Hold to remove");
    assert!(!screen.has("best of.mp4") && screen.has("finals.mp4"), "{:?}", screen.words());
    assert_eq!(screen.pc.removed.lock().unwrap().len(), 1);
    // Pressed once more, a folder closes again.
    for _ in 0..2 { screen.click(screen.line("Users")) }
    assert!(screen.texts.iter().filter(|(words, _)| words == "sam").all(|(_, place)| place.left() > 520.0), "{:?}", screen.texts);
    // A game goes by Steam, and what's Windows' stays.
    screen.app.closer.inside.select(&screen.ctx, "C:/Program Files (x86)/Steam/steamapps/common/Ridgeline".into());
    screen.app.closer.inside.renew();
    screen.settle();
    screen.click(screen.line("Windows"));
    assert!(screen.has("Show") && !screen.has("Hold to remove"), "{:?}", screen.words());
}

#[test]
fn an_ending_leads_to_its_files() {
    let mut screen = seeing(closer_page::View::Kinds);
    screen.press(".mkv");
    assert!(screen.has("Biggest files") && screen.has("alps.mkv") && !screen.has("world.pak"));
    screen.press("Zips");
    assert!(screen.has("Nothing like that over 1 MB"));
}

#[test]
fn what_grew_is_told_by_name() {
    let mut screen = seeing(closer_page::View::Grew);
    for words in ["Kart Club", "+41 GB", "Clips", "+9 GB", "Chat", "−16 GB", "than a week ago"] { assert!(screen.has(words), "{words}: {:?}", screen.words()) }
    screen.press("Month");
    assert!(screen.has("than a month ago"));
    screen.app.looks.get_mut(&'C').unwrap().days.clear();
    screen.settle();
    assert!(screen.has("Tidy remembers from today on"));
}

/// A new version, as if it had been found.
pub fn found(s: &Screen, stage: Stage) {
    s.app.updates.pretend("9.8.7", &["Finds more games", "Quicker to look"], stage);
}

#[test]
fn a_new_version_is_told_about_on_the_corner() {
    let mut s = popup();
    let (words, size) = (s.words().len(), s.size());
    found(&s, Stage::Found);
    s.wait(0.5);
    // Only the badge: the popup keeps its size and its words.
    assert_eq!((s.words().len(), s.size()), (words, size));
    assert!(s.delay > Duration::from_secs(3600), "it rests");
    // The half of it that's outside the popup counts as well, and doesn't close it.
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    assert_eq!(s.words(), ["Tidy 9.8.7", "Finds more games", "Quicker to look", "Later", "Update"]);
    s.press("Update");
    assert_eq!(s.app.updates.stage(), Stage::Getting(0));
    for (stage, words) in [
        (Stage::Getting(62), &["Getting 9.8.7", "62%", "Stop"][..]),
        (Stage::Ready, &["Got 9.8.7", "Waits until it’s free", "Stop"]),
        (Stage::Starting, &["Starting 9.8.7", "One moment"]),
        (Stage::Trouble("It didn’t start. The old one is back".into()), &["Didn’t update", "It didn’t start. The old one is back", "Later", "Again"]),
        (Stage::Done, &["Tidy is up to date", "This is the new version", "OK"]),
    ] {
        found(&s, stage.clone());
        s.wait(0.5);
        assert_eq!(s.words(), words);
        assert!(s.delay > Duration::from_secs(3600), "{stage:?} wants another frame");
        let sheet = Rect::from_min_size(Pos2::ZERO, s.size()).shrink(ROOM + 7.0);
        assert!(s.texts.iter().all(|(_, rect)| sheet.contains_rect(*rect)), "{stage:?} sticks out");
    }
    // Once it's been read that it's up to date, that goes.
    s.press("OK");
    s.wait(0.5);
    assert_ne!(s.app.updates.stage(), Stage::Done);
    assert_eq!((s.app.page, s.size()), (Page::Main, size));
}

/// The badge goes, and it can still be had from the menu and from the About page.
#[test]
fn later_leaves_it_one_press_away() {
    let mut s = popup();
    let size = s.size();
    found(&s, Stage::Found);
    s.wait(0.5);
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    s.press("Later");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page, s.size()), (Stage::Quiet, Page::Main, size));
    assert!(!s.app.updates.dot());
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    assert!(!notice::on_badge(&s.app.updates, sheet, sheet.right_top()));
    s.open(true);
    assert_eq!(s.words()[0], "Update to 9.8.7");
    s.press("Update to 9.8.7");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page), (Stage::Getting(0), Page::News));
    // Stopped, it's as left alone as before.
    s.press("Stop");
    found(&s, Stage::Quiet);
    s.wait(0.5);
    assert!(s.words().contains(&"Update") && s.words().contains(&"Later"));
    s.app.open_window(Section::About, None);
    s.settle();
    assert!(s.words().contains(&"Tidy 9.8.7") && s.words().contains(&"Update"), "{:?}", s.words());
    // Escape goes back to the popup first.
    s.app.close();
    s.open(false);
    s.app.page = Page::News;
    s.wait(0.3);
    s.key(Key::Escape);
    assert_eq!(s.app.page, Page::Main);
}

/// The bar and Alt + F4 can ask for it, also when nothing is drawn.
#[test]
fn closing_a_window_leaves_tidy_running() {
    let mut s = popup();
    for big in [false, true] {
        if big {
            s.app.open_window(Section::Settings, None);
        }
        let mut input = RawInput::default();
        input.viewports.entry(input.viewport_id).or_default().events.push(egui::ViewportEvent::Close);
        let out = s.ctx.clone().run_logic(&input, |ctx| s.app.asked_to_close(ctx));
        assert!(out.viewport_commands.values().flatten().any(|command| *command == egui::ViewportCommand::CancelClose), "all of Tidy would end");
        assert!(s.app.panel.is_none());
    }
}

/// Every time it opens until there's an answer, and never after.
#[test]
fn it_asks_once_how_someone_wants_new_versions() {
    const ASKS: &str = "Keep Tidy up to date?";
    for (answer, on, auto) in [("Automatically", true, true), ("Just tell me", true, false), ("No", false, false)] {
        let mut s = Screen::new(1.0);
        s.open(false);
        let (small, page) = (s.size(), s.app.page);
        assert!(!s.words().contains(&ASKS));
        s.app.updates.pretend_new();
        for _ in 0..2 {
            s.app.close();
            s.open(false);
            assert_eq!(s.size() - small, vec2(0.0, 114.0));
            assert!(s.words().contains(&ASKS) && s.app.page == page);
            assert!(!s.app.updates.on() && !s.folder.join("updates.json").exists(), "nothing goes online before that");
        }
        // Beside its buttons nothing happens, and the popup stays.
        s.press(ASKS);
        assert!(s.app.updates.asks() && s.words().contains(&ASKS) && s.app.page == page);
        s.press(answer);
        s.wait(0.5);
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, auto));
        assert!(!s.words().contains(&ASKS) && s.app.page == page);
        s.app.close();
        s.open(false);
        assert!(!s.words().contains(&ASKS) && s.size() == small);
        s.window(Section::About);
        s.press("Update automatically");
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, !auto));
    }
}

#[test]
fn looking_for_versions_is_off_until_its_switched_on() {
    let mut s = window(Section::About);
    let said = s.folder.join("updates.json");
    assert!(!s.app.updates.on() && !said.exists());
    s.press("Tell me about new versions");
    assert!(s.app.updates.on() && std::fs::read_to_string(&said).unwrap().contains("\"on\": true"));
    found(&s, Stage::Found);
    s.wait(0.5);
    assert!(s.has("Quicker to look") && !s.words().iter().any(|words| words.starts_with("New in")));
    s.press("Tell me about new versions");
    assert!(!s.app.updates.on());
    // Putting everything back switches it off too.
    s.press("Tell me about new versions");
    s.app.open_window(Section::Settings, None);
    for _ in 0..2 {
        s.app.panel.as_mut().unwrap().scroll = 9999.0;
        s.settle();
    }
    s.press("Reset settings");
    s.press("Reset");
    assert!(!s.app.updates.on());
}

/// Not in the middle of clearing or copying.
#[test]
fn a_new_version_waits_until_its_done() {
    let mut s = popup();
    assert!(s.app.is_free());
    s.app.clearing = true;
    assert!(!s.app.is_free());
    s.app.clearing = false;
    s.app.keeping.copying = Some(("Orbiter".into(), Default::default()));
    assert!(!s.app.is_free());
    s.app.keeping.copying = None;
    s.app.busy.fetch_add(1, Ordering::Relaxed);
    assert!(!s.app.is_free());
}

fn cloud() -> To {
    To::Folder { name: "Google Drive".into(), path: "/My Drive".into() }
}

#[test]
fn copies_go_where_kit_says_and_nothing_goes_by_itself() {
    let mut screen = Screen::new(1.0);
    screen.app.keeping.kept.items.clear();
    *screen.pc.kit.lock().unwrap() = Some(cloud());
    screen.app.see_drives();
    screen.app.copy_if_due();
    assert!(screen.app.keeping.copying.is_none() && screen.app.prefs.copy_kit.is_none());
    screen.window(Section::Backup);
    assert!(screen.has("Press what should be copied to Google Drive"), "{:?}", screen.words());
    let name = screen.app.keeping.offers.as_ref().unwrap()[0].name.clone();
    screen.press(&name);
    screen.press("Start");
    assert!(screen.has("Copied to Google Drive just now"), "{:?}", screen.words());
    assert!(screen.app.prefs.copy_kit == Some(cloud()) && screen.app.prefs.copy_to.is_none());
}

#[test]
fn copies_move_along_when_kit_changes_its_place() {
    let mut screen = popup();
    *screen.pc.kit.lock().unwrap() = Some(cloud());
    screen.app.see_drives();
    screen.app.move_copies(cloud());
    screen.settle();
    assert!(screen.app.keeping.kept.items.iter().all(|item| item.sure > 0));
    screen.app.prefs.often = tidy::prefs::Often::ByHand;
    // Another place there, which may be a drive.
    *screen.pc.kit.lock().unwrap() = Some(To::Drive('E'));
    screen.app.see_drives();
    assert!(screen.app.copies_to() == Some(To::Drive('E')) && screen.app.prefs.copy_kit == Some(To::Drive('E')));
    assert!(screen.app.keeping.kept.items.iter().all(|item| item.sure == 0));
    // None any more, or Kit is gone: they stay with the last one.
    *screen.pc.kit.lock().unwrap() = None;
    screen.app.see_drives();
    assert_eq!(screen.app.copies_to(), Some(To::Drive('E')));
}

#[test]
fn a_drive_that_was_picked_here_stays_whatever_kit_says() {
    let mut screen = popup();
    screen.app.move_copies(To::Drive('D'));
    *screen.pc.kit.lock().unwrap() = Some(cloud());
    screen.app.see_drives();
    assert_eq!(screen.app.copies_to(), Some(To::Drive('D')));
    // Both can be picked in the settings, and going back to how the app came changes neither.
    screen.app.move_copies(cloud());
    screen.app.prefs.reset();
    assert_eq!(screen.app.copies_to(), Some(cloud()));
}

#[test]
fn the_map_leaves_the_backup_alone() {
    let mut screen = window(Section::Drives);
    screen.app.panel.as_mut().unwrap().letter = 'D';
    let drive = Drive::of(&[("Mine/Cloud/Tidy Backup/PC/Pictures/Newest/a.jpg", 5 << 30), ("Mine/Other/b.jpg", 5 << 30)]);
    let look = Look { days: vec![], drive, games: vec![] };
    let may = |place: &str| {
        let at = look.drive.find(&place.split('/').map(str::to_owned).collect::<Vec<_>>()).unwrap();
        screen.app.may_go(&look, 'D', &look.drive.path(at), Some(at)).is_some()
    };
    assert!(may("Mine/Other"));
    for place in ["Mine/Cloud", "Mine/Cloud/Tidy Backup", "Mine/Cloud/Tidy Backup/PC/Pictures"] { assert!(!may(place), "{place}") }
}

#[test]
fn copies_go_on_after_the_clock_was_wrong() {
    let mut screen = popup();
    let later = screen.app.now() + 30 * 86_400;
    screen.app.keeping.kept.items.iter_mut().for_each(|item| item.sure = later);
    // Also without copying by itself it doesn't say that all is safe.
    screen.app.see_drives();
    assert!(screen.app.keeping.kept.items.iter().all(|item| item.sure == 0));
    screen.app.copy_if_due();
    assert!(screen.app.keeping.copying.is_some());
    (screen.app.prefs.clear_at, screen.app.prefs.counted) = (1, later);
    screen.app.check();
    assert_eq!(screen.app.prefs.counted, screen.pc.now);
}

#[test]
fn pictures_of_games_are_only_held_while_the_window_is_open() {
    let mut screen = popup();
    let held = |screen: &Screen| ['C', 'D'].map(|letter| screen.app.looks[&letter].games.iter().filter(|game| game.texture.is_some()).count());
    let known = |screen: &Screen| ['C', 'D'].map(|letter| screen.app.looks[&letter].games.iter().filter(|game| game.art.is_some()).count());
    let before: usize = screen.paper.textures.values().map(|(_, dots)| dots.len() * 4).sum();
    assert_eq!((held(&screen), known(&screen)), ([0, 0], [4, 7]), "they're ready, but not opened");
    screen.app.open_window(Section::Settings, None);
    screen.settle();
    assert_eq!(held(&screen), [0, 0], "nothing on that page shows them");
    screen.app.close();
    screen.window(Section::Drives);
    assert_eq!(held(&screen), [4, 0]);
    screen.press("D:");
    screen.settle();
    assert_eq!(held(&screen), [4, 7]);
    screen.key(Key::Escape);
    screen.settle();
    assert_eq!((held(&screen), known(&screen)), ([0, 0], [4, 7]));
    screen.open(false);
    let left: usize = screen.paper.textures.values().map(|(_, dots)| dots.len() * 4).sum();
    assert!(left < before + (1 << 19), "{left} and {before}");
}

#[test]
fn a_picture_that_was_put_away_looks_the_same() {
    let face = fitting(MadeUp::default().art(105).unwrap(), 1000);
    let ctx = egui::Context::default();
    let packed = parts::Packed::of(&face, None).unwrap();
    let back = packed.open().unwrap();
    assert_eq!(back.resolution(), [face.width() as usize, face.height() as usize]);
    let apart: f64 = back.pixels().iter().zip(face.pixels()).flat_map(|(a, b)| (0..3).map(move |i| f64::from(a.to_array()[i].abs_diff(b.0[i])).powi(2))).sum::<f64>() / (back.pixels().len() * 3) as f64;
    // Over 40 dB, which is where nobody sees a difference any more.
    assert!(apart < 6.5, "{apart}");
    assert!(packed.weight() * 6 < back.pixels().len() * 4, "{}", packed.weight());
    assert!(parts::Packed::show(&ctx, &[&packed, &packed]).iter().all(Option::is_some));
}

#[test]
fn a_cover_fits_a_tile_of_any_width() {
    let screen = popup();
    let face = Face::new(&screen.ctx, &fitting(image::RgbaImage::from_pixel(1920, 620, image::Rgba([90, 20, 200, 255])), 1000), None);
    let painter = Painter::new(screen.ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
    for wide in 100..=620 {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(wide as f32, 30.0));
        game_cover(&painter, rect, rect.size(), round(10.0), &face, 1.0, 0.0);
    }
}

#[test]
fn what_is_held_never_turns_into_something_else() {
    let mut screen = window(Section::Drives);
    screen.press("Videos");
    screen.press("100 GB");
    screen.press("Look inside");
    screen.press("Clips");
    let at = screen.place("Hold to remove");
    screen.point(at);
    screen.button(at, true);
    screen.wait(HOLD - 0.3);
    // Something that was sent off from another page before arrives now, and the tiles are in another order.
    let gone = ["alps.mkv", "lisbon.mkv", "beach.mp4"].map(|name| (Path::new("C:/Users/sam/Videos/Holidays").join(name), 15 << 30, Ok(())));
    screen.app.went('C', gone.into());
    screen.wait(HOLD + 0.3);
    screen.button(at, false);
    screen.settle();
    assert!(!screen.has("Hold to remove") && screen.pc.removed.lock().unwrap().is_empty(), "{:?}", screen.words());
}

/// Letting go early, slipping off and coming back, the other button, a frame that takes long, and what's picked changing meanwhile.
#[test]
fn only_a_whole_hold_clears() {
    let mut screen = window(Section::Clean);
    let all = screen.app.heap(Junk::Bin);
    for seconds in [0.0, 0.3, HOLD - 0.1] {
        screen.hold_for("Hold to clear", seconds);
        assert_eq!(screen.app.heap(Junk::Bin), all, "{seconds} s");
    }
    let at = screen.place("Hold to clear");
    screen.point(at);
    screen.button(at, true);
    screen.wait(HOLD - 0.2);
    screen.point(at + vec2(0.0, 60.0));
    screen.point(at);
    screen.wait(HOLD + 0.5);
    screen.button(at, false);
    screen.settle();
    assert_eq!(screen.app.heap(Junk::Bin), all, "slipped off");
    // Pressed beside it, and slid on.
    screen.point(at + vec2(0.0, 60.0));
    screen.button(at + vec2(0.0, 60.0), true);
    screen.point(at);
    screen.wait(HOLD + 0.5);
    screen.button(at, false);
    screen.settle();
    assert_eq!(screen.app.heap(Junk::Bin), all, "slid on");
    let other = |pressed| vec![E::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Default::default() }];
    screen.frame(other(true));
    screen.wait(HOLD + 0.5);
    screen.frame(other(false));
    assert_eq!(screen.app.heap(Junk::Bin), all, "the right button");
    screen.button(at, true);
    screen.time += 10.0;
    screen.wait(0.1);
    screen.button(at, false);
    screen.settle();
    assert_eq!(screen.app.heap(Junk::Bin), all, "a long frame");
    screen.button(at, true);
    screen.wait(HOLD - 0.2);
    screen.app.picked.insert(Junk::Downloads);
    screen.app.weigh_up();
    screen.wait(HOLD + 0.5);
    screen.button(at, false);
    screen.settle();
    assert_eq!(screen.app.heap(Junk::Bin), all, "that wasn't what it was held for");
    screen.hold("Hold to clear");
    assert_eq!((screen.app.heap(Junk::Bin), screen.app.heap(Junk::Downloads)), (0, 0));
    assert!(screen.app.picked.contains(&Junk::Bin) && !screen.app.picked.contains(&Junk::Downloads), "one's own files are only picked for once");
}

#[test]
fn a_held_key_clears_and_a_short_one_does_not() {
    for key in [Key::Space, Key::Enter] {
        let mut screen = window(Section::Clean);
        let all = screen.app.heap(Junk::Bin);
        screen.ctx.memory_mut(|m| m.request_focus(Id::unique("clear")));
        let tell = |pressed, repeat| vec![E::Key { key, physical_key: None, pressed, repeat, modifiers: Default::default() }];
        for _ in 0..3 { screen.key(key) }
        assert_eq!(screen.app.heap(Junk::Bin), all);
        // Windows sends a held key again and again.
        screen.frame(tell(true, false));
        for _ in 0..12 { screen.wait(0.1); screen.frame(tell(true, true)) }
        screen.frame(tell(false, false));
        screen.settle();
        assert_eq!(screen.app.heap(Junk::Bin), 0);
    }
}

/// One hold does one thing, however long it goes on.
#[test]
fn holding_on_does_it_once() {
    let mut screen = popup();
    screen.press("Clean up");
    screen.hold_for("Hold to clear", 4.0);
    assert!(screen.app.page == Page::Main && screen.app.panel.is_none() && screen.app.heap(Junk::Bin) == 0);
    let mut screen = window(Section::Drives);
    screen.press("Bladewake");
    screen.moved = false;
    screen.hold_for("Hold to remove", 4.0);
    assert_eq!(screen.pc.removed.lock().unwrap().len(), 1);
    assert!(!screen.moved, "a long press is no reason to move the window");
    let at = pos2(500.0, 20.0);
    screen.button(at, true);
    screen.point(at + vec2(20.0, 0.0));
    assert!(screen.moved, "that is one");
}

#[test]
fn a_look_that_ends_leaves_another_page_alone() {
    let mut screen = window(Section::Backup);
    screen.app.look_at('C');
    screen.app.panel.as_mut().unwrap().view = backup_page::View::One("Orbiter".into());
    screen.app.panel.as_mut().unwrap().sure = true;
    screen.settle();
    assert!(screen.app.looks.contains_key(&'C') && screen.app.panel.as_ref().is_some_and(|panel| panel.sure && panel.view != backup_page::View::All));
}

#[test]
fn what_the_map_removed_is_not_there_twice() {
    let mut screen = window(Section::Drives);
    screen.press("Saved twice");
    let known = |screen: &Screen, name: &str| screen.app.closer.twins[&'C'].iter().any(|group| group.paths.iter().any(|path| path.ends_with(name)));
    assert!(known(&screen, "alps.mkv") && known(&screen, "Old/mods.zip"));
    screen.key(Key::Escape);
    screen.press("Videos");
    screen.click(screen.line("alps (1).mkv"));
    assert!(screen.has("24 GB, Downloads"), "{:?}", screen.words());
    screen.hold("Hold to remove");
    assert_eq!(screen.pc.removed.lock().unwrap().len(), 1);
    assert!(!known(&screen, "alps.mkv"), "it's the only one now");
    // A folder takes what's in it along.
    screen.app.went('C', vec![("C:/Users/sam/Desktop/Old".into(), 2 << 30, Ok(()))]);
    assert!(!known(&screen, "Old/mods.zip") && known(&screen, "Orbiter/mods.zip"));
}

#[test]
fn a_first_try_that_fails_is_no_reason_to_tell() {
    let mut screen = popup();
    screen.app.keeping.kept.items.truncate(1);
    let item = &mut screen.app.keeping.kept.items[0];
    (item.sure, item.copies) = (0, 0);
    let folder = item.folder.clone();
    let mut fails = |days: u64| {
        screen.app.frozen = Some(screen.pc.now + days * 86_400);
        screen.app.copied(&folder, Err(tidy::backup::Trouble::Away));
        screen.app.copied_all(false);
        screen.app.prefs.told_copies
    };
    assert!(!fails(0) && !fails(2), "it was only just added");
    assert!(fails(4));
}

#[test]
fn a_drive_that_goes_while_it_is_looked_at_ends_the_look() {
    let mut screen = popup();
    let kept = seen(&screen, 'C');
    screen.pc.went.store(true, Ordering::Relaxed);
    screen.app.looked.clear();
    screen.app.get_ready();
    screen.settle();
    assert!(kept.is_some() && seen(&screen, 'C') == kept, "a look that nobody asked for takes nothing away");
    screen.app.open_window(Section::Drives, None);
    screen.app.look_at('C');
    screen.settle();
    assert!(screen.app.looking.is_none() && screen.has("Nothing here"), "{:?}", screen.words());
}

#[test]
fn on_a_low_screen_all_of_the_window_is_smaller() {
    // As high as a usual screen at 200%, without its bar.
    const LOW: (i32, i32) = (1920, 984);
    let mut screen = Screen::new(2.0);
    screen.app.room = |_| LOW;
    screen.window(window::Section::Drives);
    let size = WINDOW * screen.ctx.pixels_per_point();
    assert!(size.y <= LOW.1 as f32 + 0.5 && size.y > LOW.1 as f32 - 2.0, "{size}");
    screen.app.close();
    screen.open(false);
    assert_eq!(screen.ctx.pixels_per_point(), 2.0, "the popup is as big as ever");
}

/// Folders on the drive that's kept, which says whether it's another look.
fn seen(screen: &Screen, letter: char) -> Option<u64> { screen.app.looks.get(&letter).map(|look| look.drive.folders[0].total()) }

#[test]
fn every_drive_is_ready_before_anyone_goes_there() {
    let mut screen = popup();
    assert!(seen(&screen, 'C').is_some() && seen(&screen, 'D').is_some(), "the popup was only opened");
    // There at once, without a page that says it's looking.
    screen.app.open_window(Section::Drives, Some('D'));
    screen.frame(Vec::new());
    assert!(screen.app.looking.is_none() && !screen.has("Looking"), "{:?}", screen.words());
    // Nothing goes on by itself, and nothing's done over when it was done just now.
    let done = screen.app.looked.clone();
    screen.app.close();
    screen.open(false);
    assert!(screen.app.readying.is_none() && screen.app.looked == done);
    // A stick may be another one each time.
    screen.app.prefs.usb = true;
    screen.app.see_drives();
    screen.app.get_ready();
    assert!(screen.app.readying.is_none());
}

#[test]
fn the_popup_does_not_wait_for_the_place_of_the_icon_to_be_saved() {
    let mut screen = popup();
    screen.app.close();
    let path = screen.app.folder.join("settings.json");
    screen.app.prefs.anchor = Some((7, 9));
    screen.app.keep_prefs();
    let before = std::fs::read(&path).unwrap();
    screen.open(false);
    assert!(screen.app.elsewhere && std::fs::read(&path).unwrap() == before);
    screen.app.close();
    assert!(!screen.app.elsewhere && std::fs::read(&path).unwrap() != before);
}

#[test]
fn pictures_that_find_showed_do_not_pile_up() {
    let mut screen = popup();
    let many = |screen: &mut Screen, all: u32| for at in 0..all { let face = Face::new(&screen.ctx, &image::RgbaImage::new(620, 200), None); screen.app.logos.insert(format!("game {at}"), Some(face)); };
    many(&mut screen, 5);
    screen.app.close();
    assert!(screen.app.logos.contains_key("game 4"), "a few are kept, so that they're there at once");
    many(&mut screen, 60);
    screen.app.close();
    assert!(screen.app.logos.is_empty());
}

#[test]
fn how_big_folders_are_is_remembered_along_with_getting_a_drive_ready() {
    let mut screen = popup();
    screen.app.remember_if_due();
    assert!(screen.app.readying.is_none(), "nobody asked for that");
    // Today's is there for one of them. The other gets a look, also while something else is going on, and only one.
    screen.app.prefs.remember_days = 1;
    let now = screen.app.now();
    tidy::grew::save(&screen.app.folder, 'C', &[tidy::grew::Day { at: now, used: 1, sizes: Default::default() }]).unwrap();
    screen.app.busy.fetch_add(1, Ordering::Relaxed);
    screen.app.remember_if_due();
    assert_eq!(screen.app.readying.as_ref().map(|(letter, _, fast)| (*letter, *fast)), Some(('D', false)));
    let one = screen.app.looked.clone();
    screen.app.remember_if_due();
    screen.app.get_ready();
    assert_eq!(screen.app.looked, one);
    screen.app.busy.fetch_sub(1, Ordering::Relaxed);
    screen.settle();
    assert!(seen(&screen, 'D').is_some());
}

#[test]
fn they_are_not_kept_ready_when_that_is_off() {
    let mut screen = Screen::new(1.0);
    screen.app.prefs.keep_maps = false;
    screen.open(false);
    assert!(screen.app.looks.is_empty());
    screen.app.open_window(Section::Drives, None);
    screen.settle();
    assert!(seen(&screen, 'C').is_some() && seen(&screen, 'D').is_none());
    screen.app.close();
    assert!(screen.app.looks.is_empty() && screen.app.readying.is_none());
}

#[test]
fn a_newer_look_waits_until_nobody_is_in_the_middle_of_the_older_one() {
    let mut screen = window(Section::Drives);
    let before = seen(&screen, 'C').unwrap();
    screen.press("Videos");
    // Something went meanwhile, and it was long ago that anyone looked.
    screen.pc.recycle(Path::new("C:/Users/sam/Videos/birthday.mov")).unwrap();
    let long_ago = Instant::now().checked_sub(Duration::from_secs(601)).unwrap();
    screen.app.looked.insert('C', (long_ago, 0));
    screen.app.get_ready();
    screen.settle();
    assert_eq!((seen(&screen, 'C'), screen.app.newer.len()), (Some(before), 1), "it's being used");
    assert!(screen.has("Holidays"), "{:?}", screen.words());
    screen.key(Key::Escape);
    screen.settle();
    if screen.app.panel.is_none() { screen.open(false) }
    assert_eq!((seen(&screen, 'C'), screen.app.newer.len()), (Some(before - (20 << 30)), 0));
}

#[test]
fn what_is_found_out_from_before_something_went_does_not_count() {
    let mut screen = window(Section::Drives);
    let (old, stopped) = (screen.app.begin_look('C', Speed::Normal), Arc::new(Progress::default()));
    screen.app.readying = Some(('C', stopped.clone(), false));
    screen.pc.recycle(Path::new("C:/Users/sam/Videos/birthday.mov")).unwrap();
    screen.app.went('C', vec![("C:/Users/sam/Videos/birthday.mov".into(), 20 << 30, Ok(()))]);
    assert!(stopped.stop.load(Ordering::Relaxed));
    drop(old);
    let less = seen(&screen, 'C');
    screen.settle();
    assert_eq!(seen(&screen, 'C'), less);
}

#[test]
fn a_look_goes_on_when_the_window_closes() {
    let mut screen = window(Section::Drives);
    screen.app.look_at('C');
    screen.app.close();
    assert!(screen.app.looking.is_none() && screen.app.readying.is_some() && seen(&screen, 'C').is_none());
    screen.settle();
    assert!(screen.app.readying.is_none() && seen(&screen, 'C').is_some());
}

#[test]
fn an_app_is_uninstalled_only_when_held_and_its_data_stays_unpicked() {
    let mut s = window(Section::Apps);
    assert!(s.has("16 apps together") && !s.has("Sample Runtime"), "{:?}", s.words());
    s.press("Harbour Chat");
    for _ in 0..3 { s.press("Hold to uninstall") }
    assert!(s.pc.gone.lock().unwrap().is_empty(), "a press isn't enough");
    s.hold("Hold to uninstall");
    assert_eq!(s.pc.gone.lock().unwrap().len(), 1);
    assert!(s.has("Uninstalled") && s.has("1.8 GB stayed behind") && s.has("Settings and data") && s.has("Program files"), "{:?}", s.words());
    assert!(!s.app.installed.gone.as_ref().unwrap().picked.contains(&tidy::apps::Kind::Data));
    for _ in 0..3 { s.press("Hold to remove") }
    assert!(s.pc.cleared_left.lock().unwrap().is_empty());
    s.hold("Hold to remove");
    let cleared: Vec<_> = s.pc.cleared_left.lock().unwrap().iter().map(|(_, kind)| *kind).collect();
    assert!(cleared.len() == 4 && !cleared.contains(&tidy::apps::Kind::Data), "{cleared:?}");
    assert!(s.words().iter().any(|words| words.contains("Settings and data stayed")), "{:?}", s.words());
    s.press("All apps");
    assert!(s.has("15 apps together") && !s.has("Harbour Chat") && s.has("5 at startup"), "{:?}", s.words());
}

#[test]
fn keeping_everything_an_app_left_clears_nothing() {
    for escape in [true, false] {
        let mut s = window(Section::Apps);
        s.press("Harbour Chat");
        s.hold("Hold to uninstall");
        if escape { s.key(Key::Escape) } else { s.press("Keep all") }
        s.settle();
        assert!(s.has("15 apps together") && s.pc.cleared_left.lock().unwrap().is_empty(), "{:?}", s.words());
    }
}

#[test]
fn an_uninstaller_that_was_cancelled_offers_nothing() {
    let mut s = window(Section::Apps);
    s.pc.refuses.store(true, Ordering::Relaxed);
    s.press("Harbour Chat");
    s.hold("Hold to uninstall");
    assert!(s.has("Harbour Chat is still installed") && s.app.installed.gone.is_none(), "{:?}", s.words());
    // Its uninstaller went on by itself after that.
    s.pc.gone.lock().unwrap().push(s.app.installed.chosen.clone().unwrap());
    s.app.see_apps();
    s.settle();
    assert!(s.has("Uninstalled") && s.has("Keep all"), "{:?}", s.words());
}

#[test]
fn an_app_that_left_nothing_says_so() {
    let mut s = window(Section::Apps);
    s.press("Mouse Tools");
    s.hold("Hold to uninstall");
    assert!(s.has("Nothing stayed behind"), "{:?}", s.words());
    s.press("All apps");
    assert!(s.has("15 apps together"));
}

#[test]
fn apps_are_sorted_and_searched() {
    let mut s = window(Section::Apps);
    let names = |s: &mut Screen| { s.settle(); let rows = s.app.installed_rows(); rows.iter().map(|&at| s.app.installed.list[at].name.clone()).collect::<Vec<_>>() };
    s.press("App");
    let by_name = names(&mut s);
    let mut sorted = by_name.clone();
    sorted.sort_by_key(|name| name.to_lowercase());
    assert_eq!(by_name, sorted);
    s.press("Installed");
    assert_ne!(names(&mut s), by_name);
    s.press("Search apps");
    s.write("harb");
    assert_eq!(names(&mut s), ["Editor", "Harbour Chat"], "by maker too");
    s.write("zzz");
    assert!(s.has("No app like that here") && s.has("Look in Windows"));
    s.key(Key::Escape);
    assert_eq!(names(&mut s).len(), 16);
    s.app.prefs.parts = true;
    assert_eq!(names(&mut s).len(), 17);
}

#[test]
fn no_size_is_shown_that_would_jump() {
    let mut s = window(Section::Apps);
    assert!(s.has("26 GB") && s.has("102 GB"));
    let looks = std::mem::take(&mut s.app.looks);
    s.app.looking = Some(('C', Default::default()));
    s.wait(0.2);
    assert!(!s.has("26 GB") && s.has("Harbour Chat") && s.has("Measuring"), "{:?}", s.words());
    // Nobody measures any more: then Windows' own number is better than nothing.
    s.app.looking = None;
    s.wait(0.2);
    assert!(!s.has("Measuring"));
    s.app.looks = looks;
}

#[test]
fn a_line_opens_and_closes_and_only_one_at_a_time() {
    let mut s = window(Section::Apps);
    assert!(!s.has("Starts with Windows") && !s.has("Hold to uninstall"));
    // It glides open, the first time too.
    let at = s.place("Harbour Chat");
    let below = |s: &Screen| s.place("Orbiter Launcher").y;
    let closed = below(&s);
    s.point(at);
    s.button(at, true);
    s.button(at, false);
    s.wait(0.06);
    let halfway = below(&s) - closed;
    s.settle();
    assert!(halfway > 2.0 && halfway < below(&s) - closed - 2.0, "{halfway} of {}", below(&s) - closed);
    assert!(s.has("27.4 GB") && s.has("Settings and data") && s.has("1.3 GB") && s.has("AppData / Local / Chat") && s.has("1.0.2"), "{:?}", s.words());
    s.press("Editor");
    assert_eq!(s.words().iter().filter(|words| **words == "Hold to uninstall").count(), 1);
    assert!(s.has("Program Files / Editor") && !s.has("AppData / Local / Chat"), "{:?}", s.words());
    s.press("Editor");
    assert!(!s.has("Hold to uninstall") && s.delay > Duration::from_secs(60));
    // One at the bottom comes into sight with its button.
    s.press("Lantern");
    let bottom = WINDOW.y - 24.0 - 38.0;
    assert!(s.place("Hold to uninstall").y + 15.0 < bottom, "{:?}", s.place("Hold to uninstall"));
    s.key(Key::Escape);
    s.settle();
    assert!(!s.has("Hold to uninstall") && s.has("16 apps together"));
}

#[test]
fn tabs_and_columns_show_what_they_say() {
    let mut s = window(Section::Apps);
    let names = |s: &mut Screen| s.app.installed_rows().iter().map(|&at| s.app.installed.list[at].name.clone()).collect::<Vec<_>>();
    s.press("Big");
    assert_eq!(names(&mut s), ["Studio", "Editor", "Harbour Chat", "Orbiter Launcher", "Night Recorder"]);
    s.press("New");
    assert_eq!(names(&mut s), ["Loop"]);
    let tab = s.texts.iter().find(|(words, _)| words == "At startup").unwrap().1.center();
    s.click(tab);
    assert!(names(&mut s).len() == 6 && s.has("6 at startup") && !s.has("Off"), "{:?}", s.words());
    // Switched off on its own page, and it counts here right away.
    s.app.starts.iter_mut().for_each(|start| start.on = false);
    s.settle();
    assert!(s.has("None of them starts along"));
    s.press("All");
    assert_eq!(names(&mut s).len(), 16);
    s.press("Size");
    assert_eq!(names(&mut s)[0], "Quill", "once more turns it round");
    s.press("Maker");
    let makers: Vec<String> = s.app.installed_rows().iter().map(|&at| s.app.installed.list[at].maker.to_lowercase()).collect();
    assert!(makers.is_sorted(), "{makers:?}");
}

#[test]
fn an_opened_app_is_switched_off_at_startup_and_on_again() {
    let mut s = window(Section::Apps);
    let is_on = |s: &Screen| s.app.starts.iter().find(|start| start.name == "Harbour Chat").unwrap().on;
    s.press("Harbour Chat");
    s.press("Starts with Windows");
    assert!(!is_on(&s) && s.has("16 apps together") && s.has("5 at startup"), "{:?}", s.words());
    // It stays off when the list is read again.
    s.app.refresh(true);
    s.settle();
    assert!(!is_on(&s) && s.has("5 at startup"));
    s.press("Starts with Windows");
    assert!(is_on(&s) && s.has("6 at startup"));
    // One that never does has no switch, and one that nobody knows says so.
    s.press("Editor");
    assert!(s.has("No") && s.has("Program Files / Editor"), "{:?}", s.words());
    s.press("Starts with Windows");
    assert!(s.has("6 at startup"));
    s.press("Search apps");
    s.write("tide");
    s.settle();
    s.press("Tide");
    assert!(s.words().iter().filter(|words| **words == "Not known").count() == 2, "{:?}", s.words());
}

#[test]
fn quitting_is_only_in_the_menu_of_the_icon() {
    let s = window(Section::Drives);
    assert!(!s.has("Quit") && s.has("Settings") && s.has("About"), "{:?}", s.words());
    let mut s = Screen::new(1.0);
    s.open(true);
    assert!(s.has("Settings") && s.has("Quit"), "{:?}", s.words());
}

#[test]
fn a_look_that_takes_long_is_not_done_over_at_once() {
    let mut screen = popup();
    // On a big and slow drive one takes longer than after how long it's done again.
    screen.app.looked.remove(&'C');
    screen.app.get_ready();
    let (letter, first, _) = screen.app.readying.clone().unwrap();
    screen.app.looked.get_mut(&letter).unwrap().0 = Instant::now().checked_sub(Duration::from_secs(601)).unwrap();
    while screen.app.busy.load(Ordering::Relaxed) > 0 { std::thread::sleep(Duration::from_millis(5)) }
    screen.frame(Vec::new());
    assert!(!first.stop.load(Ordering::Relaxed) && screen.app.readying.is_none(), "it would go on for ever");
}

#[test]
fn a_look_that_ends_leaves_another_drive_alone() {
    let mut screen = window(Section::Drives);
    screen.app.look_at('C');
    // Gone on to the other one meanwhile, and into its games.
    let panel = screen.app.panel.as_mut().unwrap();
    (panel.letter, panel.scroll) = ('D', 7.0);
    screen.settle();
    assert!(screen.app.looking.is_none() && screen.app.looks.contains_key(&'C'));
    assert_eq!(screen.app.panel.as_ref().unwrap().scroll, 7.0, "it's thrown back to its top");
}

#[test]
fn a_drive_that_went_leaves_the_way_to_the_others() {
    let mut screen = Screen::new(1.0);
    screen.app.prefs.usb = true;
    screen.open(false);
    screen.app.open_window(Section::Drives, Some('E'));
    screen.settle();
    assert!(screen.has("21 GB free"), "{:?}", screen.words());
    // The stick is pulled out.
    screen.app.prefs.usb = false;
    screen.app.refresh(true);
    screen.settle();
    assert!(screen.has("189 GB free") && screen.has("D:"), "{:?}", screen.words());
}

#[test]
fn another_stick_is_not_shown_as_the_one_before() {
    let mut screen = Screen::new(1.0);
    screen.app.prefs.usb = true;
    screen.open(false);
    screen.app.open_window(Section::Drives, Some('E'));
    screen.settle();
    assert!(seen(&screen, 'E').is_some());
    // What's known is about the one that was there, and nothing's done over for the same one.
    screen.app.close();
    screen.open(false);
    assert!(seen(&screen, 'E').is_some());
    screen.app.spaces.iter_mut().find(|space| space.letter == 'E').unwrap().name = "Holiday".into();
    screen.app.close();
    screen.open(false);
    assert!(seen(&screen, 'E').is_none(), "that's what was on the other one");
    assert!(seen(&screen, 'C').is_some());
}

#[test]
fn a_switch_is_not_turned_back_by_an_answer_from_before() {
    let mut screen = window(Section::Startup);
    let old = screen.pc.starts(&HashMap::new());
    (screen.app.asked, screen.app.fresh) = (2, Some(Instant::now()));
    // Without waiting for what's on its way.
    let press = |screen: &mut Screen, words: &str| {
        let at = screen.place(words);
        screen.point(at);
        for pressed in [true, false] { screen.button(at, pressed) }
        screen.wait(0.3);
    };
    press(&mut screen, "Studio");
    press(&mut screen, "Turn off");
    let is_on = |screen: &Screen| screen.app.starts.iter().any(|start| start.name == "Studio" && start.on);
    assert!(!is_on(&screen));
    screen.app.tell.send(News::Starts(old)).unwrap();
    screen.frame(Vec::new());
    assert!(!is_on(&screen), "it was asked before that");
    screen.app.tell.send(News::Heaps(vec![])).unwrap();
    screen.settle();
    assert!(!is_on(&screen) && !screen.app.starts.is_empty() && screen.app.asked == 0);
}

#[test]
fn names_gathered_for_another_choice_do_not_count() {
    let mut screen = popup();
    screen.app.begin_find();
    // They're ready, but it's looking somewhere else from now on.
    while screen.app.busy.load(Ordering::Relaxed) > 0 { std::thread::sleep(Duration::from_millis(5)) }
    screen.app.finder.forget();
    screen.frame(Vec::new());
    assert!(screen.app.finder.known == (false, false) && screen.app.finder.index.things.is_empty() && screen.app.finder.index.files.is_empty(), "those are from where it looked before");
    screen.app.begin_find();
    screen.settle();
    assert!(screen.app.finder.known == (true, true) && !screen.app.finder.index.files.is_empty());
}

#[test]
fn a_message_is_as_bright_as_it_gets() {
    let mut screen = window(Section::About);
    screen.real = true;
    screen.app.tell.send(News::Opened("studio".into(), Err("That’s not there any more".into()))).unwrap();
    screen.ctx.request_repaint();
    // The way it goes for real: the next frame comes when it was asked for.
    for _ in 0..60 {
        screen.frame(Vec::new());
        if screen.delay > Duration::from_millis(500) { break }
        std::thread::sleep(screen.delay.max(Duration::from_millis(8)));
    }
    let gone = screen.app.toast.as_ref().unwrap().since.elapsed().as_secs_f32();
    assert!(gone >= 0.14, "nothing's drawn any more after {gone} s, and it's still faint");
}

#[test]
fn one_that_goes_late_does_not_end_another_uninstaller() {
    let mut screen = window(Section::Apps);
    let app = |screen: &Screen, name: &str| screen.app.installed.list.iter().find(|app| app.name == name).unwrap().clone();
    let (late, going) = (app(&screen, "Editor"), app(&screen, "Studio"));
    screen.app.installed.going = Some(going.clone());
    screen.app.app_ended(late.clone(), tidy::apps::Ended::Gone(Box::new(tidy::apps::Trace::made_up(&late)), vec![]));
    assert_eq!(screen.app.installed.going.as_ref().map(|app| app.id()), Some(going.id()), "its uninstaller is still open");
}

#[test]
fn a_field_that_waits_for_words_is_still() {
    let mut screen = window(Section::Apps);
    screen.press("Search apps");
    assert!(screen.delay > Duration::from_secs(60), "drawn again after {:?}", screen.delay);
    screen.write("Studio");
    assert!(screen.app.installed.typed == "Studio" && screen.delay > Duration::from_secs(60), "{:?}", screen.delay);
}

#[test]
fn something_slow_to_open_is_only_opened_once() {
    let mut screen = popup();
    screen.keys();
    // Enter once more, as nothing seems to happen.
    for _ in 0..2 { screen.app.open_hit(0) }
    while screen.app.busy.load(Ordering::Relaxed) > 0 { std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!(screen.pc.opened.lock().unwrap().len(), 1);
    screen.settle();
    screen.keys();
    screen.key(Key::Enter);
    screen.settle();
    assert_eq!(screen.pc.opened.lock().unwrap().len(), 2, "but it can be opened again later");
}

/// Another program can hold them for long, such as one that makes copies.
#[cfg(windows)]
#[test]
fn settings_that_are_in_use_hold_nothing_up() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut screen = popup();
    screen.app.prefs.used = true;
    screen.app.keep_prefs();
    let path = screen.app.folder.join("settings.json");
    let held = std::fs::File::options().read(true).share_mode(0).open(&path).unwrap();
    screen.app.prefs = Prefs::load(&path);
    assert!(disk::is_shut(&path) && !screen.app.prefs.used);
    let since = Instant::now();
    screen.app.read_late();
    assert!(since.elapsed() < Duration::from_millis(300), "everything stood still for {:?}", since.elapsed());
    drop(held);
    screen.app.tried = None;
    screen.app.read_late();
    assert!(!disk::is_shut(&path) && screen.app.prefs.used);
}

#[test]
fn between_two_lines_only_one_can_be_shown_in_its_folder() {
    for (view, from, high) in [(closer_page::View::Biggest, 157.0, 52.0), (closer_page::View::Twins, 118.0, 34.0)] {
        let mut screen = seeing(view);
        // Every half dot around the edge of the first two. Two of the same buttons are caught in every frame.
        for step in -4..=4 { screen.point(pos2(640.0, from + high + step as f32 * 0.5)); }
        // And while the list moves below the pointer.
        for scroll in [400.0, 0.0] {
            screen.app.panel.as_mut().unwrap().scroll = scroll;
            screen.wait(0.3);
        }
    }
}

#[test]
fn copies_that_can_go_nowhere_are_not_looked_for_for_ever() {
    let mut screen = window(Section::Backup);
    // The settings are new, and the only other drive isn't connected.
    screen.app.spaces.truncate(1);
    assert!(screen.app.copies_to().is_none());
    screen.press("Ridgeline");
    assert!(!screen.has("Looking"), "{:?}", screen.words());
}

#[test]
fn a_hold_ends_when_the_popup_goes() {
    for by_itself in [true, false] {
        let mut screen = popup();
        screen.press("Clean up");
        let at = screen.place("Hold to clear");
        screen.point(at);
        screen.button(at, true);
        screen.wait(HOLD - 0.3);
        // Its keys were pressed, or another program came to the front.
        if by_itself { screen.tell.send(Event::Closed).unwrap() } else { screen.app.close() }
        screen.wait(HOLD + 0.5);
        screen.settle();
        assert!(screen.app.heap(Junk::Bin) > 0 && !screen.app.clearing, "nobody held it any more");
    }
}

#[test]
fn names_stay_readable_far_down() {
    let parts = ["Users", "Sam", "Documents", "Studio work", "Mountain film 2026", "Second week of footage", "Evening shots", "Camera B", "Sorted"];
    let inside = parts.join("/");
    let files = [format!("{inside}/Ridge at sunset, long take 3.mov"), format!("{inside}/Ridge at sunset, long take 4.mov")];
    let mut screen = seeing(closer_page::View::Folders);
    let look = screen.app.looks.get_mut(&'C').unwrap();
    let root = look.drive.root.clone();
    look.drive = Drive::of(&[(files[0].as_str(), 3 << 30), (files[1].as_str(), 2 << 30)]);
    look.drive.root = root;
    look.games = vec![];
    let all: Vec<PathBuf> = (0..look.drive.folders.len()).map(|at| look.drive.path(at)).collect();
    screen.app.closer.inside.only_known(all.clone().into_iter());
    screen.app.closer.inside.open_all(all.into_iter());
    screen.settle();
    let list: Vec<&(String, Rect)> = screen.texts.iter().filter(|(_, place)| place.left() > 250.0 && place.left() < 450.0 && place.top() > 92.0 && place.top() < 480.0).collect();
    let at = |words: &str| list.iter().find(|(t, _)| t == words).unwrap_or_else(|| panic!("{words}: {list:?}")).1;
    // Each is further in than the one it's in.
    for two in parts[..5].windows(2) { assert!(at(two[0]).left() + 5.0 < at(two[1]).left(), "{two:?}") }
    // The two files can be told apart, as far down as they are.
    for end in ["take 3.mov", "take 4.mov"] {
        let (words, place) = list.iter().find(|(words, _)| words.starts_with("Ridg") && words.ends_with(&end[5..])).unwrap_or_else(|| panic!("{end}: {list:?}"));
        assert!(words.contains('…') && place.right() < 455.0, "{words} {place}");
    }
}

#[test]
fn a_very_deep_folder_is_still_one_line_each() {
    // Two lines that are one to the program are caught in every frame.
    let mut screen = seeing(closer_page::View::Folders);
    let all = &screen.app.looks[&'C'].drive;
    let folders: Vec<PathBuf> = (0..all.folders.len()).map(|at| all.path(at)).collect();
    screen.app.closer.inside.open_all(folders.into_iter());
    for scroll in 0..30 {
        screen.app.panel.as_mut().unwrap().scroll = scroll as f32 * 300.0;
        screen.settle();
    }
    assert!(screen.app.panel.as_ref().unwrap().scroll > 300.0);
}

/// Whatever was written there can still be mended by hand.
#[test]
fn settings_that_can_t_be_put_aside_are_not_written_over() {
    let mut screen = popup();
    let path = screen.app.folder.join("settings.json");
    let aside = screen.app.folder.join("settings.json.broken");
    std::fs::create_dir_all(&screen.app.folder).unwrap();
    std::fs::write(&path, "{\"used\": true, \"still").unwrap();
    // There's no room for it.
    std::fs::create_dir(&aside).unwrap();
    screen.app.prefs = Prefs::load(&path);
    screen.app.keep_prefs();
    assert_eq!(std::fs::read(&path).unwrap(), b"{\"used\": true, \"still");
    std::fs::remove_dir(&aside).unwrap();
    screen.app.read_late();
    screen.app.keep_prefs();
    assert_eq!(std::fs::read(&aside).unwrap(), b"{\"used\": true, \"still");
    assert!(serde_json::from_slice::<Prefs>(&std::fs::read(&path).unwrap()).is_ok());
}

#[test]
fn what_is_held_is_what_is_uninstalled() {
    // Another one is opened with the keys just before the end, while this one still closes.
    for before in 0..3 {
        let mut s = window(Section::Apps);
        s.press("Harbour Chat");
        let at = s.place("Hold to uninstall");
        s.point(at);
        s.button(at, true);
        s.wait(HOLD - before as f32 / 60.0);
        let other = s.app.installed.list.iter().find(|app| app.name == "Orbiter Launcher").unwrap().id();
        s.app.ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique(("app", &other))));
        s.frame(vec![E::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        s.wait(1.0);
        s.button(at, false);
        s.settle();
        assert!(!s.pc.gone.lock().unwrap().contains(&other), "{before}: nobody held that one");
    }
}

#[test]
fn the_bar_beside_a_very_long_list_can_be_seen() {
    let ctx = egui::Context::default();
    for (all, at, long) in [(3e6, 0.0, 24.0), (3e6, 3e6 - 300.0, 24.0), (600.0, 300.0, 144.0)] {
        let area = Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0));
        let mut out = ctx.run_ui(RawInput::default(), |ui| scroll_bar(ui.painter(), area, all, at));
        out.textures_delta.clear();
        let bar = out.shapes.iter().find_map(|clipped| if let Shape::Rect(bar) = &clipped.shape { Some(bar.rect) } else { None }).unwrap();
        assert_eq!(bar.height().round(), long);
        assert!(bar.top() >= 105.9 && bar.bottom() <= 394.1, "{bar:?}");
    }
}

#[test]
fn about_leads_to_the_site_the_source_and_someone_to_write_to() {
    let mut s = window(Section::About);
    let new = &*format!("New in {VERSION}");
    for link in ["Website", "Source code", new, "Contact"] {
        s.press(link);
    }
    s.wait(0.5);
    // A PC without anything to write mail with still says where to.
    assert!(s.words().contains(&popup::links::CONTACT) && !s.words().contains(&"Contact"), "{:?}", s.words());
}

/// The log is written before a version goes out, and its first line has to fit into its row.
#[test]
fn the_log_starts_with_this_version() {
    let (version, line) = popup::links::newest(CHANGELOG).expect("CHANGELOG.md has no newest version");
    assert_eq!(version, VERSION, "CHANGELOG.md doesn't have this version yet");
    assert!(line.chars().count() <= 60 && !line.contains(['*', '`', '[', '#']), "{line}");
}

#[test]
fn the_wheel_opens_the_settings_wherever_it_was() {
    // While it's closed, over the popup, over its menu, and over the popup as it's going.
    for before in 0..4 {
        let mut s = popup();
        if before > 0 {
            s.open(before == 2);
        }
        if before == 3 {
            s.app.close();
        }
        s.tell.send(Event::Middle).unwrap();
        s.frame(Vec::new());
        assert!(s.app.panel.is_some(), "{before}");
        s.tell.send(Event::Shown).unwrap();
        s.settle();
        assert!(s.app.panel.is_some() && s.app.panel.as_ref().unwrap().section == Section::Settings, "{before}");
        // Once more, and they stay on the page they're on.
        s.app.panel.as_mut().unwrap().section = Section::About;
        s.tell.send(Event::Middle).unwrap();
        s.settle();
        assert!(s.app.panel.is_some() && !(s.app.panel.as_ref().unwrap().section == Section::Settings), "{before}");
    }
}

/// Where a block of the map with this name is.
fn block(screen: &Screen, words: &str) -> Pos2 {
    screen.texts.iter().find(|(t, place)| t == words && place.left() > 524.0 && place.top() > 64.0).unwrap_or_else(|| panic!("{words} isn't on the map: {:?}", screen.words())).1.center()
}

#[test]
fn what_is_pressed_on_the_map_is_found_in_the_list() {
    let mut screen = seeing(closer_page::View::Folders);
    let holidays = PathBuf::from("C:/Users/sam/Videos/Holidays");
    screen.click(block(&screen, "Holidays"));
    assert_eq!(screen.app.closer.inside.line.as_ref(), Some(&holidays));
    screen.line("Holidays");
    assert!(screen.has("46 GB, 3 files") && screen.has("Hold to remove"), "{:?}", screen.words());
    // Nothing went anywhere by that, and once more goes in.
    assert!(screen.pc.removed.lock().unwrap().is_empty() && screen.app.panel.as_ref().unwrap().path.is_empty());
    screen.click(block(&screen, "Holidays"));
    for words in ["Users", "sam", "Videos", "lisbon.mkv"] { assert!(screen.has(words), "{words}: {:?}", screen.words()) }
    assert!(screen.app.closer.inside.line.is_none());
    // A file's second press has nowhere to go from its own folder, so it lets go.
    for chosen in [true, false] {
        screen.click(block(&screen, "lisbon.mkv"));
        assert_eq!(screen.app.closer.inside.line.is_some(), chosen);
    }
}

#[test]
fn folders_on_the_way_in_are_closed_after_the_way_back() {
    let in_list = |screen: &Screen, words: &str| screen.texts.iter().any(|(t, place)| t == words && place.top() > 64.0 && place.left() < 520.0);
    // By two presses on a line, and by two on the map, which opens the list down to it.
    for on_map in [false, true] {
        let mut screen = seeing(closer_page::View::Folders);
        for _ in 0..2 { let at = if on_map { block(&screen, "Holidays") } else { screen.line("Users") }; screen.click(at) }
        if !on_map {
            // Too slow for a double-click, so it only opened and closed.
            assert!(screen.app.panel.as_ref().unwrap().path.is_empty() && !in_list(&screen, "sam"));
            let at = screen.line("Users");
            screen.double(at);
        }
        assert_eq!(screen.app.panel.as_ref().unwrap().path.len(), 1, "{on_map}");
        screen.key(Key::Escape);
        assert!(in_list(&screen, "Users") && in_list(&screen, "Windows") && !in_list(&screen, "sam"), "{on_map}: {:?}", screen.texts);
    }
    // What was opened to stay does.
    let mut screen = seeing(closer_page::View::Folders);
    for name in ["Users", "sam"] { screen.click(screen.line(name)) }
    for _ in 0..2 { screen.click(block(&screen, "Holidays")) }
    screen.key(Key::Escape);
    assert!(in_list(&screen, "Videos") && !in_list(&screen, "Holidays"), "{:?}", screen.texts);
    // Another press on the map takes back what the last one opened.
    for name in ["Holidays", "2026"] { screen.click(block(&screen, name)) }
    assert!(in_list(&screen, "2026") && !in_list(&screen, "Holidays"), "{:?}", screen.texts);
}

#[test]
fn the_way_leads_back_to_every_folder() {
    let mut screen = seeing(closer_page::View::Folders);
    for _ in 0..2 { screen.click(block(&screen, "Holidays")) }
    let crumb = |screen: &Screen, words: &str| screen.texts.iter().find(|(t, place)| t == words && place.top() < 50.0 && place.left() > 200.0).map(|(_, place)| place.center());
    let at = crumb(&screen, "sam").unwrap();
    screen.click(at);
    assert!(crumb(&screen, "Videos").is_none() && screen.has("Pictures"), "{:?}", screen.words());
    assert_eq!(screen.app.panel.as_ref().unwrap().path.len(), 1, "back from there isn't further in again");
    screen.key(Key::Escape);
    assert!(screen.has("189 GB free"), "{:?}", screen.words());
    // From the map with the covers it's the same, and the first step shows every folder.
    screen.app.see(closer_page::View::Map);
    screen.settle();
    screen.press("Videos");
    let at = screen.texts.iter().filter(|(t, place)| t == "C:" && place.top() < 50.0).map(|(_, place)| place.center()).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    screen.click(at);
    assert!(screen.has("Program Files (x86)") && screen.has("189 GB free"), "{:?}", screen.words());
}

#[test]
fn another_drive_can_be_picked_from_inside_a_folder() {
    let mut screen = window(Section::Drives);
    screen.press("Videos");
    screen.press("D:");
    let panel = screen.app.panel.as_ref().unwrap();
    assert!(panel.letter == 'D' && panel.is_calm(), "{:?}", screen.words());
}

#[test]
fn the_wheel_goes_in_and_out_on_the_map() {
    let mut screen = seeing(closer_page::View::Folders);
    let at = block(&screen, "Pictures");
    let turn = |screen: &mut Screen, by: f32| {
        screen.point(at);
        screen.frame(vec![E::MouseWheel { source: egui::MouseWheelSource::Wheel, unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, by), modifiers: Default::default(), phase: egui::TouchPhase::Move }]);
        screen.settle();
    };
    turn(&mut screen, 1.0);
    assert_eq!(screen.app.panel.as_ref().unwrap().path.len(), 1, "{:?}", screen.words());
    assert!(screen.has("Users"));
    turn(&mut screen, -1.0);
    assert!(screen.app.panel.as_ref().unwrap().path.is_empty());
    // And out of everything there's nowhere to go.
    turn(&mut screen, -1.0);
    assert!(screen.app.panel.is_some() && screen.has("189 GB free"));
}

#[test]
fn a_kind_can_be_lit_by_itself() {
    let mut screen = seeing(closer_page::View::Folders);
    screen.click(screen.line("Users"));
    screen.press("Look inside");
    for words in ["Videos", "Photos", "Other"] { assert!(screen.texts.iter().any(|(t, place)| t == words && place.top() > 490.0), "{words}: {:?}", screen.words()) }
    screen.press("Photos");
    assert!(screen.app.panel.as_ref().unwrap().path.len() == 1 && screen.pc.removed.lock().unwrap().is_empty());
    // Escape lets go of that first.
    screen.key(Key::Escape);
    assert_eq!(screen.app.panel.as_ref().unwrap().path.len(), 1);
    screen.key(Key::Escape);
    assert!(screen.app.panel.as_ref().unwrap().path.is_empty());
}

#[test]
fn folders_can_be_sorted_by_name() {
    let mut screen = seeing(closer_page::View::Folders);
    let order = |screen: &Screen| ["Program Files", "Program Files (x86)", "Users", "Windows"].map(|name| screen.line(name).y);
    assert!(!order(&screen).is_sorted());
    screen.press("Name");
    assert!(order(&screen).is_sorted(), "{:?}", screen.texts);
    screen.press("Size");
    assert!(!order(&screen).is_sorted());
}
