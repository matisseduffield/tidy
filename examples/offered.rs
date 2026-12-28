//! What "Saved twice" and "Untouched" would offer on real drives: `cargo run --release --example offered -- C:\`. Files are only read and
//! compared, nothing is written or changed. The lists hold real names, so they stay on the PC they were made on.

use std::{collections::HashMap, path::PathBuf, time::{Instant, SystemTime}};
use tidy::{scan::{self, Progress}, sift, twins};

const MB: u64 = 1 << 20;
const YEAR: u64 = 365 * 24 * 60 * 60;

fn main() {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    for root in std::env::args().skip(1).map(PathBuf::from) {
        let begin = Instant::now();
        let drive = scan::drive(&root, cores.clamp(4, 24), &Progress::default()).unwrap();
        let path = |(at, file): (usize, usize)| {
            let mut path = root.clone();
            path.extend(drive.parts(at));
            path.join(&drive.folders[at].files[file].name)
        };
        let mut sizes: HashMap<u64, Vec<(PathBuf, u64)>> = HashMap::new();
        for (at, folder) in drive.folders.iter().enumerate() {
            for (file, held) in folder.files.iter().enumerate() {
                if held.long >= MB && sift::is_personal(&drive, (at, file)) { sizes.entry(held.long).or_default().push((path((at, file)), held.long)) }
            }
        }
        let groups = twins::find(twins::worth(sizes.into_values().filter(|same| same.len() > 1).flatten()), cores.clamp(2, 8), &Progress::default()).unwrap();
        println!("== {}: {} groups in {:.0} s. * is what \"Pick the sure ones\" picks", root.display(), groups.len(), begin.elapsed().as_secs_f32());
        let (mut many, mut sum) = (0, 0);
        for (size, paths) in &groups {
            let extra = twins::extra(paths);
            many += extra.len();
            sum += extra.len() as u64 * size;
            println!("{} MB", size / MB);
            for (at, path) in paths.iter().enumerate() { println!("  {} {}", if extra.contains(&at) { '*' } else { ' ' }, path.display()) }
        }
        println!("== sure ones: {many} files, {} MB", sum / MB);
        let untouched = sift::untouched(&drive, now - YEAR);
        println!("== untouched for a year: {}", untouched.len());
        for spot in untouched { println!("    {}", path(spot).display()) }
    }
}
