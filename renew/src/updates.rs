//! What an app knows about new versions of itself, and the one thread that looks. While it's switched off, that thread sleeps and
//! nothing is ever asked.

use crate::{App, Place, Release, STOPPED, Start, keys, newer, open, place};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Seconds between two looks, after one that failed, and before the first one after a start.
const DAY: u64 = 24 * 3600;
const AGAIN: u64 = 3600;
const FIRST: u64 = 120;
/// The longest wait in one go. Windows' waits stand still while the PC sleeps, so in between the clock is looked at again.
const LONGEST: u64 = AGAIN;

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// Nothing to say.
    Quiet,
    /// There's a new one.
    Found,
    /// It's coming, in percent.
    Getting(u8),
    /// It's here and it's right. The app says when it can be put in place, by `put`.
    Ready,
    /// It's being put in place.
    Starting,
    /// It didn't work, and why.
    Trouble(String),
    /// This is the new one, and nobody has been told yet.
    Done,
}

/// What's kept between two starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    on: bool,
    /// When it last looked, in seconds since 1970.
    looked: u64,
    /// The signed text of the newest version there is. It's checked again each time it's read.
    text: Option<String>,
    /// The version that someone doesn't want to hear about any more.
    not_now: Option<String>,
}

enum Order {
    Look,
    Get,
}

struct Inner {
    app: App,
    version: String,
    kept: Mutex<Kept>,
    stage: Mutex<Stage>,
    /// What's ready, and where it waits.
    file: Mutex<Option<(Release, PathBuf)>>,
    stop: AtomicBool,
    failed: AtomicBool,
    #[cfg(feature = "pretend")]
    made_up: Mutex<Option<Release>>,
    changed: Box<dyn Fn() + Send + Sync>,
}

pub struct Updates {
    inner: Arc<Inner>,
    order: mpsc::Sender<Order>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Inner {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap()
    }

    fn save(&self) {
        let kept = self.kept().clone();
        let (path, part) = (self.app.data.join("updates.json"), self.app.data.join("updates.json.tmp"));
        let _ = std::fs::create_dir_all(&self.app.data);
        if let Ok(text) = serde_json::to_vec_pretty(&kept)
            && place::write(&part, &text).is_ok()
        {
            let _ = place::patiently(|| std::fs::rename(&part, &path));
        }
    }

    fn release(&self) -> Option<Release> {
        #[cfg(feature = "pretend")]
        if let Some(release) = self.made_up.lock().unwrap().clone() {
            return Some(release);
        }
        let text = self.kept().text.clone()?;
        open(&text, &self.app.name, &keys()).ok().filter(|release| newer(release, &self.version))
    }

    fn set(&self, stage: Stage) {
        *self.stage.lock().unwrap() = stage;
        (self.changed)();
    }

    /// What it is while nothing is going on.
    fn rest(&self) -> Stage {
        let not_now = self.kept().not_now.clone();
        match self.release() {
            Some(release) if self.kept().on && not_now != Some(release.version.to_string()) => Stage::Found,
            _ => Stage::Quiet,
        }
    }

    fn settle(&self) {
        let rest = self.rest();
        let mut stage = self.stage.lock().unwrap();
        // That this one is up to date is only worth saying until there's a newer one.
        let over = *stage == Stage::Done && rest == Stage::Found;
        if (over || matches!(*stage, Stage::Quiet | Stage::Found)) && *stage != rest {
            *stage = rest;
            drop(stage);
            (self.changed)();
        }
    }

    /// What went wrong is about a version that may not be the newest any more.
    fn forget_trouble(&self) {
        if matches!(*self.stage.lock().unwrap(), Stage::Trouble(_)) {
            self.set(self.rest());
        }
    }

    /// False if it should be tried again soon.
    fn look(&self) -> bool {
        self.heard(crate::look(&self.app))
    }

