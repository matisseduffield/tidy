//! Stopping the app, whoever asks for that: the app itself, another start of it, or Windows when it shuts down. The same file in every
//! app. What has to be finished first is finished, and nothing that must come to its end, such as putting files back, is left halfway.

use crate::platform;
use std::sync::{Mutex, MutexGuard, OnceLock};

type What = Box<dyn Fn() + Send + Sync>;
static FIRST: OnceLock<What> = OnceLock::new();
static LAST: OnceLock<What> = OnceLock::new();

/// For an app that has to be told when it's asked to stop from outside. `what` runs on a thread of its own, so it may wait for the one
/// that draws, and the app stops when it comes back. Without this it stops at once.
pub fn before_leaving(what: impl Fn() + Send + Sync + 'static) {
    let _ = FIRST.set(Box::new(what));
}

/// Is done once before the program ends, however it's asked to, also when the PC is shut down. It should take no more than three seconds,
/// as Windows only waits for five, and it may be done on any thread, so it can't wait for one.
pub fn at_last(what: impl Fn() + Send + Sync + 'static) {
    let _ = LAST.set(Box::new(what));
}

/// How much is under way, and whether the app is to stop once none of it is.
#[derive(Default)]
struct State {
    many: usize,
    over: bool,
}

static STATE: Mutex<State> = Mutex::new(State { many: 0, over: false });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl State {
    /// False if it's too late to begin anything.
    fn begin(&mut self) -> bool {
        if !self.over {
            self.many += 1;
        }
        !self.over
    }

    /// Whether the app can stop now. The next one says that too.
    fn end(&mut self) -> bool {
        self.many -= 1;
        self.over && self.many == 0
    }

    fn stop(&mut self) -> bool {
        self.over = true;
        self.many == 0
    }
}

/// For as long as it's held, the app doesn't stop by itself.
pub struct UnderWay(());

impl Drop for UnderWay {
    fn drop(&mut self) {
        let last = state().end();
        if last {
            platform::leave()
        }
    }
}

/// None if the app is about to stop, and then it's not to be begun.
pub fn under_way() -> Option<UnderWay> {
    // Not `then_some`: that would make one either way, and drop it while the state is still held.
    state().begin().then(|| UnderWay(()))
}

/// Stops the app, now or as soon as nothing's under way any more.
pub fn leave() {
    let now = state().stop();
    if now {
        platform::leave()
    }
}

/// Another start of the app wants this one to stop, or Windows is about to stop them all. Runs on the thread of the icon's window.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn asked(by_windows: bool) {
    if by_windows && FIRST.get().is_none() && LAST.get().is_none() && state().many == 0 {
        // Nothing would be lost, so Windows can end it whenever it likes.
        return;
    }
    if let Some(first) = FIRST.get() {
        let work = std::thread::spawn(first);
        platform::answer_until(|| work.is_finished());
    }
    leave();
    if by_windows {
        // Something's still under way. As soon as this comes back Windows may end the program, so that gets a little longer.
        let since = std::time::Instant::now();
        platform::answer_until(|| since.elapsed().as_secs() >= 3);
    }
}

/// What `at_last` was told, once. Two may ask at the same time. The second waits, as the first one to get to the end stops them both.
pub(crate) fn last_words() {
    static SAID: Mutex<bool> = Mutex::new(false);
    let mut said = SAID.lock().unwrap_or_else(|broken| broken.into_inner());
    if !std::mem::replace(&mut *said, true)
        && let Some(last) = LAST.get()
    {
        last();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_after_the_last_of_them_and_begins_no_other() {
        let mut state = State::default();
        assert!(state.begin() && state.begin());
        assert!(!state.end(), "nobody wants it to stop");
        assert!(state.begin() && !state.stop() && !state.begin());
        assert!(!state.end() && state.end());
        assert!(State::default().stop());
    }
}
