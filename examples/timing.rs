//! How long it takes to go through drives: `cargo run --release --example timing -- C:\ D:\`. Only names and sizes are looked at,
//! nothing is opened, written or changed.

use std::{path::{Path, PathBuf}, sync::{Condvar, Mutex}, time::Instant};
use tidy::{listing::{self, Entry}, scan::{self, Progress}};

/// Goes through everything with one of the two ways of listing. Gives back how many files there are and their size.
fn walk(root: &Path, helpers: usize, plain: bool) -> (u64, u64) {
    let (queue, more, sum) = (Mutex::new((vec![root.to_owned()], 0)), Condvar::new(), Mutex::new((0, 0)));
    std::thread::scope(|scope| {
        for _ in 0..helpers {
            scope.spawn(|| {
                let (mut many, mut size) = (0, 0);
                loop {
                    let mut waiting = queue.lock().unwrap();
                    let folder: PathBuf = loop {
                        if let Some(folder) = waiting.0.pop() { waiting.1 += 1; break folder }
                        if waiting.1 == 0 { more.notify_all(); let mut sum = sum.lock().unwrap(); *sum = (sum.0 + many, sum.1 + size); return }
                        waiting = more.wait(waiting).unwrap();
                    };
                    drop(waiting);
                    let mut below = vec![];
                    let mut tell = |entry: Entry| if entry.folder { below.push(folder.join(entry.name)) } else { many += 1; size += entry.size };
                    let _ = if plain { listing::plainly(&folder, &mut tell) } else { listing::each(&folder, &mut tell) };
                    let mut waiting = queue.lock().unwrap();
                    waiting.0.extend(below);
                    waiting.1 -= 1;
                    drop(waiting);
                    more.notify_all();
                }
            });
        }
    });
    sum.into_inner().unwrap()
}

fn main() {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    for root in std::env::args().skip(1).map(PathBuf::from) {
        println!("{}", root.display());
        for helpers in [cores / 4, cores / 2, cores] {
            for plain in [true, false, true, false] {
                let begin = Instant::now();
                let (many, size) = walk(&root, helpers.max(1), plain);
                println!("  {} with {helpers:2} helpers: {:6.2} s, {many} files, {} GB", if plain { "plain" } else { "quick" }, begin.elapsed().as_secs_f32(), size >> 30);
            }
        }
        for helpers in [(cores / 2).clamp(2, 12), cores.clamp(4, 24)] {
            let begin = Instant::now();
            let drive = scan::drive(&root, helpers, &Progress::default()).unwrap();
            let listed: usize = drive.folders.iter().map(|folder| folder.files.len()).sum();
            println!("  whole look with {helpers:2} helpers: {:6.2} s, {} files, {} folders kept, {listed} files listed, {} shut", begin.elapsed().as_secs_f32(), drive.folders[0].many, drive.folders.len(), drive.shut);
        }
    }
}
