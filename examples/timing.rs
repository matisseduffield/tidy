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

/// How much memory this program has to itself, now and at its most, and its processor time so far, in MB and seconds.
#[cfg(windows)]
fn costs() -> (u64, u64, f64) {
    use windows_sys::Win32::System::{ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX}, Threading::{GetCurrentProcess, GetProcessTimes}};
    unsafe {
        let mut about: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut about).cast(), size_of_val(&about) as u32);
        let (mut a, mut b, mut kernel, mut user) = std::mem::zeroed();
        GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user);
        let seconds = |time: windows_sys::Win32::Foundation::FILETIME| (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as f64 / 1e7;
        (about.PrivateUsage as u64 >> 20, about.PeakPagefileUsage as u64 >> 20, seconds(kernel) + seconds(user))
    }
}

#[cfg(not(windows))]
fn costs() -> (u64, u64, f64) { (0, 0, 0.0) }

/// `-- whole C:\` for one whole look, `-- names C:\Users\sam`, `-- index .`, `-- heaps .` and `-- starts .` for the other things that are found out, and what each costs.
fn one(what: &str, root: PathBuf) {
    let (before, begin) = (costs(), Instant::now());
    let kept: Box<dyn std::any::Any> = if what == "names" {
        let files = tidy::find::files(&[root], 2_000_000, &Default::default());
        println!("{} names", files.len());
        let begin = Instant::now();
        let packed = tidy::find::Packed::of(&files);
        print!("packed in {:.0} ms, takes {} KB, open again in", begin.elapsed().as_secs_f32() * 1000.0, packed.takes() >> 10);
        for _ in 0..5 {
            let begin = Instant::now();
            assert_eq!(packed.open().unwrap().len(), files.len());
            print!(" {:.0}", begin.elapsed().as_secs_f32() * 1000.0);
        }
        println!(" ms");
        Box::new(files)
    } else if what == "heaps" {
        let heaps = tidy::machine::find().heaps(Default::default());
        println!("{} files that can go", heaps.iter().flat_map(|heap| &heap.piles).map(|pile| pile.files.len()).sum::<usize>());
        let begin = Instant::now();
        let packed = tidy::clean::Packed::of(heaps.iter().flat_map(|heap| &heap.piles)).unwrap();
        print!("packed in {:.0} ms, takes {} KB, open again in", begin.elapsed().as_secs_f32() * 1000.0, packed.takes() >> 10);
        for _ in 0..5 {
            let begin = Instant::now();
            assert!(packed.open().is_some());
            print!(" {:.0}", begin.elapsed().as_secs_f32() * 1000.0);
        }
        println!(" ms");
        Box::new(heaps)
    } else if what == "index" {
        // Both at once, as the app does it.
        let machine = tidy::machine::find();
        let (things, files) = std::thread::scope(|s| {
            let things = s.spawn(|| (machine.things(), begin.elapsed()));
            let files = (machine.files(false, &Default::default()), begin.elapsed());
            (things.join().unwrap(), files)
        });
        println!("{} things after {:.2} s, {} names after {:.2} s", things.0.len(), things.1.as_secs_f32(), files.0.len(), files.1.as_secs_f32());
        let begin = Instant::now();
        let packed = tidy::find::Packed::of(&files.0);
        print!("packed in {:.0} ms, takes {} KB, open again in", begin.elapsed().as_secs_f32() * 1000.0, packed.takes() >> 10);
        for _ in 0..5 {
            let begin = Instant::now();
            assert_eq!(packed.open().unwrap().len(), files.0.len());
            print!(" {:.0}", begin.elapsed().as_secs_f32() * 1000.0);
        }
        println!(" ms");
        Box::new((things.0, files.0))
    } else if what == "starts" {
        Box::new(tidy::machine::find().starts(&Default::default()))
    } else {
        let drive = scan::drive(&root, tidy::prefs::Speed::Normal.helpers(std::thread::available_parallelism().map_or(4, |n| n.get())), &Progress::default()).unwrap();
        println!("{} files, {} folders kept, sums {:?}", drive.folders[0].many, drive.folders.len(), drive.folders[0].sizes);
        Box::new(drive)
    };
    let (after, long) = (costs(), begin.elapsed().as_secs_f32());
    println!("{long:.2} s, processor {:.2} s, memory {} MB, with it {} MB, at its most {} MB", after.2 - before.2, before.0, after.0, after.1);
    drop(kept);
    println!("without it {} MB", costs().0);
}

fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    if let [what, root] = &asked[..] && ["whole", "names", "heaps", "index", "starts"].contains(&what.as_str()) { return one(what, root.into()) }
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
        for helpers in [tidy::prefs::Speed::Normal, tidy::prefs::Speed::Fast].map(|speed| speed.helpers(cores)) {
            let begin = Instant::now();
            let drive = scan::drive(&root, helpers, &Progress::default()).unwrap();
            let listed: usize = drive.folders.iter().map(|folder| folder.files.len()).sum();
            println!("  whole look with {helpers:2} helpers: {:6.2} s, {} files, {} folders kept, {listed} files listed, {} shut", begin.elapsed().as_secs_f32(), drive.folders[0].many, drive.folders.len(), drive.shut);
        }
    }
}
