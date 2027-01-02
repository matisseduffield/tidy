use super::{root::taken, *};
use crate::{Release, Version, newer, open, release::unhex, seal};
use aws_lc_rs::{rand::SystemRandom, signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair}};
use std::io::{Read, Write};

/// A key that's nowhere but in here.
struct Passing(EcdsaKeyPair);

impl Passing {
    fn new() -> Self {
        let way = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let whole = EcdsaKeyPair::generate_pkcs8(way, &SystemRandom::new()).unwrap();
        Self(EcdsaKeyPair::from_pkcs8(way, whole.as_ref()).unwrap())
    }

    fn public(&self) -> [u8; 64] {
        self.0.public_key().as_ref()[1..].try_into().unwrap()
    }

    /// `seal` hands out the sum, as Windows signs that, and this signs words. So they're put together here as `seal` does it.
    fn seal(&self, app: &str, version: Version, program: &[u8]) -> String {
        let text = seal(app, version, program, &["Smoother\nsliders".into(), "b".repeat(200), "c".into(), "d".into()], |_| Ok([0; 64])).unwrap();
        let body = text.splitn(3, '\n').nth(2).unwrap();
        let signature = self.0.sign(&SystemRandom::new(), format!("renew 1\n{body}").as_bytes()).unwrap();
        format!("renew 1\n{}\n{body}", crate::release::hex(signature.as_ref()))
    }
}

