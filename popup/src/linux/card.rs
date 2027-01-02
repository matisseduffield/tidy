//! A small card for what someone should know now. On Linux every desktop has messages of its own in its own look, so it's one of those.

use eframe::egui::{self, Rect, Vec2};
use std::{sync::Mutex, time::Duration};

#[allow(dead_code)]
pub struct Card {
    pub says: String,
    pub size: Vec2,
    pub stays: Duration,
    pub draw: Box<dyn FnMut(&mut egui::Ui, Rect) -> bool>,
}

static THERE: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

pub fn like(_: bool, _: bool) {}

pub fn show(about: &str, mut make: impl FnMut() -> Option<Card> + Send + 'static) {
    let about = about.to_owned();
    std::thread::spawn(move || {
        let Some(says) = make().map(|card| card.says) else { return };
        let old = THERE.lock().unwrap().iter().find(|(other, _)| *other == about).map_or(0, |(_, number)| *number);
        let (title, text) = says.split_once(". ").map_or((says.as_str(), ""), |(title, text)| (title, text));
        if let Some(number) = crate::desk::say(None, title, text, old) {
            let mut there = THERE.lock().unwrap();
            there.retain(|(other, _)| *other != about);
            there.push((about, number));
        }
    });
}

pub fn take_back(about: &str) {
    let mut there = THERE.lock().unwrap();
    if let Some(at) = there.iter().position(|(other, _)| other == about) {
        let (_, number) = there.remove(at);
        std::thread::spawn(move || crate::desk::unsay(number));
    }
}
