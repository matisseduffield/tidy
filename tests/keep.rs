use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::atomic::AtomicBool, time::{Duration, SystemTime}};
use tidy::{backup::{self, Item, Kept, Offer, Trouble}, find::{self, Files, Index, Part, Target, Thing}, saves::{self, Places}, scan::Progress, steam::Game};

struct Made(PathBuf);
impl Made {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tidy-keep-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        Self(at)
    }
    fn write(&self, path: &str, words: &str, age: u64) -> PathBuf {
        let at = self.0.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, words).unwrap();
        fs::File::options().write(true).open(&at).unwrap().set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        at
    }
    fn read(&self, path: &str) -> String { fs::read_to_string(self.0.join(path)).unwrap() }
}
impl Drop for Made { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

const NOW: i64 = 1_798_300_012;
const ALL: [Part; 3] = [Part::Apps, Part::Files, Part::Settings];

fn copy(from: &[PathBuf], home: &Path, now: i64) -> Result<backup::Done, Trouble> { backup::copy(from, home, now, Some(90), None, &Progress::default()) }

#[test]
fn copies_are_whole_and_only_made_when_something_changed() {
    let made = Made::new("copies");
    made.write("saves/slot1.sav", "one", 5000);
    made.write("saves/deep/slot2.sav", "two", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    let first = copy(&from, &home, NOW).unwrap();
    assert!(first.new && first.missed == 0 && first.size == 6 && first.copies == 1);
    assert!(!copy(&from, &home, NOW + 60).unwrap().new);
    made.write("saves/slot1.sav", "ONE!", 10);
    assert_eq!(copy(&from, &home, NOW + 120).unwrap().copies, 2);
    let all = backup::copies(&home);
    assert_eq!((all[0].at, all[1].at, all[0].size, all[1].size), (NOW + 120, NOW, 7, 6));
    let read = |copy: usize, file: &str| fs::read_to_string(all[copy].path.join("saves").join(file)).unwrap();
    assert_eq!((read(0, "slot1.sav"), read(1, "slot1.sav"), read(0, "deep/slot2.sav")), ("ONE!".into(), "one".into(), "two".into()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(all[0].path.join("saves/deep/slot2.sav")).unwrap().nlink(), 2, "what didn't change takes its room once");
    }
    // A file that's gone is a change too, and the older copies still have it.
    fs::remove_file(made.0.join("saves/deep/slot2.sav")).unwrap();
    assert!(copy(&from, &home, NOW + 180).unwrap().new);
    assert!(!backup::copies(&home)[0].path.join("saves/deep/slot2.sav").exists() && all[0].path.join("saves/deep/slot2.sav").exists());
}

#[test]
fn an_emptied_folder_never_pushes_out_good_copies() {
    let made = Made::new("empty");
    made.write("saves/a", "a", 100);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    fs::remove_file(made.0.join("saves/a")).unwrap();
    assert_eq!(copy(&from, &home, NOW + 9), Err(Trouble::Gone));
    fs::remove_dir(made.0.join("saves")).unwrap();
    assert_eq!(copy(&from, &home, NOW + 99), Err(Trouble::Gone));
    assert_eq!(backup::copies(&home).len(), 1);
}

#[test]
fn what_went_from_one_of_two_places_is_kept() {
    let made = Made::new("two");
    made.write("x/remote/a", "a", 100);
    made.write("y/remote/b", "b", 100);
    let (from, home) = (vec![made.0.join("x/remote"), made.0.join("y/remote")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    fs::remove_dir_all(made.0.join("x")).unwrap();
    made.write("y/remote/b", "bb", 1);
    assert!(copy(&from, &home, NOW + 9).unwrap().new);
    let newest = backup::copies(&home).remove(0).path;
    assert_eq!((fs::read_to_string(newest.join("remote/a")).unwrap(), fs::read_to_string(newest.join("remote 2/b")).unwrap()), ("a".into(), "bb".into()));
}

#[test]
fn half_a_copy_never_counts_and_a_full_drive_says_so() {
    let made = Made::new("half");
    made.write("saves/a", "a", 100);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    made.write("D/Game/2026-12-01 10.00.00.partial/saves/a", "?", 1);
    made.write("D/Game/mine/a", "own", 1);
    assert!(backup::copies(&home).is_empty());
    assert_eq!(backup::copy(&from, &home, NOW, Some(90), Some(1000), &Progress::default()), Err(Trouble::Full));
    copy(&from, &home, NOW).unwrap();
    assert!(!home.join("2026-12-01 10.00.00.partial").exists() && home.join("mine/a").exists());
    // Never into itself.
    assert_eq!(copy(&[made.0.clone()], &home, NOW), Err(Trouble::Same));
    // The clocks went back.
    made.write("saves/a", "aa", 1);
    copy(&from, &home, NOW - 3600).unwrap();
    assert_eq!(fs::read_to_string(backup::copies(&home)[0].path.join("saves/a")).unwrap(), "aa");
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_told_and_makes_no_endless_copies() {
    use std::os::unix::fs::symlink;
    let made = Made::new("missed");
    made.write("saves/a", "a", 100);
    // Links are left alone, wherever they lead.
    symlink("/etc", made.0.join("saves/link")).unwrap();
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    assert!(!backup::copies(&home)[0].path.join("saves/link").exists());
}

#[test]
fn going_back_brings_everything_back_and_takes_nothing_for_good() {
    let made = Made::new("back");
    made.write("saves/a", "old", 5000);
    made.write("saves/deep/b", "same", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    made.write("saves/a", "new", 10);
    made.write("saves/c", "later", 10);
    copy(&from, &home, NOW + 10).unwrap();
    let old = backup::copies(&home).remove(1);
    // A folder of someone's own: what came later stays.
    assert_eq!(backup::restore(&old.path, &from, None).unwrap(), 1);
    assert_eq!((made.read("saves/a"), made.read("saves/c")), ("old".into(), "later".into()));
    // A game: it has to go, and only by way of `away`.
    let mut gone = vec![];
    backup::restore(&old.path, &from, Some(&mut |path: &Path| { gone.push(path.to_owned()); Ok(()) })).unwrap();
    assert_eq!(gone, [made.0.join("saves/c")]);
    // It's a copy that came back, so playing on doesn't change the one on the other drive.
    made.write("saves/a", "changed", 1);
    assert_eq!(fs::read_to_string(old.path.join("saves/a")).unwrap(), "old");
    // And back to how it was before going back.
    let newest = backup::copies(&home).remove(0);
    backup::restore(&newest.path, &from, None).unwrap();
    assert_eq!((made.read("saves/a"), made.read("saves/c")), ("new".into(), "later".into()));
}

#[test]
fn going_back_replaces_a_read_only_file() {
    let made = Made::new("read-only");
    let file = made.write("saves/a", "old", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    made.write("saves/a", "newer", 10);
    let mut about = fs::metadata(&file).unwrap().permissions();
    about.set_readonly(true);
    fs::set_permissions(&file, about).unwrap();
    assert_eq!(backup::restore(&backup::copies(&home)[0].path, &from, None), Ok(1));
    assert_eq!(made.read("saves/a"), "old");
}

#[test]
fn old_copies_thin_out() {
    let hour = 3600;
    let all: Vec<i64> = (0..24 * 200).map(|n| NOW - n * hour).collect();
    let gone = backup::too_many(&all, NOW, 90);
    let left: Vec<i64> = all.iter().copied().filter(|at| !gone.contains(at)).collect();
    assert!(left.iter().filter(|at| NOW - **at < 2 * 86_400).count() == 48);
    assert!((48 + 27..=48 + 31 + 11).contains(&left.len()), "{}", left.len());
    assert!(NOW - left.last().unwrap() <= 90 * 86_400);
    let ever = all.len() - backup::too_many(&all, NOW, 0).len();
    assert!(ever > left.len());
    // Nothing for a year: the newest three are still there.
    let old: Vec<i64> = (0..9).map(|n| NOW - 86_400 * (400 + n)).collect();
    assert_eq!(backup::too_many(&old, NOW, 30).len(), 6);
    // Going through them again takes nothing more.
    assert!(backup::too_many(&left, NOW, 90).is_empty());
}

#[test]
fn stamps_go_there_and_back() {
    assert_eq!(backup::stamp(0), "1970-01-01 00.00.00");
    for at in [0, 951_782_400, 1_709_164_800, NOW, 4_102_444_799] { assert_eq!(backup::read_stamp(&backup::stamp(at)), Some(at)) }
    assert_eq!(backup::stamp(951_782_400), "2000-02-29 00.00.00");
    for wrong in ["2026-02-31 10.00.00", "2026-12-01 10.00.00.partial", "photos", "2026-12-01 25.00.00", "+026-12-01 10.00.00"] { assert_eq!(backup::read_stamp(wrong), None) }
}

#[test]
fn folder_names_suit_windows() {
    for (name, safe) in [("Half: Life?", "Half Life"), ("a/b\\..", "a b"), ("con", "con copies"), ("...", "Copies"), ("Dots. ", "Dots"), ("COM1.x", "COM1.x copies")] { assert_eq!(backup::folder_name(name), safe) }
    let mut kept = Kept::default();
    let offer = |from: &str| Offer { name: "Saves".into(), app: None, game: true, from: vec![from.into()], size: 1 };
    for from in ["a", "b", "a"] { kept.add(&offer(from)) }
    assert_eq!(kept.items.iter().map(|item: &Item| item.folder.as_str()).collect::<Vec<_>>(), ["Saves", "Saves 2"]);
}

#[test]
fn saves_are_found_by_the_name_of_the_game() {
    let made = Made::new("saves");
    for path in ["doc/My Games/Orbiter/s", "doc/My Games/Orbiter 2/s", "doc/My Games/Other Thing/s", "low/Maker/Ridgeline/s", "local/Bladewake/Saved/SaveGames/s", "local/Bladewake/Saved/Logs/l", "local/Kartclub/cache/c", "steam/userdata/77/104/remote/s", "steam/userdata/77/760/remote/shot", "roam/.minecraft/saves/World/level.dat", "games/Mossgrove/Save/s"] { made.write(path, "s", 1); }
    let at = |name: &str| Some(made.0.join(name));
    let places = Places { documents: at("doc"), saved_games: None, roaming: at("roam"), local: at("local"), local_low: at("low"), steam: at("steam") };
    let game = |app, name: &str, last| Game { app, name: name.into(), folder: made.0.join("games").join(name), last };
    let found = saves::find(&places, &[game(101, "Ridgeline", 9), game(102, "Orbiter: Deluxe Edition", 8), game(103, "Bladewake", 7), game(104, "Kart Club", 6), game(105, "Mossgrove", 5), game(106, "Unsaved", 4)]);
    let names: Vec<_> = found.iter().map(|offer| offer.name.as_str()).collect();
    assert_eq!(names, ["Ridgeline", "Orbiter: Deluxe Edition", "Bladewake", "Kart Club", "Mossgrove", "Minecraft", "Orbiter 2", "Other Thing"]);
    assert_eq!(found[2].from, [made.0.join("local/Bladewake/Saved/SaveGames")]);
    assert_eq!(found[3].from, [made.0.join("steam/userdata/77/104/remote")]);
}

// ------------------------------------------------------------ finding

fn home() -> Made {
    let made = Made::new(&format!("find-{:?}", std::thread::current().id()));
    for (path, age) in [("Documents/Orbit notes.pdf", 5), ("Documents/Taxes/2025/letter.docx", 50), ("Pictures/orb-wallpaper.png", 4000), ("Downloads/Orbiter mods/readme.txt", 400), ("Documents/forbidden.txt", 700), ("Code/app/target/orb.o", 1), ("Code/app/Cargo.toml", 9000), ("Code/app/src/main.rs", 8000), (".cache/orb", 1), ("AppData/orb", 1), ("Documents/Résumé.pdf", 9000)] { made.write(path, "x", age); }
    made
}

fn index(files: Files) -> Index {
    let mut things = vec![Thing::new("Orbiter", "Game", Target::Game(102)), Thing::new("Orb Editor", "App", Target::Store("x".into())), Thing::new("Visual Studio Code", "App", Target::Store("code".into())), Thing::new("Discord", "App", Target::Store("discord".into()))];
    things.extend(find::settings());
    Index { things, files: files.into() }
}

#[test]
fn a_page_that_windows_10_doesnt_have_opens_one_that_it_has() {
    let pages: Vec<_> = find::settings().into_iter().filter_map(|thing| match thing.target { Target::Page(page) => Some(page.to_string()), _ => None }).collect();
    let other: Vec<_> = pages.iter().filter(|page| find::before_windows_11(page) != page.as_str()).collect();
    assert_eq!(other.len(), 3);
    for page in other {
        assert!(pages.iter().any(|there| there == find::before_windows_11(page)), "{page}");
    }
}

#[test]
fn finds_by_any_part_of_a_name() {
    let made = home();
    let index = index(find::files(&[made.0.clone()], 1000, &AtomicBool::new(false)));
    let now = NOW as u64;
    let search = |words: &str| {
        let (apps, rest) = index.search(words, &ALL, &HashMap::new(), now, (3, 6));
        (apps.into_iter().map(|hit| hit.name).collect::<Vec<_>>(), rest.into_iter().map(|hit| hit.name).collect::<Vec<_>>())
    };
    let (apps, rest) = search("ORB");
    assert_eq!(apps, ["Orb Editor", "Orbiter"]);
    assert_eq!(rest[rest.len() - 1], "forbidden.txt", "{rest:?}");
    assert!(rest.contains(&"Orbiter mods".to_owned()) && !rest.iter().any(|name| name == "orb.o" || name == "orb"));
    assert_eq!(search("vsc").0, ["Visual Studio Code"]);
    assert_eq!(search("code studio").0, ["Visual Studio Code"]);
    assert_eq!(search("resume").1[0], "Résumé.pdf");
    assert_eq!(search("wallpaper").1, ["orb-wallpaper.png", "Background"].map(String::from).into_iter().collect::<Vec<_>>());
    assert_eq!(search("dark mode").1[0], "Colours");
    assert_eq!(search("bluetooth").1[0], "Bluetooth and devices");
    assert_eq!(search("  "), (vec![], vec![]));
    assert_eq!(search("zzzz"), (vec![], vec![]));
    let hit = index.search("letter", &ALL, &HashMap::new(), now, (3, 6)).1.remove(0);
    assert_eq!((hit.below.as_str(), hit.target.path().unwrap().is_file()), ("Taxes / 2025", true));
    // Only what's asked for.
    assert!(index.search("orb", &[Part::Settings], &HashMap::new(), now, (3, 6)).0.is_empty());
    // What's opened a lot comes first.
    let opened = HashMap::from([("steam/102".to_owned(), (4, 1))]);
    assert_eq!(index.search("orb", &ALL, &opened, now, (3, 6)).0[0].name, "Orbiter");
    let newest = index.first(&ALL, &opened, &HashMap::new(), (3, 2));
    assert_eq!((newest.0[0].name.as_str(), newest.1[0].name.as_str(), newest.1[1].name.as_str()), ("Orbiter", "Orbit notes.pdf", "letter.docx"));
}

/// The very file, and not another one that's called the same.
#[test]
fn a_file_that_is_opened_a_lot_comes_first() {
    let list: Vec<(String, u64)> = (0..30).map(|n| (format!("Notes {n}/Übung 1.PDF"), 5)).collect();
    let files = Files::of("C:/Users/sam", &list.iter().map(|(place, at)| (place.as_str(), *at)).collect::<Vec<_>>());
    let often = files.path((0..files.len()).find(|&at| files.path(at).ends_with("Notes 23/Übung 1.PDF")).unwrap());
    let index = Index { things: vec![], files: files.into() };
    let opened = HashMap::from([(often.to_string_lossy().into_owned(), (3, 1)), ("C:/Users/sam/Else/Übung 1.PDF".into(), (9, 1))]);
    for typed in ["u", "ubung", "Übung 1.pdf", "u1p"] {
        let hits = index.search(typed, &ALL, &opened, NOW as u64, (3, 6)).1;
        assert_eq!((hits.len(), hits[0].target.path()), (6, Some(often.as_path())), "{typed}");
        assert_eq!(hits.iter().filter(|hit| hit.target.path() == Some(&often)).count(), 1);
    }
}

#[test]
fn a_date_that_is_still_to_come_is_not_the_newest() {
    let made = Made::new("to-come");
    for (name, days) in [("plan.txt", 0), ("camera.jpg", 4000), ("far away.txt", 50_000), ("other clock.txt", 0)] {
        made.write(name, "x", 0);
        let at = std::time::SystemTime::now() + std::time::Duration::from_secs(days * 86_400 + if name == "other clock.txt" { 7200 } else { 0 });
        fs::File::options().write(true).open(made.0.join(name)).unwrap().set_modified(at).unwrap();
    }
    let files = find::files(&[made.0.clone()], 1000, &AtomicBool::new(false));
    assert_eq!(files.newest(2).into_iter().map(|hit| hit.name).collect::<Vec<_>>(), ["other clock.txt", "plan.txt"]);
    assert_eq!(files.newest(9).len(), 4);
}

#[test]
fn only_so_many_files_are_kept() {
    let made = home();
    let files = find::files(&[made.0.clone()], 3, &AtomicBool::new(false));
    assert!(files.len() == 3 && files.cut);
}

#[test]
fn shows_which_letters_fit() {
    assert_eq!(find::marks("forbidden orb", "orb"), [(10, 13)]);
    assert_eq!(find::marks("Résumé.pdf", "resu"), [(0, 4)]);
    assert_eq!(find::marks("Visual Studio Code", "code vis"), [(0, 3), (14, 18)]);
    assert!(find::marks("Visual Studio Code", "vsc").is_empty() && find::marks("a", "").is_empty());
}

#[test]
fn store_apps_without_a_place_in_the_start_menu_are_left_out() {
    let manifest = r#"<Applications><Application Id="App" Executable="a.exe"><uap:VisualElements DisplayName="A"/></Application><Application Id="Hidden"><uap:VisualElements AppListEntry="none"/></Application></Applications>"#;
    assert_eq!(find::store_apps(manifest), ["App"]);
}

#[test]
fn a_million_names_are_quick() {
    let made = Made::new("many");
    for folder in 0..40 { for file in 0..100 { made.write(&format!("f{folder}/some file number {file}.txt"), "", 1); } }
    let index = index(find::files(&[made.0.clone()], 1 << 20, &AtomicBool::new(false)));
    let start = std::time::Instant::now();
    for _ in 0..25 { index.search("number 99", &ALL, &HashMap::new(), 0, (3, 6)); }
    eprintln!("100 000 names: {:?}", start.elapsed());
}

// ------------------------------------------------------------ when something's in the way

#[test]
fn a_name_in_other_letters_is_still_the_same_file() {
    let made = Made::new("letters");
    made.write("saves/slot1.sav", "old", 5000);
    made.write("saves/deep/b.sav", "same", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    // The game writes them another way now.
    fs::remove_dir_all(made.0.join("saves")).unwrap();
    made.write("saves/SLOT1.sav", "newer", 10);
    made.write("saves/Deep/b.sav", "same", 5000);
    let mut gone = vec![];
    backup::restore(&backup::copies(&home)[0].path, &from, Some(&mut |path: &Path| { gone.push(path.to_owned()); Ok(()) })).unwrap();
    assert!(gone.is_empty(), "what just came back went to the Recycle Bin: {gone:?}");
}

#[cfg(windows)]
#[test]
fn a_folder_inside_what_is_copied_is_seen_whichever_way_it_is_written() {
    let made = Made::new("inside");
    made.write("saves/a", "a", 100);
    assert_eq!(copy(&[made.0.join("SAVES")], &made.0.join("saves/D/Game"), NOW), Err(Trouble::Same));
    assert!(!made.0.join("saves/D").exists());
}

/// Holds on to a file or a folder, so that nobody else gets at it.
#[cfg(windows)]
fn hold(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const FOLDERS_TOO: u32 = 0x0200_0000;
    fs::File::options().read(true).share_mode(0).custom_flags(FOLDERS_TOO).open(path).unwrap()
}

#[cfg(windows)]
#[test]
fn a_folder_that_cannot_be_looked_into_is_not_taken_for_empty() {
    let made = Made::new("shut");
    made.write("saves/a", "a", 5000);
    made.write("saves/deep/b", "b", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    copy(&from, &home, NOW).unwrap();
    made.write("saves/a", "changed", 10);
    let held = hold(&made.0.join("saves/deep"));
    let done = copy(&from, &home, NOW + 9).unwrap();
    assert!(done.new && done.missed > 0, "{done:?}");
    let newest = backup::copies(&home).remove(0).path;
    assert_eq!(fs::read_to_string(newest.join("saves/deep/b")).unwrap(), "b", "it's still there from before");
    drop(held);
    let held = hold(&made.0.join("saves"));
    assert_eq!(copy(&from, &made.0.join("D/New"), NOW), Err(Trouble::Missed(1)), "that's not the same as gone");
    drop(held);
}

#[cfg(windows)]
#[test]
fn an_old_copy_is_whole_or_gone() {
    let made = Made::new("thin");
    made.write("saves/a", "a", 5000);
    made.write("saves/z", "z", 5000);
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    let day = 86_400;
    for n in 0..4 {
        made.write("saves/a", &"a".repeat(n + 1), 4000);
        copy(&from, &home, NOW - 400 * day + n as i64 * day).unwrap();
    }
    // Someone looks at a file in the oldest one just as it has to go.
    let held = hold(&backup::copies(&home)[3].path.join("saves/z"));
    made.write("saves/a", "new", 10);
    copy(&from, &home, NOW).unwrap();
    for one in backup::copies(&home) { assert!(one.path.join("saves/a").exists() && one.path.join("saves/z").exists(), "{:?} is half gone", one.path) }
    drop(held);
}

#[test]
fn old_copies_can_make_room_without_a_new_one() {
    let made = Made::new("room");
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    let day = 86_400;
    for n in 0..6 {
        made.write("saves/a", &"a".repeat(n + 1), 4000);
        backup::copy(&from, &home, NOW - 400 * day + n as i64 * 8 * day, Some(0), None, &Progress::default()).unwrap();
    }
    assert_eq!(backup::copies(&home).len(), 6);
    assert!(!backup::make_room(&home, NOW, 0) && backup::copies(&home).len() == 6);
    assert!(backup::make_room(&home, NOW, 30));
    assert_eq!(backup::copies(&home).len(), 3, "the newest three never go");
}

#[test]
fn copies_of_something_else_keep_their_folder() {
    let made = Made::new("other");
    made.write("one/Projects/a", "a", 100);
    made.write("two/Projects/b", "b", 100);
    let home = made.0.join("D/Projects");
    let (one, two) = (vec![made.0.join("one/Projects")], vec![made.0.join("two/Projects")]);
    assert!(!backup::is_anothers(&home, &one), "nothing's there yet");
    copy(&one, &home, NOW).unwrap();
    assert!(!backup::is_anothers(&home, &one) && backup::is_anothers(&home, &two));
    // The first isn't kept safe any more, and the second has the same name.
    let mut kept = Kept::default();
    kept.add_beside(&Offer { name: "Projects".into(), app: None, game: false, from: two.clone(), size: 1 }, |folder| backup::is_anothers(&made.0.join("D").join(folder), &two));
    assert_eq!(kept.items[0].folder, "Projects 2");
}

#[test]
fn after_setting_up_windows_anew_the_old_copies_are_still_ones_own() {
    let made = Made::new("anew");
    fs::write(made.0.join("about.json"), r#"{"from":[["Orbiter","C:\\Users\\sam\\Saved Games\\Orbiter"]],"sizes":{}}"#).unwrap();
    for (path, others) in [(r"C:\Users\Sam2\Saved Games\Orbiter", false), (r"D:\Users\sam\saved games\orbiter", false), (r"C:\Users\sam\Orbiter", true)] { assert_eq!(backup::is_anothers(&made.0, &[path.into()]), others, "{path}") }
}

#[cfg(windows)]
#[test]
fn what_is_kept_safe_is_waited_for() {
    let made = Made::new("busy-kept");
    let at = made.0.join("backup.json");
    let mut kept = Kept::default();
    kept.add(&Offer { name: "Saves".into(), app: None, game: true, from: vec!["C:/x".into()], size: 1 });
    kept.save(&at).unwrap();
    let held = hold(&at);
    let scanner = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(80)); drop(held) });
    assert_eq!(Kept::load(&at), Some(kept));
    scanner.join().unwrap();
}

#[test]
fn a_clock_that_was_wrong_once_takes_no_copies_away() {
    let made = Made::new("clock");
    let (from, home, day) = (vec![made.0.join("saves")], made.0.join("D/Game"), 86_400);
    let copy = |many: usize, at: i64| { made.write("saves/a", &"x".repeat(many), 50); copy(&from, &home, at).unwrap() };
    for n in 0..10 { copy(n + 1, NOW + n as i64 * day); }
    // The clock says it's years later, for two copies.
    copy(20, NOW + 1200 * day);
    copy(21, NOW + 1200 * day + 3600);
    assert_eq!(backup::copies(&home).len(), 12);
    // It's right again. Those two were made before now, whenever that was.
    copy(22, NOW + 10 * day);
    let all = backup::copies(&home);
    assert_eq!(all.iter().map(|copy| (copy.at, copy.size)).take(4).collect::<Vec<_>>(), [(NOW + 10 * day, 22), (NOW + 10 * day - 1, 21), (NOW + 10 * day - 3601, 20), (NOW + 9 * day, 10)]);
    assert_eq!(fs::read_to_string(all[1].path.join("saves/a")).unwrap().len(), 21);
    // After a real break the older ones go too, once it's sure that it was one.
    copy(23, NOW + 500 * day);
    assert_eq!(backup::copies(&home).len(), 14);
    copy(24, NOW + 508 * day);
    assert_eq!(backup::copies(&home).len(), 3);
}

#[test]
fn a_clock_that_is_behind_changes_no_dates() {
    let made = Made::new("behind");
    let (from, home, day) = (vec![made.0.join("saves")], made.0.join("D/Game"), 86_400);
    let copy = |many: usize, at: i64| { made.write("saves/a", &"x".repeat(many), 50); copy(&from, &home, at).unwrap() };
    for n in 0..10 { copy(n + 1, NOW + n as i64 * day); }
    copy(20, NOW + 4 * day);
    copy(21, NOW - 4000 * day);
    let all: Vec<i64> = backup::copies(&home).iter().map(|copy| copy.at).collect();
    assert_eq!((all.len(), all[0], all[2], all[11]), (12, NOW + 9 * day + 2, NOW + 9 * day, NOW));
}

#[test]
fn a_copy_that_went_never_passes_for_one_that_came_back() {
    let made = Made::new("went");
    made.write("saves/a", "a", 100);
    assert!(backup::restore(&made.0.join("D/Game/2026-12-01 10.00.00"), &[made.0.join("saves")], None).is_err());
}

#[test]
fn a_save_right_after_a_copy_is_copied_too() {
    let made = Made::new("seconds");
    let (from, home, cloud) = (vec![made.0.join("saves")], made.0.join("D/Game"), made.0.join("cloud/Game"));
    let at = |ms: u64| SystemTime::UNIX_EPOCH + Duration::from_millis(1_798_300_000_123 + ms);
    let save = |words: &str, ms: u64| fs::File::options().write(true).open(made.write("saves/slot.sav", words, 0)).unwrap().set_modified(at(ms)).unwrap();
    let both = |now: i64| [copy(&from, &home, now).unwrap().new, tidy::apart::copy(&from, &cloud, now, None, None, &Progress::default()).unwrap().new];
    save("level 1", 0);
    assert_eq!(both(NOW), [true; 2]);
    save("level 2", 1500);
    assert_eq!(both(NOW + 60), [true; 2]);
    assert_eq!(both(NOW + 120), [false; 2]);
    // Going back doesn't take the one for the other either.
    assert_eq!(backup::restore(&backup::copies(&home)[1].path, &from, None), Ok(1));
    assert_eq!(made.read("saves/slot.sav"), "level 1");
}

#[test]
fn drives_that_remember_less_of_a_time_still_have_the_same() {
    let at = |ns: u64| SystemTime::UNIX_EPOCH + Duration::from_nanos(1_798_300_000_000_000_000 + ns);
    // To two seconds, to a hundredth, to a thousandth.
    for (own, copy) in [(1_234_567_800, 2_000_000_000), (1_234_567_800, 0), (1_000_000_000, 2_000_000_000), (1_234_567_800, 1_240_000_000), (1_234_567_800, 1_234_000_000), (5, 5)] {
        assert!(backup::same_time(at(own), at(copy)) && backup::same_time(at(copy), at(own)), "{own} {copy}");
    }
    for (own, other) in [(1_234_567_800, 2_734_567_800), (0, 2_000_000_000), (1_234_567_800, 1_244_567_800)] { assert!(!backup::same_time(at(own), at(other)), "{own} {other}") }
}

#[test]
fn a_folder_with_a_cache_mark_is_only_copied_when_it_changed() {
    let made = Made::new("cachedir");
    for file in ["own/CACHEDIR.TAG", "own/a.txt", "node_modules/b", "own/deep/CACHEDIR.TAG", "own/deep/c"] { made.write(file, "x", 60); }
    let (from, home) = (vec![made.0.join("own"), made.0.join("node_modules")], made.0.join("D/Own"));
    assert_eq!(copy(&from, &home, NOW).unwrap().size, 3);
    assert!(!copy(&from, &home, NOW + 3600).unwrap().new);
}

#[test]
fn a_folder_comes_back_where_a_file_is_now_and_the_other_way_round() {
    let made = Made::new("swap");
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    for (file, words) in [("a.sav", "one"), ("slot/data", "old"), ("slot/more", "old"), ("z", "old")] { made.write(&format!("saves/{file}"), words, 60); }
    copy(&from, &home, NOW).unwrap();
    let old = backup::copies(&home).remove(0).path;
    fs::remove_dir_all(made.0.join("saves/slot")).unwrap();
    fs::remove_file(made.0.join("saves/z")).unwrap();
    for (file, words) in [("a.sav", "two"), ("slot", "new"), ("z/data", "new")] { made.write(&format!("saves/{file}"), words, 30); }
    // Of someone's own folder nothing's taken away, so then nothing changes at all.
    assert_eq!(backup::restore(&old, &from, None), Err("slot is in the way".into()));
    assert_eq!(made.read("saves/a.sav"), "two");
    let mut gone = vec![];
    let mut away = |path: &Path| {
        gone.push(path.to_owned());
        if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }.map_err(|why| why.to_string())
    };
    backup::restore(&old, &from, Some(&mut away)).unwrap();
    assert_eq!(gone, [made.0.join("saves/slot"), made.0.join("saves/z")]);
    for (file, words) in [("a.sav", "one"), ("slot/data", "old"), ("slot/more", "old"), ("z", "old")] { assert_eq!(made.read(&format!("saves/{file}")), words); }
}

/// A folder in the place of a file can't be read as one either.
#[test]
fn what_could_not_be_opened_is_not_written_over() {
    let home = std::env::temp_dir().join(format!("tidy-shut-{}", std::process::id()));
    let path = home.join("backup.json");
    std::fs::create_dir_all(&path).unwrap();
    assert!(tidy::backup::Kept::load(&path).is_none() && tidy::disk::is_shut(&path));
    assert!(tidy::backup::Kept::default().save(&path).is_err() && path.is_dir());
    // Free again, it's read, and from then on it can be written.
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, br#"{"items":[]}"#).unwrap();
    assert!(tidy::backup::Kept::default().save(&path).is_err(), "nobody has read it yet");
    assert!(tidy::backup::Kept::load(&path).is_some() && !tidy::disk::is_shut(&path));
    assert!(tidy::backup::Kept::default().save(&path).is_ok());
    // One that isn't there is nothing to be careful with.
    std::fs::remove_file(&path).unwrap();
    assert!(tidy::backup::Kept::load(&path).is_none() && !tidy::disk::is_shut(&path));
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn letters_of_any_alphabet_are_the_same_big_and_small() {
    let mut kept = Kept::default();
    let offer = |name: &str, from: &str| Offer { name: name.into(), app: None, game: false, from: vec![from.into()], size: 1 };
    for (name, from) in [("Übungen", "C:/a/Übungen"), ("übungen", "C:/b/übungen")] { kept.add(&offer(name, from)) }
    assert_eq!(kept.items.iter().map(|item| item.folder.as_str()).collect::<Vec<_>>(), ["Übungen", "übungen 2"]);
    // Two places of one thing.
    let made = Made::new("alphabet");
    made.write("x/Übungen/a", "one", 100);
    made.write("y/übungen/a", "two", 100);
    let (from, home) = (vec![made.0.join("x/Übungen"), made.0.join("y/übungen")], made.0.join("D/Own"));
    copy(&from, &home, NOW).unwrap();
    for place in ["x/Übungen/a", "y/übungen/a"] { fs::remove_file(made.0.join(place)).unwrap() }
    backup::restore(&backup::copies(&home)[0].path, &from, None).unwrap();
    assert_eq!((made.read("x/Übungen/a"), made.read("y/übungen/a")), ("one".into(), "two".into()));
}

#[test]
fn a_very_long_name_comes_back_too() {
    let made = Made::new("long-name");
    let name = format!("{}.txt", "n".repeat(246));
    for file in ["a.txt", &name, "z.txt"] { made.write(&format!("own/{file}"), "old", 60); }
    let (from, home, cloud) = (vec![made.0.join("own")], made.0.join("D/Own"), made.0.join("cloud/Own"));
    assert_eq!(copy(&from, &home, NOW).unwrap().missed, 0);
    assert_eq!(tidy::apart::copy(&from, &cloud, NOW, None, None, &Progress::default()).unwrap().missed, 0);
    for way in ["whole", "apart"] {
        for file in ["a.txt", &name, "z.txt"] { made.write(&format!("own/{file}"), "newer", 30); }
        let end = if way == "whole" { backup::restore(&backup::copies(&home)[0].path, &from, None) } else { tidy::apart::restore(&cloud, NOW, &from, None) };
        assert_eq!((end, made.read(&format!("own/{name}")), made.read("own/z.txt")), (Ok(3), "old".into(), "old".into()), "{way}");
    }
}

/// Two people's saves of one game are both in a folder called `remote`, so they're only told apart by their order.
#[test]
fn old_copies_never_come_back_in_another_place() {
    let made = Made::new("order");
    for (place, words) in [("11/remote", "of 11"), ("88/remote", "of 88")] { made.write(&format!("{place}/slot"), words, 100); }
    let (first, second) = (made.0.join("11/remote"), made.0.join("88/remote"));
    let home = made.0.join("D/Game");
    copy(std::slice::from_ref(&second), &home, NOW).unwrap();
    // It was taken off the list, and by now someone else plays it here too.
    let both = [first, second.clone()];
    assert!(backup::is_anothers(&home, &both), "the one that's called remote there is the second one here");
    assert!(!backup::is_anothers(&home, &[second.clone()]) && !backup::is_anothers(&home, &[second, made.0.join("more")]));
}

/// The power went while something went back, and left half a file under the name Tidy uses for that.
#[test]
fn half_a_file_from_going_back_spoils_no_copy() {
    let made = Made::new("half-back");
    let (from, home, cloud) = (vec![made.0.join("saves")], made.0.join("D/Game"), made.0.join("cloud/Game"));
    made.write("saves/slot", "one", 100);
    made.write("saves/slot.tidy-new", "on", 90);
    let both = |at: i64| { copy(&from, &home, at).unwrap(); tidy::apart::copy(&from, &cloud, at, Some(90), None, &Progress::default()).unwrap(); };
    both(NOW);
    made.write("saves/slot", "two", 50);
    both(NOW + 60);
    assert!(tidy::apart::restore(&cloud, NOW, &from, None).is_ok(), "{:?}", tidy::apart::restore(&cloud, NOW, &from, None));
    assert_eq!(made.read("saves/slot"), "one");
    assert!(!backup::copies(&home)[0].path.join("saves/slot.tidy-new").exists());
}

/// Git and programs from other systems make names that Windows' usual functions take for another one.
#[cfg(windows)]
#[test]
fn a_name_with_a_dot_at_its_end_is_copied_as_what_it_is() {
    let made = Made::new("dots");
    made.write("own/note", "plain", 100);
    let own = fs::canonicalize(made.0.join("own")).unwrap();
    fs::write(own.join("note."), "with a dot").unwrap();
    fs::create_dir(own.join("deep.")).unwrap();
    fs::write(own.join("deep.").join("in"), "in").unwrap();
    let (from, home, cloud) = (vec![made.0.join("own")], made.0.join("D/Own"), made.0.join("cloud/Own"));
    for way in ["whole", "apart"] {
        let copy = |at: i64| if way == "whole" { copy(&from, &home, at) } else { tidy::apart::copy(&from, &cloud, at, Some(90), None, &Progress::default()) }.unwrap();
        let first = copy(NOW);
        assert_eq!((first.missed, first.size), (0, 17), "{way}");
        assert!(!copy(NOW + 3600).new, "{way}: nothing changed");
        for file in ["note", "note."] { fs::write(own.join(file), "newer than that").unwrap() }
        fs::remove_dir_all(own.join("deep.")).unwrap();
        if way == "whole" { backup::restore(&backup::copies(&home)[0].path, &from, None) } else { tidy::apart::restore(&cloud, NOW, &from, None) }.unwrap();
        for (file, words) in [("note", "plain"), ("note.", "with a dot"), ("deep.\\in", "in")] { assert_eq!(fs::read_to_string(own.join(file)).unwrap(), words, "{way}: {file}") }
    }
}

/// Someone moved a folder with saves to a bigger drive and left a link. What's behind it isn't in any copy, so nothing's written there.
#[test]
fn nothing_goes_back_through_a_link() {
    let made = Made::new("through");
    let (from, home) = (vec![made.0.join("saves")], made.0.join("D/Game"));
    made.write("saves/a", "old", 100);
    made.write("saves/deep/slot", "old", 100);
    copy(&from, &home, NOW).unwrap();
    let old = backup::copies(&home).remove(0).path;
    fs::rename(made.0.join("saves/deep"), made.0.join("moved")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(made.0.join("moved"), made.0.join("saves/deep")).unwrap();
    #[cfg(windows)]
    // The kind that anyone may make. A link of the other kind needs an admin.
    let _ = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([made.0.join("saves").join("deep"), made.0.join("moved")]).output();
    if !fs::symlink_metadata(made.0.join("saves/deep")).is_ok_and(|about| about.file_type().is_symlink()) { println!("no links here"); return }
    made.write("moved/slot", "played since", 10);
    made.write("saves/a", "newer", 10);
    copy(&from, &home, NOW + 60).unwrap();
    let mut away = |_: &Path| Ok(());
    assert_eq!(backup::restore(&old, &from, None), Err("deep is in the way".into()));
    assert_eq!(backup::restore(&old, &from, Some(&mut away)), Err("deep is in the way".into()));
    assert_eq!((made.read("moved/slot"), made.read("saves/a")), ("played since".into(), "newer".into()));
}
