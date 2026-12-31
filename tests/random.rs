//! Folders full of whatever, compared with the plainest way there is of finding out the same. Nothing outside the temporary folder is touched.

use std::{collections::{BTreeMap, BTreeSet, HashMap}, fs, path::{Path, PathBuf}, sync::atomic::AtomicBool, time::{Duration, SystemTime, UNIX_EPOCH}};
use tidy::{clean::{self, Rules}, find, kinds, scan::{self, Progress}, twins};

struct Made(PathBuf);
impl Made {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tidy-random-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        Self(at)
    }
}
impl Drop for Made { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

/// The same numbers every time.
struct Dice(u64);
impl Dice {
    fn new(seed: u64, odd: u64) -> Self { Self(seed.wrapping_mul(odd)) }
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 >> 3 }
    fn below(&mut self, many: usize) -> usize { (self.next() % many as u64) as usize }
    fn one<'a, T: ?Sized>(&mut self, of: &[&'a T]) -> &'a T { of[self.below(of.len())] }
}

const FOLDERS: [&str; 24] = ["Users", "sam", "AppData", "Windows", "Program Files", "steamapps", "common", "Epic Games", "Launcher", "GOG Games", "Straße", "STRASSE", "İstanbul", "ﬁlms", "ΟΔΟΣ", "node_modules", ".git", "target", "Fotos’24", "日本", "a b  c", "Über", "x", "$odd"];
const FILES: [&str; 22] = ["a.txt", "Film.MKV", "ﬁnal.mp4", "İzmir.JPG", "STRAẞE.PDF", "Straße.pdf", "no ending", ".hidden", "x.İ", "two.dots.zip", "pagefile.sys", "Cargo.toml", "game.pak", "ΣΑΣ.txt", "~temp.doc", "end.a-b", "ŉ.ŉ", "ǰ.docx", "K.dll", "long.abcdefghi", "Übung (1).docx", "𝔘.zip"];

/// Folders in folders with files of all sizes.
fn fill(root: &Path, dice: &mut Dice, many: usize) {
    let mut folders = vec![root.to_owned()];
    let mut known = BTreeSet::new();
    for _ in 0..many {
        let at = folders[dice.below(folders.len())].clone();
        let folder = dice.below(3) == 0;
        let name = if folder { dice.one(&FOLDERS) } else { dice.one(&FILES) };
        let path = at.join(name);
        // Windows takes some of these for each other.
        if !known.insert(path.to_string_lossy().to_lowercase()) || fs::symlink_metadata(&path).is_ok() { continue }
        if folder { fs::create_dir(&path).unwrap(); folders.push(path); continue }
        let size = match dice.below(6) { 0 => 0, 1 => scan::LISTED - 1, 2 => scan::LISTED, 3 => dice.next() % (12 << 20), 4 => dice.next() % 5000, _ => dice.next() % (2 << 20) };
        // Only where there's Windows it's known how much room each takes.
        if cfg!(windows) { fs::write(&path, vec![7; size as usize]).unwrap() } else { fs::File::create(&path).unwrap().set_len(size).unwrap() }
    }
}