    fn heard(&self, found: Result<Option<(Release, String)>, String>) -> bool {
        self.failed.store(found.is_err(), Relaxed);
        let Ok(found) = found else {
            // The page says so.
            (self.changed)();
            return false;
        };
        let text = found.map(|(_, text)| text);
        let another = {
            let mut kept = self.kept();
            // It may have been switched off while it looked.
            if !kept.on {
                return true;
            }
            let another = kept.text != text;
            (kept.looked, kept.text) = (now(), text);
            another
        };
        self.save();
        if another {
            self.forget_trouble();
        }
        self.settle();
        // The page may say when it last looked.
        (self.changed)();
        true
    }

    fn get(&self) {
        let Some(release) = self.release() else { return self.set(Stage::Quiet) };
        let last = std::cell::Cell::new(0);
        let got = crate::fetch(&self.app, &release, &self.stop, &|percent| {
            if last.replace(percent) != percent {
                self.set(Stage::Getting(percent));
            }
        });
        match got {
            // Pressed just before it was all there.
            Ok(_) if self.stop.load(Relaxed) => self.set(self.rest()),
            Ok(file) => {
                *self.file.lock().unwrap() = Some((release, file));
                self.set(Stage::Ready);
            }
            Err(why) if why == STOPPED => self.set(self.rest()),
            Err(why) => self.set(Stage::Trouble(why)),
        }
    }

    /// How long to wait in one go, and whether it's time for a look then.
    fn nap(&self, failed: Option<u64>) -> Option<(Duration, bool)> {
        let (wait, longest) = (self.wait(failed)?, Duration::from_secs(LONGEST));
        Some((wait.min(longest), wait <= longest))
    }

    /// How long until the next look, if there's to be one.
    fn wait(&self, failed: Option<u64>) -> Option<Duration> {
        let (kept, now) = (self.kept(), now());
        // A time that's still to come is from a clock that was wrong.
        let looked = if kept.looked > now { 0 } else { kept.looked };
        kept.on.then(|| Duration::from_secs(failed.unwrap_or(0).max((looked + DAY).saturating_sub(now))))
    }
}

impl Updates {
    /// `renewed` is whether it was started as the new version, with `--renewed`. `changed` is called when there's something else to show.
    pub fn new(app: App, version: &str, renewed: bool, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let updates = Self::still(app, version, renewed, changed);
        updates.0.begin(updates.1);
        updates.0
    }