#[test]
fn a_sum_is_the_usual_one() {
    assert_eq!(crate::release::hex(&sum(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

/// The same one that Windows is tried with. It was made with OpenSSL.
#[test]
fn a_signature_from_somewhere_else_is_understood() {
    let known = |text: &str| -> [u8; 64] { unhex(text.trim()).unwrap().try_into().unwrap() };
    let (key, signature) = (known(include_str!("../../tests/key.txt")), known(include_str!("../../tests/signature.txt")));
    assert!(is_signed(&key, b"made up", &signature));
    assert!(!is_signed(&key, b"made up.", &signature));
    assert!(!is_signed(&key, b"made up", &[0; 64]) && !is_signed(&[0; 64], b"made up", &signature) && !is_signed(&[255; 64], b"made up", &signature));
}

#[test]
fn only_what_was_signed_for_this_app_counts() {
    let (ours, theirs) = (Passing::new(), Passing::new());
    let program = b"made up";
    let name = signed_for("Mixer", false);
    let text = ours.seal(&name, Version(0, 4, 0), program);
    let release = open(&text, &name, &[theirs.public(), ours.public()]).unwrap();
    assert_eq!((release.version, release.size, release.news[0].as_str(), release.news[1].len(), release.news.len()), (Version(0, 4, 0), 7, "Smoothersliders", 60, 3));
    assert!(release.fits(program).is_ok() && release.fits(b"made uP").is_err() && release.fits(b"made up ").is_err());
    assert!(open(&text, &name, &[]).is_err(), "without a key nothing is trusted");
    assert!(open(&text, &name, &[theirs.public()]).is_err());
    for other in ["Mixer", "Stash for Linux", "Mixer for Linux, deb"] {
        assert!(open(&text, other, &[ours.public()]).is_err(), "it isn't for {other}");
    }
    // Any one letter that's changed, wherever it is.
    for at in 0..text.len() {
        let mut bytes = text.clone().into_bytes();
        bytes[at] ^= 1;
        let changed = String::from_utf8(bytes).unwrap();
        assert!(open(&changed, &name, &[ours.public()]).is_err(), "{at}: {changed}");
    }
    for odd in ["", "renew 1", "renew 1\n", "renew 1\n\n", "renew 2\n00\n{}", &format!("{text} ")] {
        assert!(open(odd, &name, &[ours.public()]).is_err());
    }
}

#[test]
fn versions_go_up_by_number_and_never_down() {
    let release = |version| Release { version: Version::read(version).unwrap(), size: 0, sum: [0; 32], news: vec![] };
    assert!(newer(&release("0.10.0"), "0.9.9") && newer(&release("1.0.0"), "0.10.4"));
    assert!(!newer(&release("0.3.2"), "0.3.2") && !newer(&release("0.3.1"), "0.3.2") && !newer(&release("9.0.0"), "odd"));
    for odd in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "1. 2.3", "../1.2.3", "1.2.99999999999"] {
        assert_eq!(Version::read(odd), None, "{odd}");
    }
}

/// What the administrator's part is handed can come from any program this person runs.
#[test]
fn the_administrators_part_takes_only_a_signed_package_of_its_own_app_that_isnt_older() {
    let (ours, theirs) = (Passing::new(), Passing::new());
    let package = b"made up package".to_vec();
    let handed = |text: &str, package: &[u8]| [format!("{}\n{text}", text.len()).as_bytes(), package].concat();
    let take = |all: Vec<u8>, here| taken("Mixer", &mut &all[..], &[ours.public()], here);
    let right = signed_for("Mixer", true);
    let text = ours.seal(&right, Version(0, 4, 0), &package);
    let here = Some(Version(0, 3, 9));
    assert_eq!(take(handed(&text, &package), here).unwrap(), (Version(0, 4, 0), package.clone()));
    // What comes after it is left alone: that's the answer whether it works.
    assert!(take(handed(&text, &[&package[..], b"keep\n"].concat()), here).is_ok());
    assert!(take(handed(&text, &package), Some(Version(0, 4, 0))).is_ok(), "the same one again");
    assert!(take(handed(&text, &package), Some(Version(0, 4, 1))).unwrap_err().contains("newer"));
    assert!(take(handed(&text, b"made up packagE"), here).is_err() && take(handed(&text, b"made up"), here).is_err());
    assert!(take(handed(&theirs.seal(&right, Version(0, 4, 0), &package), &package), here).is_err(), "signed by someone else");
    for name in ["Mixer", "Mixer for Linux", "Stash for Linux, deb"] {
        assert!(take(handed(&ours.seal(name, Version(0, 4, 0), &package), &package), here).is_err(), "{name}");
    }
    for odd in [&b""[..], b"\n", b"-1\nabc", b"99999999999999999999\n", b"16385\n", b"5\nab", b"3\n\xff\xff\xff", b"nothing at all"] {
        assert!(take(odd.to_vec(), here).is_err());
    }
}

#[test]
fn how_it_got_here_is_seen_from_where_it_is() {
    let folder = std::env::temp_dir().join(format!("renew-brought-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("tidy");
    assert_eq!(brought("Tidy", &exe), Brought::Theirs, "there's no program");
    fs::write(&exe, "").unwrap();
    assert_eq!(brought("Tidy", &exe), Brought::Unpacked);
    // In the packages' place, but without the part that could put a new one there.
    assert_eq!(brought("Madeup", Path::new("/usr/lib/taskbar-apps/madeup")), Brought::Theirs);
    assert_eq!(brought("Tidy", Path::new("/usr/nowhere/tidy")), Brought::Theirs);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_service_of_an_older_desktop_is_told_from_the_rest() {
    assert!(leaves_with_us("0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-tidy@autostart.service\n"));
    for fine in ["0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-tidy-77.scope\n", "0::/user.slice/user-1000.slice/user@1000.service\n", "0::/user.slice/user-1000.slice/session-2.scope\n", "0::/\n", ""] {
        assert!(!leaves_with_us(fine), "{fine}");
    }
}

/// A server on this computer that answers once.
fn once(answer: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a/b?c", door.local_addr().unwrap());
    let heard = std::thread::spawn(move || {
        let (mut line, _) = door.accept().unwrap();
        let (mut all, mut part) = (Vec::new(), [0; 4096]);
        while !all.windows(4).any(|four| four == b"\r\n\r\n") {
            let many = line.read(&mut part).unwrap();
            all.extend_from_slice(&part[..many]);
        }
        let _ = line.write_all(&answer);
        String::from_utf8(all).unwrap()
    });
    (url, heard)
}

#[test]
fn what_comes_is_whole_and_no_more_than_was_said() {
    let body: Vec<u8> = (0..300_000_u32).map(|n| (n * 7) as u8).collect();
    let answer = |body: &[u8]| [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body].concat();
    let (url, heard) = once(answer(&body));
    let mut came = Vec::new();
    assert_eq!(get("Mixer", &url, 300_000, &mut |part| { came.extend_from_slice(part); true }), Ok(200));
    assert!(came == body);
    let heard = heard.join().unwrap().to_lowercase();
    assert!(heard.starts_with("get /a/b?c http/1.1\r\n") && heard.contains("user-agent: mixer\r\n") && !heard.contains("cookie"), "{heard}");
    let (url, _) = once(answer(&body));
    assert!(get("Mixer", &url, 299_999, &mut |_| true).is_err());
    let (url, _) = once(answer(&body));
    let mut times = 0;
    assert_eq!(get("Mixer", &url, 300_000, &mut |_| { times += 1; false }), Ok(200));
    assert_eq!(times, 1, "it stops when it's told to");
    // Half of it isn't all of it.
    let (url, _) = once([&b"HTTP/1.1 200 OK\r\nContent-Length: 400\r\nConnection: close\r\n\r\n"[..], b"half"].concat());
    assert!(get("Mixer", &url, 400, &mut |_| true).is_err());
}

#[test]
fn a_no_is_a_number_and_an_unsafe_address_is_never_asked() {
    let (url, _) = once(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\nConnection: close\r\n\r\nno.".to_vec());
    assert_eq!(get("Mixer", &url, 9, &mut |_| panic!("that isn't it")), Ok(404));
    for url in ["http://example.com/", "ftp://example.com/", "example.com", "http://127.0.0.1.example.com/"] {
        assert_eq!(get("Mixer", url, 9, &mut |_| true), Err("The connection isn’t safe".into()));
    }
    assert!(get("Mixer", "http://127.0.0.1:9/", 9, &mut |_| true).is_err());
}

#[test]
fn each_kind_is_looked_for_in_its_own_place() {
    let app = |exe: &str| App { name: "Mixer".into(), repo: "somebody/mixer".into(), exe: exe.into(), data: "/nowhere".into(), files: Vec::new() };
    let unpacked = app("/nowhere/Mixer/mixer");
    assert_eq!(unpacked.text_at("https://github.com"), "https://raw.githubusercontent.com/somebody/mixer/main/linux/new/tar.txt");
    assert_eq!(unpacked.text_at("http://127.0.0.1:1"), "http://127.0.0.1:1/somebody/mixer/main/linux/new/tar.txt");
    assert_eq!(unpacked.file_of(Version(1, 2, 3)), ("Mixer 1.2.3-linux.tar.gz".into(), "somebody/mixer/releases/download/linux-v1.2.3/Mixer-1.2.3-linux.tar.gz".into()));
}
