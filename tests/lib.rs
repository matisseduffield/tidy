use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};
use tidy::{clean::{self, Item, Rules}, kinds::{self, Kind}, scan::{self, Progress}, startup::{self, Weight}};

struct Made(PathBuf);
impl Made {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tidy-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        Self(at)
    }
    /// Takes no real room: only its size is set.
    fn file(&self, path: &str, size: u64) -> PathBuf {
        let at = self.0.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::File::create(&at).unwrap().set_len(size).unwrap();
        at
    }
}
impl Drop for Made { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn made_up_drive() -> Made {
    let made = Made::new(&format!("{:?}", std::thread::current().id()));
    made.file("Program Files (x86)/Steam/steamapps/common/Ridgeline/data/world.pak", 900 << 20);
    made.file("Program Files (x86)/Steam/steamapps/common/Ridgeline/intro.mp4", 60 << 20);
    made.file("Program Files (x86)/Steam/steam.exe", 5 << 20);
    made.file("Program Files/Epic Games/Orbiter/orbiter.exe", 300 << 20);
    made.file("Program Files/Epic Games/Launcher/launcher.exe", 20 << 20);
    made.file("Windows/System32/a.dll", 7 << 20);
    made.file("pagefile.sys", 100 << 20);
    made.file("Users/sam/Videos/holiday.MKV", 400 << 20);
    made.file("Users/sam/Pictures/cat.jpg", 3 << 20);
    made.file("Users/sam/AppData/Local/x.bin", 9 << 20);
    made.file("Users/sam/notes.txt", 11);
    made
}

#[test]
fn adds_up_by_kind_the_same_with_one_or_many_helpers() {
    let made = made_up_drive();
    for helpers in [1, 8] {
        let drive = scan::drive(&made.0, helpers, &Progress::default()).unwrap();
        let mb = |kind: Kind| drive.folders[0].sizes[kind as usize] >> 20;
        assert_eq!([Kind::Games, Kind::Videos, Kind::Apps, Kind::Windows, Kind::Photos].map(mb), [1260, 400, 34, 107, 3]);
        assert_eq!(drive.folders[0].sizes[Kind::Other as usize], 11);
        assert_eq!(drive.shut, 0);
        let games: Vec<_> = drive.games().iter().map(|&at| (drive.folders[at].name.clone(), drive.folders[at].total() >> 20)).collect();
        assert_eq!(games, [("Ridgeline".to_owned(), 960), ("Orbiter".to_owned(), 300)]);
        assert!(drive.path(drive.games()[0]).ends_with("steamapps/common/Ridgeline"));
    }
}

#[test]
fn stops_when_told() {
    let made = made_up_drive();
    let progress = Progress::default();
    progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(scan::drive(&made.0, 4, &progress).is_none());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let made = made_up_drive();
    let before = scan::drive(&made.0, 4, &Progress::default()).unwrap().folders[0].total();
    std::os::unix::fs::symlink(&made.0, made.0.join("Users/circle")).unwrap();
    assert_eq!(scan::drive(&made.0, 4, &Progress::default()).unwrap().folders[0].total(), before);
}

#[test]
fn a_folder_called_common_is_not_a_game() {
    let parts = |p: &str| p.split('/').map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(kinds::of_folder(&parts("Users/sam/common/x")), None);
    assert_eq!(kinds::of_folder(&parts("SteamLibrary/steamapps/common")), None);
    assert_eq!(kinds::of_folder(&parts("SteamLibrary/steamapps/common/Orbiter")), Some(Kind::Games));
}

#[test]
fn sizes_read_well() {
    assert_eq!([500 << 20, 9 << 30, 388 << 30, 1863 << 30].map(kinds::size), ["500 MB", "9 GB", "388 GB", "1.82 TB"]);
}

fn later(days: u64) -> SystemTime { SystemTime::now() + Duration::from_secs(days * 86_400) }

#[test]
fn only_old_files_are_offered_and_only_those_are_cleared() {
    let made = Made::new("clean");
    let old = made.file("temp/a/old.tmp", 1000);
    let keep = made.file("beside/keep.txt", 5);
    let temp = made.0.join("temp");
    assert_eq!(clean::pile(&temp, SystemTime::now(), Rules::default()).total(), 0, "nothing new is offered");
    let pile = clean::pile(&temp, later(3), Rules::default());
    assert_eq!(pile.total(), 1000);
    let fresh = made.file("temp/late.tmp", 50);
    assert_eq!(clean::clear(&pile, later(3)), 1000);
    assert!(!old.exists() && fresh.exists() && keep.exists() && temp.exists());
}

#[test]
fn nothing_outside_the_place_or_changed_since_is_cleared() {
    let made = Made::new("outside");
    let keep = made.file("beside/keep.txt", 5);
    let changed = made.file("temp/changed.tmp", 10);
    let temp = made.0.join("temp");
    let sly = temp.join("../beside/keep.txt");
    let mut pile = clean::pile(&temp, later(3), Rules::default());
    pile.files.push(Item { path: sly, size: 5, ..Item::default() });
    fs::write(&changed, "now it is longer than it was").unwrap();
    assert_eq!(clean::clear(&pile, later(3)), 0);
    assert!(keep.exists() && changed.exists());
}

#[test]
fn many_files_in_many_folders_all_go_and_are_counted_once() {
    let made = Made::new("many");
    for n in 0..600 { made.file(&format!("temp/{}/{}/{n}.tmp", n % 7, n % 31), 100 + n); }
    let kept = made.file("beside/keep.txt", 5);
    let temp = made.0.join("temp");
    let pile = clean::pile(&temp, later(3), Rules::default());
    let mut names: Vec<_> = pile.files.iter().map(|item| item.path.clone()).collect();
    names.sort();
    names.dedup();
    let whole = (0..600).map(|n| 100 + n).sum::<u64>();
    assert_eq!((names.len(), pile.total(), clean::size(&temp)), (600, whole, whole));
    assert_eq!(clean::clear(&pile, later(3)), whole);
    assert_eq!((clean::size(&temp), kept.exists(), temp.join("3").is_dir()), (0, true, true));
    assert_eq!(clean::clear(&pile, later(3)), 0, "what's gone already frees nothing");
}

#[cfg(windows)]
#[test]
fn only_what_was_agreed_to_goes_whatever_its_name_or_state() {
    use std::os::windows::fs::OpenOptionsExt;
    let made = Made::new("states");
    let temp = made.0.join("temp");
    let (locked, busy, plain) = (made.file("temp/read only.tmp", 10), made.file("temp/in use.tmp", 20), made.file("temp/note", 40));
    let mut only_read = fs::metadata(&locked).unwrap().permissions();
    only_read.set_readonly(true);
    fs::set_permissions(&locked, only_read).unwrap();
    // This one can only be made, and asked for, with its place written out in full.
    let dotted = temp.canonicalize().unwrap().join("note.");
    fs::File::create(&dotted).unwrap().set_len(80).unwrap();
    let mut pile = clean::pile(&temp, later(3), Rules::default());
    assert_eq!(pile.total(), 150);
    // Not every drive lets go of one like that. It's the same here as anywhere.
    let lets_go = { let other = made.file("beside/read only.tmp", 10); fs::set_permissions(&other, fs::metadata(&locked).unwrap().permissions()).unwrap(); fs::remove_file(other).is_ok() };
    pile.files.retain(|item| item.path != plain);
    let held = fs::File::options().read(true).share_mode(1).open(&busy).unwrap();
    assert_eq!(clean::clear(&pile, later(3)), if lets_go { 90 } else { 80 });
    assert_eq!([locked.exists(), busy.exists(), plain.exists(), dotted.exists()], [!lets_go, true, true, false]);
    drop(held);
}

#[cfg(windows)]
#[test]
fn a_folder_that_became_a_link_since_leads_nowhere() {
    let made = Made::new("became");
    let (keep, inside) = (made.file("beside/same.tmp", 10), made.file("temp/a/same.tmp", 10));
    let pile = clean::pile(&made.0.join("temp"), later(3), Rules::default());
    assert_eq!(pile.total(), 10);
    fs::remove_file(&inside).unwrap();
    fs::remove_dir(made.0.join("temp/a")).unwrap();
    let made_it = std::os::windows::fs::symlink_dir(made.0.join("beside"), made.0.join("temp/a")).is_ok()
        || std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(made.0.join("temp").join("a")).arg(made.0.join("beside")).status().is_ok_and(|end| end.success());
    if !(made_it && inside.exists()) {
        // Wine can't make one.
        assert!(std::env::var_os("WINEPREFIX").is_some(), "there's no link to try it with");
        return;
    }
    assert_eq!(clean::clear(&pile, later(3)), 0);
    assert!(keep.exists());
    assert!(clean::pile(&made.0.join("temp"), later(3), Rules::default()).files.is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_temp_is_left_alone() {
    let made = Made::new("link");
    let keep = made.file("beside/keep.txt", 5);
    fs::create_dir_all(made.0.join("temp")).unwrap();
    std::os::unix::fs::symlink(made.0.join("beside"), made.0.join("temp/way-out")).unwrap();
    let pile = clean::pile(&made.0.join("temp"), later(3), Rules::default());
    assert!(pile.files.is_empty());
    assert!(Path::exists(&keep));
}

#[test]
fn start_up_lines() {
    for (line, program) in [
        (r#""C:\Program Files\Orbiter\orbiter.exe" --quiet"#, r"C:\Program Files\Orbiter\orbiter.exe"),
        (r"C:\Program Files\Kart Club\kart.exe /background", r"C:\Program Files\Kart Club\kart.exe"),
        (r"C:\a.exe.old\Blade.EXE", r"C:\a.exe.old\Blade.EXE"),
        ("rundll32 thing.dll", "rundll32"),
        ("", ""),
    ] { assert_eq!(startup::program(line), program) }
}

#[test]
fn on_and_off_the_way_windows_writes_it() {
    assert!(startup::is_on(None) && startup::is_on(Some(&[])) && startup::is_on(Some(&[2, 0])) && startup::is_on(Some(&[6])));
    assert!(!startup::is_on(Some(&[3, 0])) && !startup::is_on(Some(&[7])));
    for on in [true, false] { assert_eq!(startup::is_on(Some(&startup::remember(on, 1))), on) }
}

#[test]
fn heavy_or_light() {
    assert_eq!([50, 400, 1200].map(startup::weight), [Weight::Light, Weight::Medium, Weight::Heavy]);
    // Hours later it says nothing about starting any more.
    assert_eq!([90_000, 3 * 3_600_000].map(|since| startup::measured(60_000, since)), [Some(Weight::Heavy), None]);
    assert_eq!([20 << 20, 100 << 20, 600 << 20].map(startup::guess), [Weight::Light, Weight::Medium, Weight::Heavy]);
}

#[test]
fn the_map_is_full_and_nothing_overlaps() {
    for sizes in [vec![388, 124, 96, 62, 41, 31], vec![1], vec![1000, 1, 1, 1], vec![5; 12]] {
        let tiles = tidy::map::squares(&sizes, 628.0, 408.0);
        assert_eq!(tiles.len(), sizes.len());
        assert!((tiles.iter().map(|t| t[2] * t[3]).sum::<f32>() - 628.0 * 408.0).abs() < 50.0);
        for (i, a) in tiles.iter().enumerate() {
            assert!(a[0] >= -0.1 && a[1] >= -0.1 && a[0] + a[2] <= 628.1 && a[1] + a[3] <= 408.1 && a[2].min(a[3]) > 20.0, "{sizes:?} {a:?}");
            for b in &tiles[i + 1..] {
                let over = |at: usize| (a[at] + a[at + 2]).min(b[at] + b[at + 2]) - a[at].max(b[at]);
                assert!(over(0) < 0.1 || over(1) < 0.1);
            }
        }
    }
}

#[test]
fn only_ones_own_things_can_be_removed() {
    use tidy::tiles::may_remove;
    let yes = |p: &str| may_remove(&p.split('/').map(str::to_owned).collect::<Vec<_>>());
    for p in ["Users/sam/Videos/holiday.mkv", "Users/sam/Documents/old", "Users/sam/Downloads/x.zip", "Backups/2019", "clip.mkv"] { assert!(yes(p), "{p}") }
    for p in ["", "Users", "Users/sam", "Users/sam/Videos", "Users/sam/AppData/Local/x", "Users/sam/.ssh/key", "Windows/System32", "Program Files/x", "pagefile.sys", "$Recycle.Bin/x",
        "ProgramData/x", "SteamLibrary/steamapps/common/Orbiter", "Backups", "Users/sam/OneDrive", "Users/sam/OneDrive/Documents", "SteamLibrary/steamapps",
        "Tidy Backup/Pictures", "Users/sam/OneDrive/Tidy Backup", "Users/sam/Documents/Cloud/tidy backup/PC/Work/Newest/plan.pdf"] { assert!(!yes(p), "{p}") }
}

#[test]
fn folders_are_drawn_inside_folders() {
    use tidy::{nest::{Root, Thing, blocks, within}, scan::Drive};
    let mut list: Vec<(String, u64)> = (1..400u64).map(|nth| (format!("Users/sam/Pictures/{}/{nth}.jpg", nth % 9), (nth % 50 + 1) << 20)).collect();
    list.extend([("Users/sam/Videos/a.mkv", 30 << 30), ("Users/sam/Videos/Old/b.mkv", 9 << 30), ("Program Files (x86)/Steam/steamapps/common/Orbiter/x.pak", 60 << 30), ("Program Files (x86)/Steam/steamapps/common/Kart/y.pak", 8 << 30)].map(|(place, size)| (place.to_owned(), size)));
    let drive = Drive::of(&list.iter().map(|(place, size)| (place.as_str(), *size)).collect::<Vec<_>>());
    let games: std::collections::HashSet<usize> = drive.games().into_iter().collect();
    let at = |place: &str| drive.find(&place.split('/').map(str::to_owned).collect::<Vec<_>>()).unwrap();
    for (root, wide, high) in [(Root::Folder(0), 310.0, 416.0), (Root::Folder(at("Users/sam")), 620.0, 416.0), (Root::Kind(Kind::Games), 310.0, 416.0), (Root::Folder(at("Users/sam/Pictures")), 90.0, 50.0)] {
        let all = blocks(&drive, &games, root, wide, high);
        let inside = |a: [f32; 4], b: [f32; 4]| a[0] >= b[0] - 0.1 && a[1] >= b[1] - 0.1 && a[0] + a[2] <= b[0] + b[2] + 0.1 && a[1] + a[3] <= b[1] + b[3] + 0.1;
        assert!(!all.is_empty() && all.iter().all(|block| inside(block.place, [0.0, 0.0, wide, high])), "{root:?}");
        for (nth, a) in all.iter().enumerate() {
            for b in &all[nth + 1..] {
                let over = |at: usize| (a.place[at] + a.place[at + 2]).min(b.place[at] + b.place[at + 2]) - a.place[at].max(b.place[at]);
                // Either one is in the other's frame, or they don't touch.
                assert!(over(0) < 0.1 || over(1) < 0.1 || a.frame.is_some() && b.deep > a.deep && inside(b.place, a.place), "{root:?}: {a:?} {b:?}");
            }
        }
        // A game is closed unless it's what's looked into.
        assert!(all.iter().all(|block| !matches!(block.what, Thing::Folder(at) if games.contains(&at)) || block.frame.is_none()));
    }
    // Folders that hold only one other aren't drawn around each other, the games are right in the first.
    let all = blocks(&drive, &games, Root::Folder(0), 620.0, 416.0);
    assert!(all.iter().any(|block| block.what == Thing::Folder(at("Program Files (x86)/Steam/steamapps/common/Orbiter")) && block.deep == 1));
    // Together they're always the whole.
    for place in ["Users/sam", "Users/sam/Pictures/3", "Users/sam/Videos"] {
        assert_eq!(within(&drive, Root::Folder(at(place))).iter().map(|(_, size, _)| size).sum::<u64>(), drive.folders[at(place)].total(), "{place}");
    }
    let found = within(&drive, Root::Kind(Kind::Videos));
    assert_eq!(found[0].0, Thing::Folder(at("Users/sam/Videos")));
    assert!(within(&Drive::of(&[]), Root::Folder(0)).is_empty() && blocks(&Drive::of(&[]), &games, Root::Kind(Kind::Photos), 310.0, 416.0).is_empty());
}

#[test]
fn steam_games_are_known_and_leftovers_found() {
    let made = Made::new("steam");
    fs::create_dir_all(made.0.join("steamapps/common/Orbiter")).unwrap();
    made.file("steamapps/common/Gone/left.bin", 2000);
    made.file("steamapps/common/Steamworks Shared/x.bin", 2000);
    fs::write(made.0.join("steamapps/appmanifest_102.acf"), "\"AppState\"\n{\n\"appid\" \"102\"\n\"name\" \"Orbiter\"\n\"installdir\" \"orbiter\"\n\"LastPlayed\" \"1798300000\"\n}").unwrap();
    let games = tidy::steam::games(&made.0);
    assert_eq!((games.len(), games[0].app, games[0].last), (1, 102, 1_798_300_000));
    assert_eq!(tidy::steam::leftovers(&made.0), [made.0.join("steamapps/common/Gone")]);
    // A list that can't be read whole says nothing about what's left over.
    fs::write(made.0.join("steamapps/appmanifest_103.acf"), "broken").unwrap();
    assert!(tidy::steam::leftovers(&made.0).is_empty());
}

#[test]
fn a_zip_counts_as_opened_when_its_folder_is_beside_it() {
    let made = Made::new("zips");
    let zip = made.file("one.zip", 100);
    made.file("one/a.txt", 1);
    let other = made.file("two.zip", 100);
    let (old, zips) = clean::downloads(&made.0, later(200), Rules::default());
    let plain = |pile: &clean::Pile| pile.files.iter().map(|item| (item.path.clone(), item.size)).collect::<Vec<_>>();
    assert_eq!(plain(&zips), [(zip, 100)]);
    assert_eq!(plain(&old), [(other, 100)], "a folder is left alone");
    assert!(clean::downloads(&made.0, later(30), Rules::default()).0.files.is_empty());
}

#[test]
fn a_zip_that_was_never_opened_is_no_opened_one() {
    let made = Made::new("unopened");
    // It couldn't be opened, as with a wrong password: there's only an empty folder.
    made.file("one.zip", 100);
    fs::create_dir_all(made.0.join("one")).unwrap();
    // That folder has something else in it, from before the zip got here.
    made.file("two/a.txt", 1);
    std::thread::sleep(Duration::from_millis(1100));
    made.file("two.zip", 100);
    let zips = || clean::downloads(&made.0, later(1), Rules::default()).1.files.into_iter().map(|item| (item.path, item.size)).collect::<Vec<_>>();
    assert_eq!(zips(), []);
    std::thread::sleep(Duration::from_millis(50));
    made.file("one/b.txt", 1);
    assert_eq!(zips(), [(made.0.join("one.zip"), 100)]);
}

#[test]
fn start_up_names_say_which_app_it_is() {
    for (own, key, name) in [
        (Some("Update"), "NightChat", "Night Chat"),
        (Some("https://orbiter.example"), "Orbiter", "Orbiter"),
        (Some("orbiter.com"), "Orbiter Tools", "Orbiter Tools"),
        (Some("Kart Club"), "kart_x", "Kart Club"),
        (None, "SecurityHealth", "Windows Security"),
        (None, "BrowserAutoLaunch_0123456789ABCDEF0123", "Browser Auto Launch"),
        (None, "iTunesHelper", "iTunes Helper"),
    ] { assert_eq!(startup::name(own, key), name) }
}

#[test]
fn the_app_behind_an_updater() {
    assert_eq!(startup::started_by(r#""C:\x\Update.exe" --processStart Chat.exe --quiet"#), Some("Chat.exe"));
    assert_eq!(startup::started_by(r#"C:\x\Update.exe --processStart "Night Chat.exe""#), Some("Night Chat.exe"));
    assert_eq!(startup::started_by(r"C:\x\Update.exe --processStart ..\..\y.exe"), None);
    assert_eq!(startup::started_by(r"C:\x\chat.exe"), None);
}

#[test]
fn store_apps() {
    let manifest = r#"<Package><Applications>
        <Application Id="Main" Executable="a.exe"><Extensions><desktop:StartupTask TaskId="First" Enabled="true"/></Extensions></Application>
        <Application Executable="b.exe" Id="Other"><uap5:StartupTask TaskId="Second"/></Application></Applications></Package>"#;
    assert_eq!(startup::store_app(manifest, "First").as_deref(), Some("Main"));
    assert_eq!(startup::store_app(manifest, "Second").as_deref(), Some("Other"));
    assert_eq!(startup::store_app(manifest, "Third"), None);
    assert_eq!(startup::family("Sam.Chat_1.2.3.0_x64__abc123").as_deref(), Some("Sam.Chat_abc123"));
    assert_eq!(startup::family("Sam.Chat_1.2.3.0_neutral_split.scale-100_abc123"), None);
    assert_eq!([0, 1, 2, 3, 4, 9].map(startup::store_is_on), [Some(false), Some(false), Some(true), Some(false), Some(true), None]);
}

#[test]
fn how_long_things_are_left_alone() {
    let made = Made::new("rules");
    made.file("temp/a.tmp", 10);
    let (temp, week) = (made.0.join("temp"), Rules::days(7, 180));
    assert_eq!(clean::pile(&temp, later(3), week).total(), 0);
    let pile = clean::pile(&temp, later(8), week);
    assert_eq!(pile.total(), 10);
    assert_eq!(clean::clear(&pile, later(3)), 0, "the same rule holds when it's cleared");
    assert_eq!(clean::pile(&temp, later(1), Rules::days(0, 0)).total(), 0, "never less than two days");
    assert!(clean::downloads(&temp, later(20), Rules::days(0, 0)).0.files.is_empty());
}

#[test]
fn settings_from_an_older_version_still_load() {
    use tidy::prefs::Prefs;
    let made = Made::new("prefs");
    let at = made.0.join("settings.json");
    fs::write(&at, r#"{"anchor":[5,6],"weights":{"Mine/y":"Heavy","Mine/z":"Heavy"},"weighed":{"Mine/x":"Heavy"}}"#).unwrap();
    let mut prefs = Prefs::load(&at);
    assert_eq!((prefs.anchor, prefs.rest_days, prefs.keep_maps, prefs.watches()), (Some((5, 6)), 2, true, false));
    (prefs.full_at, prefs.still) = (10, true);
    prefs.save(&at).unwrap();
    assert_eq!(Prefs::load(&at), prefs);
    prefs.reset();
    assert!(prefs.full_at == 0 && !prefs.still && prefs.anchor.is_some() && prefs.weights.len() == 1);
}

#[test]
fn the_same_name_twice_is_told_apart() {
    use startup::{Place, Start};
    let one = |place, key: &str, name: &str| Start { place, key: key.into(), name: name.into(), on: true, weight: None, picture: None };
    let mut all = [one(Place::Mine, "CloudDrive", "Sam CloudDrive"), one(Place::Mine, "CloudDriveSetup", "Sam CloudDrive"), one(Place::Mine, "Chat", "Chat"), one(Place::Store, "Sam.Chat_x\\Task", "Chat"), one(Place::Old, "Kart_1", "Kart Club")];
    startup::tell_apart(&mut all);
    assert_eq!(all.map(|start| start.name), ["Sam CloudDrive", "Cloud Drive Setup", "Chat", "Chat (Store)", "Kart Club"]);
}

#[test]
fn a_game_that_steam_has_is_never_left_over() {
    let made = Made::new("not-left");
    let list = |app: u32, folder: &str| fs::write(made.0.join(format!("steamapps/appmanifest_{app}.acf")), format!("\"AppState\"\n{{\n\"appid\" \"{app}\"\n\"name\" \"Game {app}\"\n\"installdir\" \"{folder}\"\n}}")).unwrap();
    for folder in ["Orbiter/Base", "Ridgeline", "Steam Controller Configs/7", "steamworks shared", "Gone"] { made.file(&format!("steamapps/common/{folder}/x.bin"), 2000); }
    list(102, "Orbiter\\\\Base");
    list(103, "ridgeline/");
    assert_eq!(tidy::steam::leftovers(&made.0), [made.0.join("steamapps/common/Gone")]);
    // One without its folder could be about any of them.
    list(104, "");
    assert!(tidy::steam::leftovers(&made.0).is_empty());
}

#[test]
fn one_broken_list_does_not_hide_the_other_games() {
    let made = Made::new("broken-list");
    fs::create_dir_all(made.0.join("steamapps")).unwrap();
    fs::write(made.0.join("steamapps/appmanifest_1.acf"), [0; 200]).unwrap();
    fs::write(made.0.join("steamapps/appmanifest_2.acf"), r#""AppState" { "appid" "2" "name" "Orbiter" "installdir" "Orbiter" }"#).unwrap();
    assert_eq!(tidy::steam::games(&made.0).iter().map(|game| game.app).collect::<Vec<_>>(), [2]);
}

#[test]
fn what_changed_since_it_was_agreed_to_stays() {
    let made = Made::new("still");
    let zip = made.file("one.zip", 100);
    made.file("one/a.txt", 1);
    let (old, other) = (made.file("old.iso", 70), made.file("other.iso", 70));
    let look = || { let (old, zips) = clean::downloads(&made.0, later(200), Rules::default()); [[old], [zips]] };
    let agreed = look();
    // In which order they come is up to the disk.
    let still = || {
        let now = look();
        [0, 1].map(|kind| {
            let mut all: Vec<_> = clean::still(&agreed[kind], &now[kind]).into_iter().map(|item| (item.path, item.size)).collect();
            all.sort();
            all
        })
    };
    assert_eq!(still(), [vec![(old.clone(), 70), (other.clone(), 70)], vec![(zip, 100)]]);
    // The folder that made the zip one too many is gone, and one of the old ones was written to.
    fs::remove_dir_all(made.0.join("one")).unwrap();
    fs::write(&old, "used again").unwrap();
    assert_eq!(still(), [vec![(other, 70)], vec![]]);
}

#[test]
fn names_that_windows_takes_for_others_are_left_alone() {
    for (path, meant) in [("C:/x/report.txt", true), ("C:/x/report", true), ("C:/x/report.", false), ("C:/x/report ", false), ("C:/x./report", false), ("C:/x/../report", false)] { assert_eq!(clean::is_meant(Path::new(path)), meant, "{path}") }
}

#[test]
fn copies_that_share_their_files_are_counted_once() {
    let made = Made::new("shared");
    let first = made.file("Tidy Backup/Pictures/2026-12-01 10.00.00/Pictures/cat.jpg", 70 << 20);
    let own = made.file("Other/cat.jpg", 5 << 20);
    fs::create_dir_all(made.0.join("Tidy Backup/Pictures/2026-12-02 10.00.00/Pictures")).unwrap();
    fs::hard_link(&first, made.0.join("Tidy Backup/Pictures/2026-12-02 10.00.00/Pictures/cat.jpg")).unwrap();
    made.file("Tidy Backup/Pictures/2026-12-02 10.00.00/Pictures/dog.jpg", 9 << 20);
    for helpers in [1, 8] { assert_eq!(scan::drive(&made.0, helpers, &Progress::default()).unwrap().folders[0].total() >> 20, 84) }
    assert!(own.exists());
}

#[test]
fn a_broken_file_with_settings_is_not_lost() {
    use tidy::prefs::Prefs;
    let made = Made::new("broken-prefs");
    let at = made.0.join("settings.json");
    fs::write(&at, r#"{"rest_days":30,"speed":"Warp"}"#).unwrap();
    let prefs = Prefs::load(&at);
    prefs.save(&at).unwrap();
    assert!(fs::read_to_string(made.0.join("settings.json.broken")).unwrap().contains("Warp"));
    // Nothing there yet is no reason for one.
    assert!(Prefs::load(&made.0.join("none.json")) == Prefs::default() && !made.0.join("none.json.broken").exists());
}

/// A virus scanner has it open just as the PC starts. The next save would then write what it came with over everything.
#[cfg(windows)]
#[test]
fn settings_that_are_in_use_for_a_moment_are_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let made = Made::new("busy-prefs");
    let at = made.0.join("settings.json");
    fs::write(&at, r#"{"rest_days":30}"#).unwrap();
    let held = fs::File::options().read(true).share_mode(0).open(&at).unwrap();
    let scanner = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(80)); drop(held) });
    assert_eq!(tidy::prefs::Prefs::load(&at).rest_days, 30);
    scanner.join().unwrap();
}

/// Other systems and some programs make folders with a dot or a space at the end. Windows itself leaves that out when it's asked for one.
#[cfg(windows)]
#[test]
fn a_folder_with_a_dot_at_its_end_is_not_the_one_without() {
    let made = Made::new("dots");
    made.file("music/song.mp3", 20 << 20);
    let odd = PathBuf::from(format!(r"\\?\{}\music.", made.0.to_string_lossy()));
    fs::create_dir_all(odd.join("old ").join("in")).unwrap();
    fs::File::create(odd.join("other.mp3")).unwrap().set_len(50 << 20).unwrap();
    fs::File::create(odd.join("old ").join("in").join("third.mp3")).unwrap().set_len(9 << 20).unwrap();
    let drive = scan::drive(&made.0, 2, &Progress::default());
    fs::remove_dir_all(&odd).unwrap();
    let drive = drive.unwrap();
    assert_eq!((drive.folders[0].total() >> 20, drive.folders[0].many, drive.shut), (79, 3, 0));
}