    fn still(app: App, version: &str, renewed: bool, changed: impl Fn() + Send + Sync + 'static) -> (Self, mpsc::Receiver<Order>) {
        let kept = place::patiently(|| std::fs::read(app.data.join("updates.json"))).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let inner = Arc::new(Inner { app, version: version.into(), kept: Mutex::new(kept), stage: Mutex::new(Stage::Quiet), file: Mutex::default(), stop: AtomicBool::new(false), failed: AtomicBool::new(false), #[cfg(feature = "pretend")] made_up: Mutex::default(), changed: Box::new(changed) });
        let first = if renewed { Stage::Done } else { inner.rest() };
        *inner.stage.lock().unwrap() = first;
        let (order, orders) = mpsc::channel();
        (Self { inner, order }, orders)
    }

    /// Without the thread, for drawing and for tests: nothing is looked for or got.
    pub fn asleep(app: App, version: &str) -> Self {
        let (mut updates, orders) = Self::still(app, version, false, || {});
        // Orders go nowhere, but giving one is no error.
        updates.order = mpsc::channel().0;
        drop(orders);
        updates
    }

    fn begin(&self, orders: mpsc::Receiver<Order>) {
        let inner = self.inner.clone();
        std::thread::spawn(move || {
            // A PC that's starting up has other things to do.
            let mut failed = Some(FIRST);
            loop {
                let (order, due) = match inner.nap(failed) {
                    Some((wait, due)) => (orders.recv_timeout(wait), due),
                    None => (orders.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected), false),
                };
                match order {
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Ok(Order::Get) => inner.get(),
                    Err(mpsc::RecvTimeoutError::Timeout) if !due => {}
                    // It may have been switched off again since.
                    Ok(Order::Look) | Err(mpsc::RecvTimeoutError::Timeout) if inner.kept().on => failed = if inner.look() { None } else { Some(AGAIN) },
                    _ => {}
                }
            }
        });
    }

    pub fn on(&self) -> bool {
        self.inner.kept().on
    }

    /// Switched on it looks right away. Switched off it forgets what it found.
    pub fn turn(&self, on: bool) {
        *self.inner.kept() = Kept { on, ..Default::default() };
        self.inner.failed.store(false, Relaxed);
        self.stop();
        self.inner.save();
        self.inner.forget_trouble();
        self.inner.settle();
        if on {
            let _ = self.order.send(Order::Look);
        }
    }

    pub fn stage(&self) -> Stage {
        self.inner.stage.lock().unwrap().clone()
    }

    /// The new version, also if someone didn't want to hear about it.
    pub fn release(&self) -> Option<Release> {
        self.inner.release()
    }

    /// How long ago it last looked, in seconds.
    pub fn looked(&self) -> Option<u64> {
        Some(self.inner.kept().looked).filter(|at| *at > 0).map(|at| now().saturating_sub(at))
    }

    /// Whether the last look didn't get through.
    pub fn failed(&self) -> bool {
        self.inner.failed.load(Relaxed)
    }

    /// Whether the icon should have its dot.
    pub fn dot(&self) -> bool {
        !matches!(self.stage(), Stage::Quiet | Stage::Done)
    }

    pub fn get(&self) {
        if matches!(self.stage(), Stage::Quiet | Stage::Found | Stage::Trouble(_) | Stage::Done) && self.inner.release().is_some() {
            self.inner.stop.store(false, Relaxed);
            self.inner.set(Stage::Getting(0));
            let _ = self.order.send(Order::Get);
        }
    }

    pub fn stop(&self) {
        self.inner.stop.store(true, Relaxed);
        if self.stage() == Stage::Ready {
            self.inner.set(self.inner.rest());
        }
    }

    /// Says nothing more about this version. The next one is told about again.
    pub fn not_now(&self) {
        let version = self.inner.release().map(|release| release.version.to_string());
        self.inner.kept().not_now = version;
        self.inner.save();
        self.inner.set(Stage::Quiet);
    }

    /// That it's up to date has been read.
    pub fn seen(&self) {
        if self.stage() == Stage::Done {
            self.inner.set(self.inner.rest());
        }
    }

    /// Puts what's ready in place, on a thread of its own. `aside` lets go of what only one copy can have, such as the icon and its keys,
    /// and `back` takes it up again if the new one didn't start. If it did, `leave` ends this one.
    pub fn put(&self, start: Start, aside: impl Fn() -> Result<(), String> + Send + 'static, back: impl Fn() + Send + 'static, leave: impl FnOnce() + Send + 'static) {
        let mut stage = self.inner.stage.lock().unwrap();
        if *stage != Stage::Ready {
            return;
        }
        *stage = Stage::Starting;
        drop(stage);
        let inner = self.inner.clone();
        std::thread::spawn(move || {
            let ready = inner.file.lock().unwrap().take();
            let Some((release, file)) = ready else { return inner.set(inner.rest()) };
            match place::put(&inner.app, &release, &file, &Place { start, aside: &aside, back: &back }) {
                Ok(()) => leave(),
                Err(why) => inner.set(Stage::Trouble(why)),
            }
        });
    }

    /// For pictures and tests of the apps: as if this had been found, and this were going on.
    #[cfg(feature = "pretend")]
    pub fn pretend(&self, version: &str, news: &[&str], stage: Stage) {
        let news = news.iter().map(|line| (*line).to_owned()).collect();
        *self.inner.made_up.lock().unwrap() = crate::Version::read(version).map(|version| Release { version, size: 1, sum: [0; 32], news });
        (self.inner.kept().on, self.inner.kept().looked) = (true, now());
        *self.inner.stage.lock().unwrap() = stage;
    }

    /// The same for a look that didn't get through.
    #[cfg(feature = "pretend")]
    pub fn pretend_failed(&self) {
        self.inner.heard(Err("No internet".into()));
    }
}

/// With the feature `pretend`, which the apps' own tests bring along.
#[cfg(all(test, feature = "pretend"))]
mod tests {
    use super::*;

