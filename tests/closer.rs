use std::{fs, path::PathBuf, sync::atomic::Ordering::Relaxed};
use tidy::{grew::{self, Day}, kinds::{self, Kind}, listing, scan::{self, Drive, Progress}, sift::{self, Order, Wish}, twins};

const MB: u64 = 1 << 20;
const DAY: u64 = 86_400;
const NOW: u64 = 1_798_300_012;

struct Made(PathBuf);
impl Made {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tidy-closer-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        Self(at)
    }
    fn file(&self, path: &str, inside: &[u8]) -> PathBuf {
        let at = self.0.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, inside).unwrap();
        at
    }
}
impl Drop for Made { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn drive() -> Drive {
    Drive::dated(&[
        ("Users/sam/Videos/Lisbon/tram.mkv", 3000 * MB, NOW - 500 * DAY), ("Users/sam/Videos/beach.mp4", 900 * MB, NOW - 5 * DAY), ("Users/sam/Downloads/old setup.zip", 700 * MB, NOW - 800 * DAY),
        ("Users/sam/Pictures/a.jpg", 4 * MB, NOW - 400 * DAY), ("Users/sam/Pictures/tiny.jpg", 1000, NOW), ("Program Files/App/app.dll", 80 * MB, NOW - 900 * DAY), ("Windows/x.dll", 60 * MB, NOW - 900 * DAY),
        ("Tidy Backup/x/y.mkv", 60 * MB, NOW - 900 * DAY),
    ])
}

fn names(drive: &Drive, typed: &str) -> Vec<String> {
    sift::files(drive, &Wish::of(typed, NOW), |_, _| true, Order::Size).into_iter().map(|(at, file)| drive.folders[at].files[file].name.clone()).collect()
}

#[test]
fn quick_listing_says_the_same_as_the_plain_one() {
    let made = Made::new("listing");
    // More than fits in one go.
    for at in 0..3000 { made.file(&format!("many/a file with quite a long name, number {at}.txt"), &vec![1; at % 5000]); }
    made.file("many/ünï – 日本.txt", b"x");
    made.file("many/below/deep.bin", &[7; 70_000]);
    fs::create_dir_all(made.0.join("many/empty")).unwrap();
    for folder in ["many", "many/below", "many/empty", "."] {
        let all = |quick: bool| {
            let mut all = vec![];
            let path = made.0.join(folder);
            if quick { listing::each(&path, |entry| all.push(entry)).unwrap() } else { listing::plainly(&path, |entry| all.push(entry)).unwrap() }
            all.sort_by(|a: &listing::Entry, b| a.name.cmp(&b.name));
            all.into_iter().map(|entry| (entry.name, entry.folder, entry.size, entry.changed)).collect::<Vec<_>>()
        };
        assert_eq!(all(true), all(false), "{folder}");
    }
    assert!(listing::each(&made.0.join("not there"), |_| ()).is_err());
}

#[test]
fn every_file_is_counted_by_its_ending() {
    let made = Made::new("endings");
    made.file("a/one.MP4", &vec![1; 2 << 20]);
    made.file("b/c/two.mp4", &[1; 10]);
    made.file("b/none", &[1; 5]);
    made.file("b/.hidden", &[1; 5]);
    let drive = scan::drive(&made.0, 4, &Progress::default()).unwrap();
    assert_eq!((drive.endings["mp4"].many, drive.endings["mp4"].size, drive.endings[""].many), (2, (2 << 20) + 10, 2));
    assert_eq!(drive.folders[0].many, 4);
    // A small folder isn't kept, one with a listed file is.
    assert!(drive.find(&["a".into()]).is_some() && drive.find(&["b".into()]).is_none());
    let file = &drive.folders[drive.find(&["a".into()]).unwrap()].files[0];
    assert!(file.name == "one.MP4" && file.long == 2 << 20 && file.changed > 1_700_000_000);
    for (name, ending) in [("a.tar.GZ", "gz"), ("a.", ""), (".git", ""), ("v1.2 final", ""), ("x.averylongending", "")] { assert_eq!(kinds::ending(name), ending, "{name}") }
}

#[test]
fn what_is_typed_is_understood() {
    let drive = drive();
    let set = |names: Vec<String>| { let mut names = names; names.sort(); names };
    for (typed, found) in [
        ("tram", vec!["tram.mkv"]), ("lisbon", vec!["tram.mkv"]), ("over 1 gb", vec!["tram.mkv"]), (">1GB", vec!["tram.mkv"]), ("bigger than 0,8 gb", vec!["beach.mp4", "tram.mkv"]),
        (".jpg", vec!["a.jpg"]), ("*.mp4 .jpg", vec!["a.jpg", "beach.mp4"]), ("under 10mb", vec!["a.jpg"]), ("sam older than 1 year -downloads", vec!["a.jpg", "tram.mkv"]),
        ("newer than a week", vec!["beach.mp4"]), ("sam before 2025", vec!["old setup.zip"]), ("since 2026", vec!["beach.mp4"]), ("over", vec![]), ("zzz", vec![]),
    ] { assert_eq!(set(names(&drive, typed)), found, "{typed}") }
    assert_eq!(names(&drive, "sam"), ["tram.mkv", "beach.mp4", "old setup.zip", "a.jpg"]);
    let only = sift::files(&drive, &Wish::default(), |kind, _| kind == Kind::Apps, Order::Name);
    assert_eq!(only.len(), 1);
    assert_eq!(sift::kind(&drive, only[0]), Kind::Apps);
    let oldest = sift::files(&drive, &Wish::of("sam", NOW), |_, _| true, Order::Oldest)[0];
    assert_eq!(drive.folders[oldest.0].files[oldest.1].name, "old setup.zip");
}

#[test]
fn only_ones_own_files_count_as_untouched() {
    let drive = drive();
    let names: Vec<&str> = sift::untouched(&drive, NOW - 365 * DAY).into_iter().map(|(at, file)| drive.folders[at].files[file].name.as_str()).collect();
    assert_eq!(names, ["tram.mkv", "old setup.zip", "a.jpg"]);
}

#[test]
fn a_date_from_a_clock_that_was_never_set_is_no_reason_to_offer_a_photo() {
    let made = |changed: u64| {
        let mut drive = drive();
        drive.folders.iter_mut().flat_map(|folder| &mut folder.files).filter(|file| file.name == "a.jpg").for_each(|file| file.changed = changed);
        sift::untouched(&drive, NOW - 365 * DAY).into_iter().any(|(at, file)| drive.folders[at].files[file].name == "a.jpg")
    };
    // The first days of 1980 and 2000, and the evening before in the Americas.
    for unset in [0, 315_532_800, 315_532_800 + 2 * DAY, 946_684_800, 946_684_800 + 3 * DAY, 946_684_800 - 5 * 3600] {
        assert!(!made(unset), "{unset}");
    }
    for real in [946_684_800 + 30 * DAY, 946_684_800 - 30 * DAY, 1_100_000_000] {
        assert!(made(real), "{real}");
    }
}

#[test]
fn files_are_only_the_same_if_everything_in_them_is() {
    let made = Made::new("twins");
    let long = |middle: u8| { let mut all = vec![5; 3 << 20]; all[1_500_000] = middle; all };
    let a = made.file("Videos/film.mkv", &long(1));
    let b = made.file("Downloads/film (1).mkv", &long(1));
    let c = made.file("Videos/copy.mkv", &long(1));
    // Same size, same start and end, but not the same.
    let d = made.file("Videos/other.mkv", &long(2));
    let e = made.file("Videos/third.mkv", &long(2));
    made.file("Videos/alone.mkv", &long(3));
    let small = [made.file("x/1.txt", b"hello"), made.file("x/2.txt", b"hello"), made.file("x/3.txt", b"hallo")];
    fs::hard_link(&a, made.0.join("Videos/second name.mkv")).unwrap();
    let every = || {
        let mut all = vec![];
        for folder in ["Videos", "Downloads", "x"] { listing::each(&made.0.join(folder), |entry| all.push((made.0.join(folder).join(entry.name), entry.size))).unwrap() }
        all
    };
    for helpers in [1, 4] {
        let groups = twins::worth(every());
        let all: u64 = groups.iter().map(|(size, paths)| size * paths.len() as u64).sum();
        let progress = Progress::default();
        let found = twins::find(groups, helpers, &progress).unwrap();
        assert_eq!(found.iter().map(|(_, paths)| paths.len()).collect::<Vec<_>>(), [3, 2, 2]);
        assert!(found[0].1.contains(&b) && found[0].1.contains(&c) && !found[0].1.contains(&d));
        assert_eq!(found[1].1, [d.clone(), e.clone()]);
        assert_eq!(found[2].1, small[..2]);
        assert_eq!(progress.bytes.load(Relaxed), all, "it ends at everything");
    }
    let progress = Progress::default();
    progress.stop.store(true, Relaxed);
    assert!(twins::find(twins::worth(every()), 2, &progress).is_none());

    assert!(twins::still_there(&b, &c) && !twins::still_there(&b, &d));
    assert!(!twins::still_there(&a, &a) && !twins::still_there(&a, &made.0.join("Videos/second name.mkv")), "that would take away the only one");
    fs::remove_file(&c).unwrap();
    assert!(!twins::still_there(&b, &c));
    assert_eq!(twins::best(&[b.clone(), a.clone()]), 1);
    assert_eq!(twins::best(&["C:/Users/sam/Pictures/a - Copy.jpg".into(), "C:/Users/sam/Pictures/Lisbon 2026/a.jpg".into()]), 1);
}

#[test]
fn what_grew_is_told_where_it_grew() {
    let then = Drive::of(&[("Users/sam/Videos/a.mkv", 3000 * MB), ("Users/sam/Docs/x.bin", 500 * MB), ("S/steamapps/common/Orbiter/w.pak", 9000 * MB), ("Gone/x.bin", 900 * MB)]);
    let now = Drive::of(&[("Users/sam/Videos/a.mkv", 3000 * MB), ("Users/sam/Videos/Lisbon/b.mkv", 2000 * MB), ("Users/sam/Docs/x.bin", 550 * MB),
        ("S/steamapps/common/Orbiter/w.pak", 9000 * MB), ("S/steamapps/common/Orbiter/dlc/more.pak", 1000 * MB), ("S/steamapps/common/Kart/w.pak", 4000 * MB)]);
    let told: Vec<_> = grew::compare(&now, &grew::today(&then, 1, 5)).into_iter().map(|grown| (grown.parts.join("/"), grown.by / MB as i64, grown.new)).collect();
    assert_eq!(told, [("S/steamapps/common/Kart".to_owned(), 4000, true), ("Users/sam/Videos/Lisbon".into(), 2000, true), ("S/steamapps/common/Orbiter".into(), 1000, false), ("Gone".into(), -900, false)]);
    assert!(grew::compare(&now, &grew::today(&now, 1, 5)).is_empty());
}

#[test]
fn days_are_kept_as_long_as_they_are_of_use() {
    let made = Made::new("days");
    let mut days = vec![];
    for at in 0..400u64 { grew::add(&mut days, Day { at: NOW + at * 8 * 3600, ..Default::default() }) }
    let now = NOW + 399 * 8 * 3600;
    assert!(days.len() < 32, "{}", days.len());
    for (many, least, most) in [(7, 6, 9), (30, 29, 36)] {
        let ago = (now - grew::since(&days, many, now).unwrap().at) / DAY;
        assert!((least..=most).contains(&ago), "{many}: {ago}");
    }
    grew::save(&made.0, 'C', &days).unwrap();
    assert_eq!(grew::load(&made.0, 'C'), days);
    // The same folder on two days, and its name only once.
    let day = |at: u64| Day { at, used: 5, sizes: [("Users/sam".into(), at), (format!("only {at}").into(), 2)].into() };
    grew::save(&made.0, 'D', &[day(1), day(2)]).unwrap();
    let back = grew::load(&made.0, 'D');
    assert_eq!(back, [day(1), day(2)]);
    let name = |day: &Day| day.sizes.get_key_value("Users/sam").unwrap().0.clone();
    assert!(std::sync::Arc::ptr_eq(&name(&back[0]), &name(&back[1])));
    grew::forget(&made.0);
    assert!(grew::load(&made.0, 'C').is_empty());
    // The first look has nothing to compare with.
    let mut days = vec![];
    grew::add(&mut days, Day { at: NOW, ..Default::default() });
    assert!(grew::since(&days, 7, NOW).is_none() && grew::since(&days, 7, NOW + 2 * DAY).is_some());
}

#[test]
fn projects_and_programs_are_left_alone() {
    let one = |place: &'static str| (place, 5 * MB, NOW - 900 * DAY);
    let drive = Drive::dated(&[
        one("Users/sam/Videos/film.mp4"), one("Users/sam/Downloads/film.mp4"), one("Users/sam/Downloads/loose.dll"), one("Users/sam/Holiday/plan.pdf"),
        one("Users/sam/Documents/code/app/package.json"), one("Users/sam/Documents/code/app/public/intro.mp4"), one("Users/sam/Documents/code/lib/x.png"),
        one("Users/sam/Documents/Player/player.dll"), one("Users/sam/Documents/Player/skins/dark/back.png"), one("Users/sam/Documents/other/node_modules/a/pic.jpg"),
        one("Users/sam/Documents/Browser/Local State"), one("Users/sam/Documents/Browser/Default/x.zip"), one("Users/sam/Documents/thing.bin"), one("Users/sam/Documents/data"),
        one("Games/Orbit/orbit.dll"), one("Games/Orbit/movies/start.mp4"), one("Films/old.avi"),
    ]);
    let mut offered: Vec<String> = sift::untouched(&drive, NOW - 365 * DAY).into_iter().map(|(at, file)| format!("{}/{}", drive.parts(at).join("/"), drive.folders[at].files[file].name)).collect();
    offered.sort();
    assert_eq!(offered, ["Films/old.avi", "Users/sam/Downloads/film.mp4", "Users/sam/Holiday/plan.pdf", "Users/sam/Videos/film.mp4"]);
    // On a real disk the signs are found too, also those that are folders and small files.
    let made = Made::new("works");
    for place in ["Mine/a.mp4", "Repo/clip/b.mp4", "Web/c.mp4"] { made.file(place, &vec![3; 2 << 20]); }
    fs::create_dir_all(made.0.join("Repo/.git")).unwrap();
    made.file("Web/package.json", b"{}");
    let drive = scan::drive(&made.0, 4, &Progress::default()).unwrap();
    let works = |parts: &[&str]| drive.is_at_work(drive.find(&parts.iter().map(|part| (*part).to_owned()).collect::<Vec<_>>()).unwrap());
    assert!(!works(&["Mine"]) && works(&["Repo"]) && works(&["Repo", "clip"]) && works(&["Web"]));
}

#[test]
fn only_what_is_surely_too_many_is_picked() {
    let extra = |paths: &[&str]| twins::extra(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
    assert_eq!(extra(&["C:/Users/sam/Videos/a.mp4", "C:/Users/sam/Downloads/a.mp4"]), [1]);
    assert_eq!(extra(&["C:/Users/sam/Pictures/a.jpg", "C:/Users/sam/Pictures/a (1).jpg", "C:/Users/sam/Pictures/a - Copy.jpg"]), [1, 2]);
    // One of these may be a copy that was made to be safe, or an album.
    assert!(extra(&["C:/Users/sam/Pictures/a.jpg", "D:/Safe/Pictures/a.jpg"]).is_empty());
    assert!(extra(&["C:/Users/sam/Pictures/2025/a.jpg", "C:/Users/sam/Pictures/Best/a (1).jpg"]).is_empty());
    assert!(extra(&["C:/Users/sam/Downloads/a.zip", "C:/Users/sam/Downloads/x/a.zip"]).is_empty());
    assert_eq!(extra(&["C:/Users/sam/Documents/Copy Shop (2024).pdf", "C:/Users/sam/Downloads/Copy Shop (2024).pdf"]), [1]);
}

#[test]
fn places_are_told_apart() {
    let told = |places: &[&str]| twins::told_apart(&places.iter().map(|place| place.split('/').filter(|part| !part.is_empty()).map(str::to_owned).collect()).collect::<Vec<_>>());
    assert_eq!(told(&["Videos/Holidays", "Downloads"]), ["Videos / Holidays", "Downloads"]);
    assert_eq!(told(&["Documents/a/one/x/y/pics", "Documents/a/two/x/y/pics"]), ["… / one / … / pics", "… / two / … / pics"]);
    let many = told(&["A/b/c/1/e/f", "A/b/c/2/e/f", "A/b/d/1/e/f", "B/b/c/1/e/f", "A/b/c/1/e", ""]);
    assert_eq!(many.iter().collect::<std::collections::HashSet<_>>().len(), 6, "{many:?}");
}

#[test]
fn copies_are_never_offered_wherever_they_are() {
    let (own, copy) = ("Users/sam/Desktop/Work/plan.pdf", "Users/sam/OneDrive/Tidy Backup/PC/Work/Newest/Work/plan.pdf");
    let drive = Drive::dated(&[(own, 5 * MB, NOW - 900 * DAY), (copy, 5 * MB, NOW - 900 * DAY)]);
    let offered: Vec<PathBuf> = sift::untouched(&drive, NOW).into_iter().map(|(at, _)| drive.path(at)).collect();
    assert_eq!(offered, [PathBuf::from("Users/sam/Desktop/Work")]);
}

#[test]
fn a_folder_with_copies_somewhere_in_it_is_known_for_that() {
    let made = Made::new("copies");
    // Copies of saves can be so small that their folder would be forgotten.
    made.file("Cloud/Mine/Tidy Backup/PC/Game/Newest/a.sav", &[1; 100]);
    made.file("Cloud/Other/a.bin", &[1; 100]);
    made.file("Cloud/film.mkv", &vec![1; 2 << 20]);
    let drive = scan::drive(&made.0, 2, &Progress::default()).unwrap();
    let find = |place: &str| drive.find(&place.split('/').map(str::to_owned).collect::<Vec<_>>());
    assert!(drive.has_copies(find("Cloud").unwrap()) && drive.has_copies(find("Cloud/Mine").unwrap()));
    assert!(find("Cloud/Other").is_none());
}

#[test]
fn a_drive_that_went_away_is_not_taken_for_an_empty_one() {
    let made = Made::new("went");
    assert!(scan::drive(&made.0.join("not there"), 2, &Progress::default()).is_none());
    assert!(scan::drive(&made.0, 2, &Progress::default()).is_some());
}

#[test]
fn a_clock_that_was_wrong_once_takes_no_days_away() {
    let mut days = vec![];
    for at in 0..40u64 { grew::add(&mut days, Day { at: NOW + at * DAY, used: at, ..Default::default() }) }
    let (before, now) = (days.clone(), NOW + 40 * DAY);
    // An empty battery makes it 2001, and another time it's years ahead.
    for wrong in [1_000_000_000, NOW + 900 * DAY] {
        for later in [0, DAY] { grew::add(&mut days, Day { at: wrong + later, used: 5, ..Default::default() }) }
        grew::add(&mut days, Day { at: now, used: 40, ..Default::default() });
        assert_eq!(days.last().unwrap().at, now);
        assert_eq!(grew::since(&days, 30, now), grew::since(&before, 30, now), "{wrong}");
        days = before.clone();
    }
    // If it was wrong from the first day on, the right one is believed after a week.
    let mut days: Vec<Day> = (0..3).map(|at| Day { at: NOW + (900 + at) * DAY, ..Default::default() }).collect();
    for at in 0..9 { grew::add(&mut days, Day { at: NOW + at * DAY, ..Default::default() }) }
    assert_eq!((days.len(), days[8].at), (9, NOW + 8 * DAY));
}

/// Someone may go on working with a file while it's in the list of those that can go.
#[test]
fn what_changed_since_it_was_listed_stays() {
    let made = Made::new("since");
    let names = ["same.zip", "longer.zip", "newer.zip", "gone.zip", "folder.zip", "Straße \u{130}.zip"];
    for name in names { made.file(&format!("old/{name}"), &[7; 2 << 20]); }
    let drive = tidy::scan::drive(&made.0, 2, &Progress::default()).unwrap();
    let mut seen: Vec<(PathBuf, u64, u64)> = drive.folders.iter().enumerate().flat_map(|(at, folder)| folder.files.iter().map(move |file| (at, file))).map(|(at, file)| (drive.path(at).join(&file.name), file.long, file.changed)).collect();
    seen.sort();
    assert_eq!(tidy::sift::unchanged(&seen), [true; 6]);
    let at = |name: &str| made.0.join("old").join(name);
    let write = |name: &str, bytes: &[u8]| { use std::io::Write; fs::File::options().append(true).open(at(name)).unwrap().write_all(bytes).unwrap() };
    write("longer.zip", b"more");
    fs::File::options().write(true).open(at("newer.zip")).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60)).unwrap();
    for name in ["gone.zip", "folder.zip"] { fs::remove_file(at(name)).unwrap() }
    fs::create_dir(at("folder.zip")).unwrap();
    let stays: Vec<String> = seen.iter().zip(tidy::sift::unchanged(&seen)).filter(|(_, same)| *same).map(|((path, ..), _)| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(stays, ["Straße \u{130}.zip", "same.zip"]);
}
