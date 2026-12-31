//! How long clearing takes, the way it was and the way it is: `cargo run --release --example clearing`. It makes its own files in a folder
//! of its own and only clears those. With `-- look` it also says how long it takes to find what can go on this PC, which changes nothing.

use std::{fs, path::Path, time::{Duration, Instant, SystemTime}};
use tidy::{clean::{self, Pile, Rules}, machine};

const FILES: usize = 6000;

/// One by one, and asking anew for each where it is and what it is.
fn before(pile: &Pile) -> u64 {
    let place = pile.place.canonicalize().unwrap();
    let mut freed = 0;
    for clean::Item { path: file, size, .. } in &pile.files {
        let inside = file.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(&place));
        if inside && fs::symlink_metadata(file).is_ok_and(|about| about.is_file() && about.len() == *size) && fs::remove_file(file).is_ok() { freed += size }
    }
    freed
}

fn make(home: &Path) {
    for n in 0..FILES {
        let folder = home.join(format!("{}/{}", n % 20, n % 300));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{n}.tmp")), vec![7; 2000 + n]).unwrap();
    }
}

fn main() {
    let later = SystemTime::now() + Duration::from_secs(3 * 86_400);
    let home = std::env::temp_dir().join(format!("tidy-clearing-{}", std::process::id()));
    for round in 1..=3 {
        for new in [false, true] {
            make(&home);
            let since = Instant::now();
            let pile = clean::pile(&home, later, Rules::default());
            let looked = since.elapsed();
            let since = Instant::now();
            let freed = if new { clean::clear(&pile, later) } else { before(&pile) };
            println!("{round}: {} {} files, looking {looked:.2?}, clearing {:.2?}, {}", if new { "now   " } else { "before" }, pile.files.len(), since.elapsed(), if freed == pile.total() { "all gone" } else { "SOME STAYED" });
        }
    }
    let _ = fs::remove_dir_all(&home);
    if std::env::args().any(|word| word == "look") {
        // Only sizes, no names.
        for _ in 0..3 {
            let since = Instant::now();
            let heaps = machine::find().heaps(Rules::default());
            println!("looking for all that can go: {:.2?}", since.elapsed());
            for heap in heaps {
                let count = |new: bool| heap.items().filter(|(_, fresh)| *fresh == new).fold((0, 0), |(many, size), (item, _)| (many + 1, size + item.size));
                let ((old, size), (new, more)) = (count(false), count(true));
                println!("  {:?}: {} MB in {old} things, and {} MB in {new} that are too new", heap.junk, size >> 20, more >> 20);
            }
        }
    }
}