    #[test]
    fn a_program_thats_new_itself_can_get_the_next_one() {
        let data = std::env::temp_dir().join(format!("renew-next-{}", std::process::id()));
        let app = App { name: "Made up".into(), repo: "nobody/made-up".into(), exe: data.join("Made up.exe"), data, files: Vec::new() };
        let (updates, _orders) = Updates::still(app, "0.2.0", true, || {});
        updates.inner.settle();
        assert_eq!(updates.stage(), Stage::Done, "nothing newer, so it goes on saying that it's up to date");
        // Nobody has looked at that yet, and there's another one already.
        updates.pretend("0.3.0", &[], Stage::Done);
        updates.get();
        assert_eq!(updates.stage(), Stage::Getting(0));
        updates.pretend("0.3.0", &[], Stage::Done);
        updates.inner.settle();
        assert_eq!(updates.stage(), Stage::Found);
    }

    fn made_up(name: &str) -> App {
        let data = std::env::temp_dir().join(format!("renew-{name}-{}", std::process::id()));
        App { name: "Made up".into(), repo: "nobody/made-up".into(), exe: data.join("Made up.exe"), data, files: Vec::new() }
    }

    #[test]
    fn what_was_switched_on_stays_on_when_the_file_is_held_for_a_moment() {
        use std::os::windows::fs::OpenOptionsExt;
        let app = made_up("held");
        std::fs::create_dir_all(&app.data).unwrap();
        let (folder, file) = (app.data.clone(), app.data.join("updates.json"));
        std::fs::write(&file, r#"{"on":true}"#).unwrap();
        // The way a virus scanner may have it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(held);
        });
        let (updates, _orders) = Updates::still(app, "0.2.0", false, || {});
        letting_go.join().unwrap();
        assert!(updates.on());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_clock_that_was_ahead_puts_nothing_off() {
        let (updates, _orders) = Updates::still(made_up("clock"), "0.2.0", false, || {});
        *updates.inner.kept() = Kept { on: true, looked: now() + 30 * DAY, ..Default::default() };
        assert_eq!(updates.inner.wait(Some(FIRST)), Some(Duration::from_secs(FIRST)));
        updates.inner.kept().looked = now();
        assert!(updates.inner.wait(None).unwrap() > Duration::from_secs(AGAIN), "it has just looked");
    }

    #[test]
    fn a_day_with_a_sleep_in_it_is_no_longer_than_another() {
        let (updates, _orders) = Updates::still(made_up("sleep"), "0.2.0", false, || {});
        let nap = |ago: u64, failed| {
            *updates.inner.kept() = Kept { on: true, looked: now() - ago, ..Default::default() };
            updates.inner.nap(failed).map(|(wait, due)| (wait.as_secs().div_ceil(60), due))
        };
        // A wait stands still while the PC sleeps, so the clock is looked at every hour.
        assert_eq!(nap(0, None), Some((60, false)));
        assert_eq!(nap(DAY - 1800, None), Some((30, true)));
        assert_eq!(nap(3 * DAY, None), Some((0, true)));
        // What failed is tried again after one of those, and not put off for ever.
        assert_eq!(nap(3 * DAY, Some(AGAIN)), Some((60, true)));
        assert_eq!(nap(0, Some(FIRST)), Some((60, false)));
        updates.inner.kept().on = false;
        assert_eq!(updates.inner.nap(None), None);
    }

    #[test]
    fn a_look_that_didnt_get_through_is_told_about() {
        let told = Arc::new(AtomicBool::new(false));
        let tell = told.clone();
        let app = made_up("failed");
        let folder = app.data.clone();
        let (updates, _orders) = Updates::still(app, "0.2.0", false, move || tell.store(true, Relaxed));
        updates.turn(true);
        told.store(false, Relaxed);
        assert!(!updates.failed(), "it's looking");
        assert!(!updates.inner.heard(Err("No internet".into())));
        assert!(updates.failed() && updates.looked().is_none() && told.load(Relaxed));
        assert!(updates.inner.heard(Ok(None)));
        assert!(!updates.failed() && updates.looked().is_some());
        // Switched off and on again, it's looking again.
        updates.inner.heard(Err("No internet".into()));
        updates.turn(true);
        assert!(!updates.failed());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
