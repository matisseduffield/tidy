use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};
use tidy::{apart, backup::{Done, To, Trouble, stamp}, scan::Progress};

struct Made(PathBuf);
impl Made {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tidy-apart-{}-{name}", std::process::id()));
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
    fn read(&self, path: &str) -> String { fs::read_to_string(self.0.join(path)).unwrap_or_else(|_| "none".into()) }
    fn from(&self) -> Vec<PathBuf> { vec![self.0.join("saves")] }
    fn home(&self) -> PathBuf { self.0.join("cloud/Tidy Backup/PC/Game") }
    fn copy(&self, now: i64) -> Result<Done, Trouble> { self.copy_days(now, Some(90)) }
    fn copy_days(&self, now: i64, days: Option<u32>) -> Result<Done, Trouble> { apart::copy(&self.from(), &self.home(), now, days, None, &Progress::default()) }
    /// All files of a folder and what's in them.
    fn all(&self, folder: &str) -> Vec<(String, String)> {
        let root = self.0.join(folder);
        let (mut all, mut left) = (vec![], vec![root.clone()]);
        while let Some(at) = left.pop() {
            for entry in fs::read_dir(at).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() { left.push(path) } else { all.push((path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"), fs::read_to_string(path).unwrap())) }
            }
        }
        all.sort();
        all
    }
    fn back(&self, at: i64) -> Result<u32, String> {
        let mut away = |path: &Path| fs::remove_file(path).map_err(|why| why.to_string());
        apart::restore(&self.home(), at, &self.from(), Some(&mut away))
    }
}
impl Drop for Made { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

const NOW: i64 = 1_798_300_012;
const DAY: i64 = 86_400;

#[test]
fn the_newest_is_whole_and_only_what_changed_is_kept_beside_it() {
    let made = Made::new("whole");
    made.write("saves/slot1.sav", "one", 5000);
    made.write("saves/deep/slot2.sav", "two", 5000);
    let first = made.copy(NOW).unwrap();
    assert!(first.new && first.missed == 0 && first.size == 6 && first.copies == 1);
    assert!(!made.copy(NOW + 60).unwrap().new);
    made.write("saves/slot1.sav", "ONE!", 10);
    assert_eq!(made.copy(NOW + 120).unwrap().copies, 2);
    let home = "cloud/Tidy Backup/PC/Game";
    assert_eq!(made.all(&format!("{home}/Newest/saves")), [("deep/slot2.sav".into(), "two".into()), ("slot1.sav".into(), "ONE!".into())]);
    assert_eq!(made.all(&format!("{home}/Older")), [(format!("{}/saves/slot1.sav", stamp(NOW)), "one".into())]);
    let all = apart::copies(&made.home());
    assert_eq!((all[0].at, all[1].at, all[0].size, all[1].size), (NOW + 120, NOW, 7, 6));
    // One that's gone is a change too, and the older copies still have it.
    fs::remove_file(made.0.join("saves/deep/slot2.sav")).unwrap();
    assert!(made.copy(NOW + 180).unwrap().new);
    assert_eq!(made.all(&format!("{home}/Newest")).len(), 1);
    assert!(!made.home().join("Newest/saves/deep").exists());
    made.back(NOW).unwrap();
    assert_eq!((made.read("saves/slot1.sav"), made.read("saves/deep/slot2.sav")), ("one".into(), "two".into()));
}

#[test]
fn every_copy_comes_back_as_it_was_also_after_others_went() {
    let made = Made::new("many");
    // Made-up play for half a year: files that change, go, and come back, by a sum that's the same every time.
    let mut luck = 7u32;
    let mut roll = |many: u32| { luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345); (luck >> 16) % many };
    let mut then = std::collections::HashMap::new();
    for n in 0..160i64 {
        for _ in 0..=roll(3) {
            let file = format!("saves/{}/{}.sav", ["a", "b"][roll(2) as usize], roll(6));
            if roll(4) == 0 { let _ = fs::remove_file(made.0.join(file)); } else { made.write(&file, &format!("{n} {}", "x".repeat(roll(5) as usize)), (400_000 - n * 10) as u64); }
        }
        made.write("saves/always", &n.to_string(), (400_000 - n * 10) as u64);
        let at = NOW + n * DAY * 9 / 8;
        assert!(made.copy(at).unwrap().new);
        then.insert(at, made.all("saves"));
    }
    let left = apart::copies(&made.home());
    assert!(left.len() > 20 && left.len() < 60, "{}", left.len());
    for copy in &left {
        made.back(copy.at).unwrap();
        assert_eq!(made.all("saves"), then[&copy.at], "{}", stamp(copy.at));
    }
    // Nothing's left lying about of those that went.
    let older = fs::read_dir(made.home().join("Older")).unwrap().count();
    assert!(older < left.len(), "{older}");
}

#[test]
fn one_that_broke_off_never_counts() {
    let made = Made::new("half");
    made.write("saves/a", "a", 5000);
    made.write("saves/b", "b", 5000);
    made.copy(NOW).unwrap();
    let home = made.home();
    // As if the power went: one file had moved over, its new one was there, and a third came.
    let aside = home.join("Older").join(stamp(NOW)).join("saves");
    fs::create_dir_all(&aside).unwrap();
    fs::rename(home.join("Newest/saves/a"), aside.join("a")).unwrap();
    fs::write(home.join("Newest/saves/a"), "A").unwrap();
    fs::write(home.join("Newest/saves/b.tidy-new"), "half").unwrap();
    assert_eq!(apart::copies(&home).len(), 1);
    made.back(NOW).unwrap();
    assert_eq!(made.read("saves/a"), "a");
    made.write("saves/a", "AA", 1);
    assert!(made.copy(NOW + 9).unwrap().new);
    assert_eq!(made.read("cloud/Tidy Backup/PC/Game/Newest/saves/a"), "AA");
    made.back(NOW).unwrap();
    assert_eq!((made.read("saves/a"), made.read("saves/b")), ("a".into(), "b".into()));
    // A list that can't be read stops everything instead of losing older copies.
    fs::write(home.join("Lists").join(format!("{}.json", stamp(NOW + 9))), "?").unwrap();
    assert!(matches!(made.copy(NOW + 99), Err(Trouble::Failed(_))));
    assert!(made.back(NOW + 9).is_err() && made.back(NOW).is_ok());
}

#[test]
fn what_is_missing_from_a_copy_changes_nothing() {
    let made = Made::new("missing");
    made.write("saves/a", "a", 5000);
    made.write("saves/b", "b", 5000);
    made.copy(NOW).unwrap();
    made.write("saves/a", "now", 1);
    fs::remove_file(made.home().join("Newest/saves/b")).unwrap();
    assert!(made.back(NOW).unwrap_err().contains("b is missing"));
    assert_eq!(made.read("saves/a"), "now");
    // The next copy has it again.
    made.copy(NOW + 9).unwrap();
    assert_eq!(made.read("cloud/Tidy Backup/PC/Game/Newest/saves/b"), "b");
}

#[test]
fn a_list_never_leads_out_of_its_folder() {
    let made = Made::new("out");
    made.write("saves/a", "a", 5000);
    made.copy(NOW).unwrap();
    let list = made.home().join("Lists").join(format!("{}.json", stamp(NOW)));
    let words = fs::read_to_string(&list).unwrap().replace("\"a\"", "\"../../a\"");
    fs::write(&list, words).unwrap();
    assert!(made.back(NOW).is_err());
}

#[test]
fn an_emptied_folder_a_full_place_and_itself() {
    let made = Made::new("rest");
    made.write("saves/a", "a", 100);
    assert_eq!(apart::copy(&made.from(), &made.home(), NOW, None, Some(1000), &Progress::default()), Err(Trouble::Full));
    assert_eq!(apart::copy(&[made.0.clone()], &made.home(), NOW, None, None, &Progress::default()), Err(Trouble::Same));
    made.copy(NOW).unwrap();
    fs::remove_file(made.0.join("saves/a")).unwrap();
    assert_eq!(made.copy(NOW + 9), Err(Trouble::Gone));
    assert_eq!(apart::copies(&made.home()).len(), 1);
    // A folder where a file was, and names with other letters.
    made.write("saves/A/b", "b", 100);
    made.copy(NOW + 20).unwrap();
    assert_eq!(made.read("cloud/Tidy Backup/PC/Game/Newest/saves/A/b"), "b");
    // The clocks went back.
    made.write("saves/A/b", "bb", 1);
    made.copy(NOW - 3600).unwrap();
    assert_eq!(made.read("cloud/Tidy Backup/PC/Game/Newest/saves/A/b"), "bb");
    // Windows takes that folder for the file, and never puts a file over a folder.
    fs::remove_dir_all(made.0.join("saves/A")).unwrap();
    made.back(NOW).unwrap();
    assert_eq!(made.read("saves/a"), "a");
}

#[test]
fn the_place_that_was_chosen_in_kit() {
    let of = |words: &str| To::of_kit(&serde_json::from_str(words).unwrap());
    let root = if cfg!(windows) { "G:/My Drive" } else { "/My Drive" };
    let cloud = of(&format!(r#"{{"place":{{"kind":"Google","path":"{root}"}}}}"#)).unwrap();
    assert_eq!((cloud.name(), cloud.all("DESK")), ("Google Drive".into(), Path::new(root).join("Tidy Backup/DESK")));
    assert_eq!(of(&format!(r#"{{"place":{{"kind":"Folder","path":"{root}"}}}}"#)).unwrap().name(), "My Drive");
    assert_eq!(of(r#"{"place":{"kind":{"Drive":"d"},"path":"D:/"}}"#), Some(To::Drive('D')));
    for words in [r#"{"place":null}"#, "{}", r#"{"place":{"kind":"Google","path":"here"}}"#, r#"{"place":{"kind":"Moon","path":""}}"#] { assert_eq!(of(words), None) }
}

#[test]
fn a_clock_that_was_wrong_once_takes_no_copies_away() {
    let made = Made::new("clock");
    let copy = |many: usize, at: i64| { made.write("saves/a", &"x".repeat(many), 50); made.copy(at).unwrap() };
    for n in 0..10 { copy(n + 1, NOW + n as i64 * DAY); }
    copy(20, NOW + 1200 * DAY);
    copy(21, NOW + 1200 * DAY + 3600);
    copy(22, NOW + 10 * DAY);
    let all = apart::copies(&made.home());
    assert_eq!((all.len(), all[1].at, all[2].at), (13, NOW + 10 * DAY - 1, NOW + 10 * DAY - 3601));
    for (at, many) in [(NOW + 10 * DAY, 22), (NOW + 10 * DAY - 1, 21), (NOW + 10 * DAY - 3601, 20), (NOW + 9 * DAY, 10), (NOW, 1)] {
        made.back(at).unwrap();
        assert_eq!(made.read("saves/a").len(), many);
    }
}

#[test]
fn nothing_older_goes_while_a_list_cannot_be_seen() {
    let made = Made::new("lists");
    let (home, later) = (made.home(), made.0.join("later"));
    for n in 0..6 {
        made.write("saves/a", &"x".repeat(n + 1), 50);
        made.write(&format!("saves/{n}"), "", 50);
        made.copy(NOW + n as i64 * DAY).unwrap();
    }
    let whole = made.all("cloud");
    made.write("saves/a", "something else", 50);
    // A cloud that's being set up again shows its folders one after the other, or a folder's files.
    fs::rename(home.join("Lists"), &later).unwrap();
    assert!(matches!(made.copy(NOW + 7 * DAY), Err(Trouble::Failed(_))));
    fs::rename(&later, home.join("Lists")).unwrap();
    let list = |n: i64| home.join("Lists").join(format!("{}.json", stamp(NOW + n * DAY)));
    fs::rename(list(5), &later).unwrap();
    assert!(matches!(made.copy(NOW + 7 * DAY), Err(Trouble::Failed(_))));
    fs::rename(&later, list(5)).unwrap();
    assert_eq!(made.all("cloud"), whole);
    // Without one in the middle there can be a new copy, and once that list is back it's all still there.
    fs::rename(list(2), &later).unwrap();
    made.copy_days(NOW + 40 * DAY, Some(37)).unwrap();
    fs::rename(&later, list(2)).unwrap();
    for n in [2, 3, 4, 5] {
        made.back(NOW + n * DAY).unwrap();
        assert_eq!(made.read("saves/a"), "x".repeat(n as usize + 1));
    }
    // Not even the notes are there.
    fs::rename(list(3), &later).unwrap();
    fs::remove_file(home.join("about.json")).unwrap();
    made.write("saves/a", "again", 5);
    made.copy_days(NOW + 40 * DAY + 9, Some(37)).unwrap();
    fs::rename(&later, list(3)).unwrap();
    made.back(NOW + 3 * DAY).unwrap();
    assert_eq!(made.read("saves/a"), "xxxx");
    // What was left behind as one went is still cleared away.
    let left = home.join("Older").join(stamp(NOW - DAY));
    fs::create_dir_all(&left).unwrap();
    made.write("saves/a", "once more", 1);
    made.copy(NOW + 41 * DAY).unwrap();
    assert!(!left.exists());
}

#[test]
fn copying_goes_on_after_the_power_went() {
    // Where a file came is a folder by the next copy, and the other way round. Once with what's noted about a copy that's being made, once
    // without, as from an older Tidy.
    for noted in [true, false] {
        let made = Made::new(&format!("power-{noted}"));
        let home = made.home();
        made.write("saves/a", "one", 600);
        made.copy(NOW).unwrap();
        // As if the power went right before the list was written.
        fs::create_dir_all(home.join("Older").join(stamp(NOW)).join("saves")).unwrap();
        fs::rename(home.join("Newest/saves/a"), home.join("Older").join(stamp(NOW)).join("saves/a")).unwrap();
        for file in ["a", "slot", "passing", "deep/data"] { made.write(&format!("cloud/Tidy Backup/PC/Game/Newest/saves/{file}"), "new", 500); }
        let mine = made.write("cloud/Tidy Backup/PC/Game/Newest/saves/mine", "by hand", 500);
        let entry = |below: &str| format!(r#"{{"label":"saves","below":"{below}","size":3,"changed":5}}"#);
        if noted { fs::write(home.join("Unfinished.json"), format!("[{}]", ["a", "slot", "passing", "deep/data", "not/there"].map(entry).join(","))).unwrap() }
        made.write("saves/slot/data", "newer", 400);
        made.write("saves/deep", "newer", 400);
        assert!(made.copy(NOW + 3600).unwrap().new && !made.copy(NOW + 7200).unwrap().new);
        assert_eq!((made.read("cloud/Tidy Backup/PC/Game/Newest/saves/slot/data"), made.read("cloud/Tidy Backup/PC/Game/Newest/saves/a")), ("newer".into(), "one".into()));
        assert!(noted != home.join("Newest/saves/passing").exists() && mine.exists() && !home.join("Unfinished.json").exists());
        made.back(NOW).unwrap();
        assert_eq!(made.all("saves"), [("a".into(), "one".into())]);
    }
}
