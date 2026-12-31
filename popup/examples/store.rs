//! Does what the apps do that's different inside a package, and says what came of it. For running in one: see store/try.ps1.
use popup::{platform, store::{self, Value}};

const KEY: &str = r"Software\Made up";

fn main() {
    let mut says = String::new();
    let mut say = |what: String| says += &(what + "\n");
    platform::call_it(Box::leak(std::env::args().nth(2).expect("the app's name").into_boxed_str()));
    say(format!("from the Store: {}", store::from_store()));
    say(format!("came along: {}", store::came_along()));
    let begun = std::time::Instant::now();
    say(format!("at first: {}", platform::starts_with_windows()));
    say(format!("asking took {} ms", begun.elapsed().as_millis()));
    for on in [true, false] {
        say(format!("switched {on}: {:?}, and now {}", platform::set_starts_with_windows(on), platform::starts_with_windows()));
    }
    let folder = platform::data_folder();
    std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join("store.txt"), "here")).unwrap();
    say(format!("others find it: {}", store::really(&folder).display()));

    // The real registry, and a folder that stays.
    let begun = std::time::Instant::now();
    for (name, value) in [("A number", Value::Number(4_000_000_000)), ("Some \"words\" 100%", Value::Words("Käthe & Co")), ("Bytes", Value::Bytes(&[3, 0, 255])), ("Goes again", Value::Number(1))] {
        say(format!("wrote {name}: {}", store::write_outside(KEY, name, &value)));
    }
    say(format!("four took {} ms", begun.elapsed().as_millis()));
    say(format!("forgot: {:?}, and again {:?}", store::forget_outside(KEY, "Goes again"), store::forget_outside(KEY, "Goes again")));
    let kept = folder.with_file_name("Made up & 100% kept");
    store::keep_folder(&kept);
    say(format!("kept: {:?}", std::fs::write(kept.join("here.txt"), "here")));

    // Another copy of the app, as some have a part of the work done by one.
    let program = std::env::args().nth(3).expect("the app itself");
    say(format!("another copy: {:?}", std::process::Command::new(program).arg("--quit").status().map_err(|why| why.to_string())));

    // What somebody else left behind.
    for home in ["LOCALAPPDATA", "TEMP"] {
        let old = std::path::Path::new(&std::env::var_os(home).unwrap()).join("Left by another").join("old.txt");
        say(format!("removed in {home}: {:?}", std::fs::remove_file(old)));
    }
    std::fs::write(std::env::args().nth(1).expect("a file to write to"), says).unwrap();
}
