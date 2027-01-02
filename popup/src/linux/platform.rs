//! What this app hears and asks for on Linux. All of the work is in `desk`.

pub use crate::desk::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event { Opened { menu: bool }, Shown, Closed, Keys, Beside, Middle, Locked, Due }

fn heard(what: Heard) -> Option<Event> {
    Some(match what {
        Heard::Opened { menu } => Event::Opened { menu },
        Heard::Again => Event::Opened { menu: false },
        Heard::Shown => Event::Shown,
        Heard::Closed => Event::Closed,
        Heard::Keys(_) => Event::Keys,
        Heard::Beside => Event::Beside,
        Heard::Middle => Event::Middle,
        Heard::Locked => Event::Locked,
        Heard::Due => Event::Due,
        Heard::Refused(_) | Heard::Back | Heard::Quit | Heard::Twice | Heard::Big => return None,
    })
}

pub fn start_shell(window: Window, tell: impl Fn(Event) + Send + Sync + 'static) {
    keys_open(true);
    start(window, move |what| _ = heard(what).map(&tell));
}

/// Asks for `Event::Keys` whenever these are pressed.
pub fn listen_for(keys: Option<(u32, u32)>) {
    set_all_keys(&[keys]);
}