fn names(folder: &Path) -> Vec<(String, PathBuf, fs::Metadata)> {
    let mut all: Vec<_> = fs::read_dir(folder).unwrap().map(|entry| { let entry = entry.unwrap(); (entry.file_name().to_string_lossy().into_owned(), entry.path(), fs::symlink_metadata(entry.path()).unwrap()) }).collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// What a folder has: by kind, how many files, and which of them are big.
#[derive(Default, Debug, Clone, PartialEq)]
struct Sum { sizes: [u64; 6], many: u64, big: Vec<(u64, String)> }

fn add_up(at: &Path, parts: &[String], all: &mut BTreeMap<Vec<String>, Sum>, endings: &mut BTreeMap<String, (u64, u64)>) -> Sum {
    let mut sum = Sum::default();
    for (name, path, about) in names(at) {
        if about.is_dir() {
            let below = add_up(&path, &[parts, std::slice::from_ref(&name)].concat(), all, endings);
            sum.sizes.iter_mut().zip(below.sizes).for_each(|(sum, more)| *sum += more);
            sum.many += below.many;
        } else if about.is_file() {
            sum.sizes[kinds::of_folder(parts).unwrap_or_else(|| kinds::of_file(&name)) as usize] += about.len();
            sum.many += 1;
            let ending = endings.entry(kinds::ending(&name)).or_default();
            *ending = (ending.0 + 1, ending.1 + about.len());
            if about.len() >= scan::LISTED { sum.big.push((about.len(), name)) }
        }
    }
    sum.big.sort();
    all.insert(parts.to_vec(), sum.clone());
    sum
}

/// Everything a look at a drive says is so, and nothing that matters is missing from it.
fn check(drive: &scan::Drive, root: &Path) {
    let (mut all, mut endings) = (BTreeMap::new(), BTreeMap::new());
    let whole = add_up(root, &[], &mut all, &mut endings);
    assert_eq!((drive.folders[0].sizes, drive.folders[0].many), (whole.sizes, whole.many));
    let mut left = vec![0];
    while let Some(at) = left.pop() {
        left.extend(&drive.folders[at].inside);
        let parts = drive.parts(at);
        let sum = all.remove(&parts).unwrap_or_else(|| panic!("{parts:?} isn't there"));
        let mut big: Vec<(u64, String)> = drive.folders[at].files.iter().map(|file| (file.size, file.name.clone())).collect();
        assert!(big.is_sorted_by(|a, b| a.0 >= b.0), "the biggest first");
        big.sort();
        assert_eq!((drive.folders[at].sizes, drive.folders[at].many, big), (sum.sizes, sum.many, sum.big), "{parts:?}");
        assert!(drive.path(at).is_dir() && drive.find(&parts) == Some(at));
    }
    for (parts, sum) in all { assert!(sum.sizes.iter().sum::<u64>() < 8 << 20 && sum.big.is_empty(), "{parts:?} is missing") }
    let known: BTreeMap<String, (u64, u64)> = drive.endings.iter().filter(|(_, sum)| sum.many > 0).map(|(ending, sum)| (ending.clone(), (sum.many, sum.size))).collect();
    assert_eq!(known, endings);
}

#[test]
fn a_drive_is_what_is_on_it() {
    for seed in 1..=12 {
        let mut dice = Dice::new(seed, 0x9E37_79B9_7F4A_7C15);
        let made = Made::new(&format!("drive-{seed}"));
        fill(&made.0, &mut dice, 40 << (seed % 5));
        for helpers in [1, 6] { check(&scan::drive(&made.0, helpers, &Progress::default()).unwrap(), &made.0) }
        // Files that go one after the other, as they would by hand.
        let mut drive = scan::drive(&made.0, 3, &Progress::default()).unwrap();
        for _ in 0..12 {
            let with: Vec<usize> = (0..drive.folders.len()).filter(|&at| !drive.folders[at].files.is_empty()).collect();
            if with.is_empty() { break }
            let at = with[dice.below(with.len())];
            let name = drive.folders[at].files[dice.below(drive.folders[at].files.len())].name.clone();
            fs::remove_file(drive.path(at).join(&name)).unwrap();
            drive.take(at, Some(&name));
        }
        let (mut all, mut endings) = (BTreeMap::new(), BTreeMap::new());
        let whole = add_up(&made.0, &[], &mut all, &mut endings);
        assert_eq!((drive.folders[0].sizes, drive.folders[0].many), (whole.sizes, whole.many));
        // And a folder as a whole.
        if let Some(&at) = drive.folders[0].inside.first() {
            fs::remove_dir_all(drive.path(at)).unwrap();
            drive.take(at, None);
            let whole = add_up(&made.0, &[], &mut all, &mut endings);
            assert_eq!((drive.folders[0].sizes, drive.folders[0].many), (whole.sizes, whole.many));
        }
    }
}

/// Every name that Find should know, going down one after the other.
fn walk(at: &Path, all: &mut BTreeSet<PathBuf>) {
    let inside = names(at);
    let builds = inside.iter().any(|(name, ..)| name == "Cargo.toml");
    for (name, path, about) in inside {
        if about.file_type().is_symlink() || name.starts_with(['.', '$', '~']) { continue }
        if about.is_dir() && (["appdata", "node_modules", "steamapps"].contains(&name.to_lowercase().as_str()) || builds && name == "target") { continue }
        if about.is_dir() { walk(&path, all) }
        all.insert(path);
    }
}

#[test]
fn every_name_is_found_and_leads_back() {
    for seed in 1..=8 {
        let mut dice = Dice::new(seed, 0x5851_F42D_4C95_7F2D);
        let made = Made::new(&format!("find-{seed}"));
        fill(&made.0, &mut dice, 60 << (seed % 4));
        let mut wanted = BTreeSet::new();
        walk(&made.0, &mut wanted);
        let files = find::files(std::slice::from_ref(&made.0), 1_000_000, &AtomicBool::new(false));
        let known: Vec<PathBuf> = (0..files.len()).map(|at| files.path(at)).collect();
        assert_eq!(known.len(), wanted.len());
        assert_eq!(known.iter().cloned().collect::<BTreeSet<_>>(), wanted);
        // Whatever part of a name is typed, in whichever letters: something with that in its name comes up, and nothing without.
        // Also after they were packed for a while.
        let again = find::Packed::of(&files).open().unwrap();
        assert_eq!(format!("{again:?}"), format!("{files:?}"));
        let index = find::Index { things: vec![], files: again.into() };
        for path in known.iter().step_by(1 + known.len() / 40) {
            let name: Vec<char> = path.file_name().unwrap().to_string_lossy().chars().collect();
            let from = dice.below(name.len());
            let part: String = name[from..(from + 1 + dice.below(name.len() - from)).min(name.len())].iter().collect();
            for typed in [part.clone(), part.to_uppercase().chars().take(100).collect()] {
                let asked = find::fold(typed.trim());
                if asked.is_empty() || asked.split_whitespace().count() > 1 { continue }
                let (_, hits) = index.search(&typed, &[find::Part::Files], &HashMap::new(), 0, (3, 6));
                let fits = known.iter().filter(|path| find::fold(&path.file_name().unwrap().to_string_lossy()).contains(&asked)).count();
                assert!(hits.len() >= fits.min(6), "{typed:?}: {hits:?}");
                for hit in &hits { assert!(!find::marks(&hit.name, &typed).is_empty() || asked.chars().count() > 1, "{typed:?} in {hit:?}") }
            }
        }
    }
}

#[test]
fn any_number_of_names_can_be_packed() {
    let list: Vec<(String, u64)> = (0..90_000).map(|n| (format!("Folder {}/{}/Ünder {n} the Name.txt", n % 300, n % 7), n * 37_777 % 1_800_000_000)).collect();
    for many in [0, 1, 7, list.len()] {
        let list: Vec<(&str, u64)> = list[..many].iter().map(|(place, changed)| (&**place, *changed)).collect();
        let files = find::Files::of("C:\\Users\\sam", &list);
        let packed = find::Packed::of(&files);
        let again = packed.open().unwrap();
        assert!(again.len() >= many && format!("{again:?}") == format!("{files:?}"), "{many}");
        assert!(packed.takes() < 100 + many * 12, "{many} take {}", packed.takes());
    }
}

#[test]
fn what_can_go_can_be_packed() {
    let item = |n: u64| clean::Item { path: format!(r"C:\Temp\Folder {}\Ünder {n} the 日本.tmp", n % 300).into(), size: n * 37_777 << (n % 30), at: n * 7919, folder: n % 5 == 0, was: (n % 3 == 0).then(|| format!(r"D:\Old\{n}").into()) };
    let of = |many: u64, fresh: bool| clean::Pile { place: "C:\\Temp".into(), files: (0..many).map(item).collect(), rules: Rules::default(), fresh };
    for sizes in [vec![], vec![0], vec![1], vec![0, 3, 0], vec![60_000, 0, 700]] {
        let piles: Vec<clean::Pile> = sizes.iter().map(|many| of(*many, many % 2 == 1)).collect();
        let packed = clean::Packed::of(piles.iter()).unwrap();
        assert_eq!(packed.open().unwrap(), piles.iter().map(|pile| pile.files.clone()).collect::<Vec<_>>());
        assert!(packed.takes() < 100 + sizes.iter().sum::<u64>() as usize * 16, "{sizes:?} take {}", packed.takes());
    }
}

#[test]
fn doubles_are_the_same_and_one_always_stays() {
    for seed in 1..=10 {
        let mut dice = Dice::new(seed, 0xD605_BBB5_8C8A_BBC9);
        let made = Made::new(&format!("twins-{seed}"));
        // They only differ somewhere, not at their ends.
        let one = |size: usize, odd: usize| { let mut bytes = vec![7u8; size]; if odd > 0 { bytes[(size / 5 * odd).min(size - 1)] = 8 } bytes };
        let sizes = [1, 5000, (64 << 10) + 1, 200_000, (1 << 20) + 3];
        let mut files: Vec<(PathBuf, usize, usize, usize)> = vec![];
        for number in 0..60 {
            let path = made.0.join(format!("{number}.bin"));
            // Another name of the same file, or one of its own.
            if !files.is_empty() && dice.below(4) == 0 {
                let (of, size, odd, file) = files[dice.below(files.len())].clone();
                if fs::hard_link(&of, &path).is_ok() { files.push((path, size, odd, file)) }
                continue;
            }
            let (size, odd) = (sizes[dice.below(sizes.len())], dice.below(4));
            fs::write(&path, one(size, odd)).unwrap();
            files.push((path, size, if size == 1 { usize::from(odd > 0) } else { odd }, number));
        }
        // What's the same: by what's in it, and each file once.
        let mut wanted: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
        for (_, size, odd, file) in &files { wanted.entry((*size, *odd)).or_default().insert(*file); }
        wanted.retain(|_, files| files.len() > 1);
        let which: HashMap<PathBuf, (usize, usize, usize)> = files.iter().map(|(path, size, odd, file)| (path.clone(), (*size, *odd, *file))).collect();
        let progress = Progress::default();
        let groups = twins::worth(files.iter().map(|(path, size, ..)| (path.clone(), *size as u64)));
        let all: u64 = groups.iter().map(|(size, paths)| size * paths.len() as u64).sum();
        let found = twins::find(groups, 4, &progress).unwrap();
        assert_eq!(progress.bytes.into_inner(), all);
        let mut known: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
        for (size, paths) in &found {
            for path in paths {
                let (long, odd, file) = which[path];
                assert_eq!(long as u64, *size);
                assert!(known.entry((long, odd)).or_default().insert(file), "one file twice");
            }
            let first = which[&paths[0]];
            assert!(paths.iter().all(|path| (which[path].0, which[path].1) == (first.0, first.1)));
        }
        assert_eq!(known, wanted);
        // Whichever are picked, as long as the other one is asked about first.
        for (_, paths) in &found {
            let stays = twins::best(paths);
            assert!(!twins::extra(paths).contains(&stays));
            for path in paths.iter().filter(|path| **path != paths[stays]) {
                if dice.below(3) == 0 { fs::write(&paths[stays], b"changed").unwrap() }
                let same = fs::read(path).unwrap() == fs::read(&paths[stays]).unwrap();
                assert_eq!(twins::still_there(path, &paths[stays]), same);
                assert!(!twins::still_there(path, path));
            }
        }
    }
}

#[test]
fn only_what_was_agreed_to_and_did_not_change_goes() {
    let now = SystemTime::now();
    let rules = Rules::days(3, 90);
    let later = |days: u64| now + Duration::from_secs(days * 86_400);
    let touch = |path: &Path, at: SystemTime| fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    for seed in 1..=10 {
        let mut dice = Dice::new(seed, 0xA076_1D64_78BD_642F);
        let (made, others) = (Made::new(&format!("clean-{seed}")), Made::new(&format!("others-{seed}")));
        fill(&made.0, &mut dice, 150);
        fs::write(others.0.join("mine.txt"), "mine").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&others.0, made.0.join("way out")).unwrap();
        let every = |root: &Path| { let (mut all, mut left) = (BTreeMap::new(), vec![root.to_owned()]); while let Some(at) = left.pop() { for (_, path, about) in names(&at) { if about.is_dir() { left.push(path) } else if about.is_file() { all.insert(path, about.len()); } } } all };
        // Some were touched a day before it's looked at.
        for path in every(&made.0).keys() { if dice.below(3) == 0 { touch(path, later(9)) } }
        let seconds = |at: SystemTime| at.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let old: BTreeMap<PathBuf, u64> = every(&made.0).into_iter().filter(|(path, _)| seconds(later(10)) - seconds(fs::metadata(path).unwrap().modified().unwrap()) > 3 * 86_400).collect();
        let pile = clean::pile(&made.0, later(10), rules);
        assert_eq!(pile.files.iter().map(|item| (item.path.clone(), item.size)).collect::<BTreeMap<_, _>>(), old);
        assert_eq!(pile.total(), old.values().sum::<u64>());
        // And something happens to some of them before the yes.
        let mut stays = every(&made.0);
        for (path, size) in &old {
            match dice.below(8) {
                0 => { fs::File::options().write(true).open(path).unwrap().set_len(size + 1).unwrap(); touch(path, now); stays.insert(path.clone(), size + 1); }
                1 => touch(path, later(10)),
                2 => { fs::remove_file(path).unwrap(); stays.remove(path); }
                3 => { fs::remove_file(path).unwrap(); fs::create_dir(path).unwrap(); fs::write(path.join("new"), "new").unwrap(); stays.remove(path); stays.insert(path.join("new"), 3); }
                #[cfg(unix)]
                4 => { fs::remove_file(path).unwrap(); std::os::unix::fs::symlink(others.0.join("mine.txt"), path).unwrap(); stays.remove(path); }
                _ => { stays.remove(path); }
            }
        }
        let before: u64 = every(&made.0).values().sum();
        let freed = clean::clear(&pile, later(10));
        let left = every(&made.0);
        assert_eq!(left, stays);
        assert_eq!(freed, before - left.values().sum::<u64>());
        assert_eq!(fs::read(others.0.join("mine.txt")).unwrap(), b"mine");
    }
}

