//! Everything that moves goes through here, so it all moves alike and can all be turned off at once.
//! Nothing asks for another frame once it has arrived.

use crate::platform;
use eframe::egui::{Context, Id};
use std::{cell::Cell, time::Duration};

/// For what's small or close by, and for whole pages.
pub const QUICK: f32 = 0.14;
pub const SMOOTH: f32 = 0.22;

/// Between two pictures of something that moves all the time, such as loudness. A screen can ask for 240 a second, and nobody sees
/// the difference there.
pub const BEAT: Duration = Duration::from_micros(16_667);

#[derive(Clone, Copy)]
struct Trip {
    from: f32,
    to: f32,
    since: f64,
}

thread_local! {
    /// Everything's drawn on one thread.
    static CALM: Cell<bool> = const { Cell::new(false) };
}

/// Asked whenever the popup opens, as Windows has a switch for animations.
pub fn settle(still: bool) {
    CALM.set(still || platform::wants_calm());
}

/// Whether things should be where they belong at once.
pub fn calm() -> bool {
    CALM.get()
}

/// Fast at first, then settling.
pub fn ease(at: f32) -> f32 {
    1.0 - (1.0 - at.clamp(0.0, 1.0)).powi(3)
}

/// Goes from 0 to 1 when `on` turns true, and back.
pub fn turn(ctx: &Context, id: Id, on: bool, seconds: f32) -> f32 {
    let seconds = if calm() { 0.0 } else { seconds };
    ctx.animate_bool_with_time_and_easing(id, on, seconds, ease)
}

/// Follows a number that changes now and then, such as where a highlight belongs. The first time it's there at once.
pub fn follow(ctx: &Context, id: Id, to: f32, seconds: f32) -> f32 {
    let (here, moving) = step(ctx, id, to, seconds);
    if moving {
        ctx.request_repaint();
    }
    here
}

/// The same for what hardly ever rests. It doesn't ask for every picture that the screen could show.
pub fn drift(ctx: &Context, id: Id, to: f32, seconds: f32) -> f32 {
    let (here, moving) = step(ctx, id, to, seconds);
    if moving {
        ctx.request_repaint_after(BEAT);
    }
    here
}

/// Puts what `follow` follows somewhere without going there.
pub fn jump(ctx: &Context, id: Id, to: f32) {
    ctx.data_mut(|d| d.insert_temp(id, Trip { from: to, to, since: f64::NEG_INFINITY }));
}

fn step(ctx: &Context, id: Id, to: f32, seconds: f32) -> (f32, bool) {
    let seconds = if calm() { 0.0 } else { seconds };
    let now = ctx.input(|i| i.time);
    let mut trip = ctx.data(|d| d.get_temp::<Trip>(id)).unwrap_or(Trip { from: to, to, since: f64::NEG_INFINITY });
    let place = |trip: Trip| {
        let gone = if seconds > 0.0 { ((now - trip.since) as f32 / seconds).min(1.0) } else { 1.0 };
        (trip.from + (trip.to - trip.from) * ease(gone), gone < 1.0)
    };
    if trip.to != to {
        trip = Trip { from: place(trip).0, to, since: now };
    }
    let (here, moving) = place(trip);
    ctx.data_mut(|d| d.insert_temp(id, trip));
    (here, moving)
}

/// Sets off something that runs its course once. Its time starts when it's first drawn, however long this frame takes.
pub fn begin(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(id, f64::NAN));
    ctx.request_repaint();
}

/// How many seconds that has been going, until `long` have gone by.
pub fn run(ctx: &Context, id: Id, long: f32) -> Option<f32> {
    let since = ctx.data(|d| d.get_temp::<f64>(id))?;
    let now = ctx.input(|i| i.time);
    let since = if since.is_nan() { now } else { since };
    let gone = (now - since) as f32;
    if calm() || gone >= long {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return None;
    }
    ctx.data_mut(|d| d.insert_temp(id, since));
    ctx.request_repaint();
    Some(gone)
}

/// The nearest whole dot of the screen, so that what's written stays sharp while it moves.
pub fn near(ctx: &Context, at: f32) -> f32 {
    let scale = ctx.pixels_per_point();
    (at * scale).round() / scale
}
