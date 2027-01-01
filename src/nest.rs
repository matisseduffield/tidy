//! A map with folders inside folders: each is a frame with its name on top and what's in it below, as far down as there's room.

use crate::{kinds::{self, Kind}, map, scan::Drive, tiles};
use std::collections::HashSet;

/// What's being looked into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Folder(usize),
    /// Everything of one kind, wherever it is.
    Kind(Kind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Folder(usize),
    /// A big file: its folder, and which of the files there.
    File(usize, usize),
    /// Everything that's too small to be seen by itself.
    Rest,
}

/// Something on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// Left, top, width and height.
    pub place: [f32; 4],
    pub deep: u8,
    /// Which of the outermost ones it's in.
    pub nth: usize,
    pub what: Thing,
    pub size: u64,
    pub kind: Kind,
    /// How high the part with its name is, if what's in it is shown.
    pub frame: Option<f32>,
}

/// Smaller than this, in points of area, nobody could point at it.
const LEAST: f32 = 40.0;
const DEEPEST: u8 = 6;

/// How much is between two blocks: less if they're small, or there'd be more gap than block.
fn gap(deep: u8, each: f32) -> f32 { if each < 260.0 { 1.5 } else if deep > 0 || each < 900.0 { 3.0 } else { 5.0 } }

/// What a folder holds most of.
pub fn most_of(drive: &Drive, at: usize) -> Kind {
    let sizes = &drive.folders[at].sizes;
    // The first of those with the same size.
    kinds::ALL.into_iter().rev().max_by_key(|kind| sizes[*kind as usize]).unwrap_or(Kind::Other)
}

/// What's right in there, biggest first. Whatever is too small to be known comes as one.
pub fn within(drive: &Drive, root: Root) -> Vec<(Thing, u64, Kind)> {
    let (mut all, whole, rest_kind): (Vec<_>, u64, Kind) = match root {
        Root::Folder(at) => {
            let folder = &drive.folders[at];
            let place = kinds::of_folder(&drive.parts(at));
            let below = folder.inside.iter().map(|&i| (Thing::Folder(i), drive.folders[i].total(), most_of(drive, i)));
            let files = folder.files.iter().enumerate().map(|(nth, file)| (Thing::File(at, nth), file.size, place.unwrap_or_else(|| kinds::of_file(&file.name))));
            (below.chain(files).filter(|(_, size, _)| *size > 0).collect(), folder.total(), if at == 0 { Kind::Windows } else { most_of(drive, at) })
        }
        Root::Kind(kind) => {
            let (places, files, rest) = tiles::places(drive, kind);
            let files = files.into_iter().map(|(at, nth)| (Thing::File(at, nth), drive.folders[at].files[nth].size, kind));
            let all: Vec<_> = places.into_iter().map(|at| (Thing::Folder(at), drive.folders[at].total(), kind)).chain(files).collect();
            let whole = all.iter().map(|(_, size, _)| size).sum::<u64>() + rest;
            (all, whole, kind)
        }
    };
    let rest = whole.saturating_sub(all.iter().map(|(_, size, _)| size).sum());
    if rest > 0 { all.push((Thing::Rest, rest, rest_kind)) }
    all.sort_by_key(|(_, size, _)| std::cmp::Reverse(*size));
    all
}

/// Goes on down while there's only one folder worth seeing. A game stays whole.
fn only(drive: &Drive, games: &HashSet<usize>, mut at: usize) -> usize {
    loop {
        let all = drive.folders[at].total();
        let Some(&next) = drive.folders[at].inside.iter().max_by_key(|&&i| drive.folders[i].total()) else { return at };
        if games.contains(&next) || (all - drive.folders[next].total().min(all)) * 50 >= all { return at }
        at = next;
    }
}

/// Everything that's seen, with what's inside something after it. Games are shown closed unless one is what's looked into.
pub fn blocks(drive: &Drive, games: &HashSet<usize>, root: Root, wide: f32, high: f32) -> Vec<Block> {
    let mut out = vec![];
    fill(drive, games, root, [0.0, 0.0, wide, high], 0, 0, &mut out);
    out
}

fn fill(drive: &Drive, games: &HashSet<usize>, root: Root, [left, top, wide, high]: [f32; 4], deep: u8, outer: usize, out: &mut Vec<Block>) {
    let mut list = within(drive, root);
    let all = list.iter().map(|(_, size, _)| *size as f32).sum::<f32>().max(1.0);
    let many = list.iter().take_while(|(_, size, _)| *size as f32 / all * wide * high >= LEAST).count();
    let gap = gap(deep, wide * high / many.max(1) as f32);
    let (wide, high) = (wide + gap, high + gap);
    // The small ones become one. They're at the end.
    let small: u64 = list.drain(many..).map(|(_, size, _)| size).sum();
    // There may be such a one already.
    if let Some(rest) = list.iter_mut().find(|(what, ..)| *what == Thing::Rest) { rest.1 += small } else if small as f32 / all * wide * high >= LEAST {
        let kind = match root { Root::Folder(at) => most_of(drive, at), Root::Kind(kind) => kind };
        list.push((Thing::Rest, small, kind));
    }
    list.sort_by_key(|(_, size, _)| std::cmp::Reverse(*size));
    let shares: Vec<f32> = list.iter().map(|(_, size, _)| *size as f32).collect();
    for (nth, ((what, size, kind), [x, y, w, h])) in list.into_iter().zip(map::exactly(&shares, wide, high)).enumerate() {
        let (w, h) = (w - gap, h - gap);
        if w < 2.0 || h < 2.0 { continue }
        let nth = if deep == 0 { nth } else { outer };
        let place = [left + x, top + y, w, h];
        let opens = match what { Thing::Folder(at) if w > 44.0 && h > 40.0 && deep < DEEPEST && !games.contains(&at) => Some(only(drive, games, at)), _ => None };
        let opens = opens.filter(|&at| !drive.folders[at].inside.is_empty() || !drive.folders[at].files.is_empty());
        let edge = if deep == 0 { 5.0 } else { 3.0 };
        let name = match deep { 0 => 25.0, _ if w > 50.0 && h > 46.0 => 20.0, _ => edge };
        out.push(Block { place, deep, nth, what, size, kind, frame: opens.map(|_| name) });
        if let Some(at) = opens { fill(drive, games, Root::Folder(at), [place[0] + edge, place[1] + name, w - 2.0 * edge, h - name - edge], deep + 1, nth, out) }
    }
}