/// A piece of text that was cut off, or has something odd in it.
fn spoil(text: &str, dice: &mut Dice) -> String {
    let mut letters: Vec<char> = text.chars().collect();
    for _ in 0..dice.below(4) {
        let at = dice.below(letters.len() + 1);
        match dice.below(5) {
            0 => letters.truncate(at),
            1 => { let end = (at + dice.below(9)).min(letters.len()); letters.drain(at..end); }
            2 => letters.insert(at, dice.one(&["\"", "{", "}", "\\", "\0", "İ", "𝔘", ".", "-", " ", "%", ",", "9", "/"]).chars().next().unwrap()),
            3 => { let end = (at + dice.below(40)).min(letters.len()); let again = letters[at..end].to_vec(); letters.splice(at..at, again); }
            _ => if at < letters.len() { let with = dice.below(letters.len()); letters.swap(at, with) },
        }
    }
    letters.into_iter().collect()
}

#[test]
fn nonsense_is_taken_for_nothing() {
    use tidy::{apps, prefs::Prefs, sift::{self, Wish}, startup, steam, vdf};
    let made = Made::new("nonsense");
    let library = made.0.join("steamapps");
    fs::create_dir_all(library.join("common/Orbiter")).unwrap();
    fs::create_dir_all(library.join("common/Old")).unwrap();
    let list = "\"AppState\"\n{\n\t\"appid\"\t\t\"42\"\n\t\"name\"\t\t\"Orbiter \\\"Two\\\"\"\n\t\"installdir\"\t\t\"Orbiter\"\n\t\"LastPlayed\"\t\t\"1798300012\"\n}\n";
    let folders = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"42\"\t\t\"99\"\n\t\t}\n\t}\n}\n";
    let manifest = r#"<Applications><Application Id="App" Executable="a.exe"><Extension TaskId="Start"/></Application></Applications>"#;
    let (settings, lines) = (serde_json::to_string(&Prefs::default()).unwrap(), [r#""C:\My Apps\chat.exe" /x "a b""#, r"C:\My Apps\chat.exe,-101", r#""C:\Chat\Update.exe" --processStart "Chat.exe""#, r"MsiExec.exe /X{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}", "7-Zip 24.08 (x64)", "holiday .mkv >2gb older 1 year -old after 2020", "Straße İ ŉ over 5,5 tb"]);
    let mut dice = Dice::new(7, 0x9E37_79B9_7F4A_7C15);
    for _ in 0..400 {
        fs::write(library.join("appmanifest_42.acf"), spoil(list, &mut dice)).unwrap();
        let games = steam::games(&made.0);
        // With a list that can't be read nothing is left over, and with one that can only what's surely no game's.
        let left = steam::leftovers(&made.0);
        assert!(!games.is_empty() || left.is_empty());
        assert!(left.iter().all(|path| games.iter().all(|game| !steam::same(path, &game.folder))));
        fs::write(library.join("libraryfolders.vdf"), spoil(folders, &mut dice)).unwrap();
        assert_eq!(steam::libraries(&made.0)[0], made.0);
        let odd = spoil(list, &mut dice);
        if let Some(pairs) = vdf::read(&odd) { let _ = vdf::value(&odd, &pairs, &["AppState", "name"]); let _ = vdf::set(&odd, &["AppState", "name"], "x\"\\"); }
        let odd = spoil(manifest, &mut dice);
        let _ = (find::store_apps(&odd), startup::store_app(&odd, "Start"));
        let file = made.0.join("settings.json");
        fs::write(&file, spoil(&settings, &mut dice)).unwrap();
        let prefs = Prefs::load(&file);
        let _ = (prefs.rules(), prefs.finds(), prefs.watches());
        for line in lines {
            let line = spoil(line, &mut dice);
            let _ = (apps::split(&line, |_| false), apps::icon_file(&line), apps::plain(&line), apps::is_guid(&line), startup::program(&line), startup::started_by(&line), startup::name(Some(&line), &line), startup::family(&line));
            let _ = (Wish::of(&line, 1_798_300_012), find::marks(&line, "a o"), find::marks("a name", &line), kinds::ending(&line), sift::unchanged(&[(line.clone().into(), 0, 0)]));
            let raw = apps::Raw { name: line.clone(), maker: line.clone(), home: line.clone(), icon: line.clone(), command: line.clone(), ..Default::default() };
            let app = apps::app(apps::Place::Mine, &line, &raw);
            assert_eq!(apps::home(&raw, &[], &apps::Places::default()).filter(|home| home.parent().is_none()), None);
            if let Some(app) = app { assert!(apps::Trace::of(&app, &[], &apps::Places::default()).left(&[], &apps::Places::default()).is_empty()) }
        }
        let bytes: Vec<u8> = (0..dice.below(200)).map(|at| if at == 0 { 0x4C } else { dice.next() as u8 & [0, 1, 3, 255][at % 4] }).collect();
        let _ = apps::target(&bytes);
    }
}

#[test]
fn what_stays_is_known_while_other_things_come_and_go() {
    let made = Made::new("moving");
    // Far down, and as many folders beside each other as others are being moved around in.
    let deep = (0..200).fold(made.0.join("deep"), |at, _| at.join("d"));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("bottom.bin"), vec![7; scan::LISTED as usize]).unwrap();
    for folder in 0..60 { for file in 0..10 { let at = made.0.join(format!("stays/{folder}")); fs::create_dir_all(&at).unwrap(); fs::write(at.join(format!("{file}.txt")), [7; 100]).unwrap(); } }
    fs::create_dir_all(made.0.join("moves")).unwrap();
    let done = AtomicBool::new(false);
    struct End<'a>(&'a AtomicBool);
    impl Drop for End<'_> { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::Relaxed) } }
    std::thread::scope(|scope| {
        let _end = End(&done);
        scope.spawn(|| {
            let mut dice = Dice::new(3, 0x9E37_79B9_7F4A_7C15);
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let at = |number: usize| made.0.join(format!("moves/{number}"));
                let (one, two) = (at(dice.below(20)), at(dice.below(20)));
                match dice.below(3) { 0 => { let _ = fs::create_dir_all(one.join("a/b")); let _ = fs::write(one.join("a/b/x.bin"), [7; 10]); } 1 => { let _ = fs::rename(one, two); } _ => { let _ = fs::remove_dir_all(one); } }
            }
        });
        for _ in 0..15 {
            let drive = scan::drive(&made.0, 4, &Progress::default()).unwrap();
            let sum = drive.folders[0].total() - scan::LISTED - 60_000;
            assert!(sum % 10 == 0 && drive.folders[0].many >= 601 && sum / 10 <= drive.folders[0].many - 601, "{sum} of {}", drive.folders[0].many);
            let bottom = (0..drive.folders.len()).find(|&at| !drive.folders[at].files.is_empty()).unwrap();
            assert_eq!(drive.path(bottom), deep);
            let files = find::files(std::slice::from_ref(&made.0), 100_000, &AtomicBool::new(false));
            assert_eq!((0..files.len()).filter(|&at| { let path = files.path(at); path.starts_with(made.0.join("stays")) || path.starts_with(&deep) }).count(), 661 + 2);
        }
    });
}
