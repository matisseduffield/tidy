//! Locking something to this person on this computer, as Windows' own function does it. The key is in the keyring of the desktop, which
//! opens when someone signs in. Without a keyring nothing is locked, and then nothing that's secret may be written down: a key lying
//! beside what it opens would be no lock.

use chacha20poly1305::{XChaCha20Poly1305, XNonce, aead::{Aead, KeyInit, Payload}};
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
use zbus::{blocking::{Connection, Proxy}, zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value}};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8] = b"KEYRING1";
const SERVICE: &str = "org.freedesktop.secrets";

static KEY: Mutex<Option<Zeroizing<[u8; 32]>>> = Mutex::new(None);
static REFUSED: Mutex<Option<Instant>> = Mutex::new(None);

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut room = [0u8; N];
    let got = unsafe { libc::getrandom(room.as_mut_ptr().cast(), N, 0) };
    (got == N as isize).then_some(room)
}

/// The desktop's own question for the password of a keyring that's still shut. True once it was answered.
fn ask(bus: &Connection, prompt: &ObjectPath) -> zbus::Result<bool> {
    if prompt.as_str() == "/" { return Ok(true) }
    let prompt = Proxy::new(bus, SERVICE, prompt.to_owned(), "org.freedesktop.Secret.Prompt")?;
    let mut answers = prompt.receive_signal("Completed")?;
    prompt.call_method("Prompt", &(""))?;
    let Some(answer) = answers.next() else { return Ok(false) };
    let (dismissed, _): (bool, OwnedValue) = answer.body().deserialize()?;
    Ok(!dismissed)
}

type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// One of the apps at a time: two of them starting together would both have the desktop ask for a password, and make a key each.
fn in_turn() -> Option<std::fs::File> {
    let place = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("taskbar-apps.keyring");
    let file = std::fs::File::create(place).ok()?;
    file.lock().ok()?;
    Some(file)
}

fn from_keyring() -> zbus::Result<Option<Zeroizing<[u8; 32]>>> {
    let _turn = in_turn();
    let bus = Connection::session()?;
    let service = Proxy::new(&bus, SERVICE, "/org/freedesktop/secrets", "org.freedesktop.Secret.Service")?;
    let (_, session): (OwnedValue, OwnedObjectPath) = service.call("OpenSession", &("plain", Value::from("")))?;
    let about = HashMap::from([("application", "cc.taskbar"), ("for", "this computer")]);
    let read = |item: &OwnedObjectPath| -> zbus::Result<Option<Zeroizing<[u8; 32]>>> {
        let item = Proxy::new(&bus, SERVICE, item.clone(), "org.freedesktop.Secret.Item")?;
        let (_, _, mut value, _): Secret = item.call("GetSecret", &(&session,))?;
        let key = <[u8; 32]>::try_from(value.as_slice()).ok().map(Zeroizing::new);
        value.zeroize();
        Ok(key)
    };
    let (open, shut): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service.call("SearchItems", &(&about,))?;
    if let Some(item) = open.first() { return read(item) }
    if let Some(item) = shut.first() {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(vec![item],))?;
        // Never a new one in its place: what the old one locked would be lost.
        return if ask(&bus, &prompt)? { read(item) } else { Ok(None) };
    }
    let usual = || service.call::<_, _, OwnedObjectPath>("ReadAlias", &("default",));
    let mut place = usual()?;
    if place.as_str() == "/" {
        let all: Vec<OwnedObjectPath> = service.get_property("Collections")?;
        if let Some(login) = all.into_iter().find(|one| one.as_str().ends_with("/login")) {
            place = login;
        } else {
            // Someone whose computer signs in by itself may have none yet. The desktop asks them for a password for it.
            let named: HashMap<&str, Value> = HashMap::from([("org.freedesktop.Secret.Collection.Label", Value::from("Login"))]);
            let (made, prompt): (OwnedObjectPath, OwnedObjectPath) = service.call("CreateCollection", &(named, "default"))?;
            if !ask(&bus, &prompt)? { return Ok(None) }
            place = if made.as_str() == "/" { usual()? } else { made };
            if place.as_str() == "/" { return Ok(None) }
        }
    }
    let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(vec![&place],))?;
    if !ask(&bus, &prompt)? { return Ok(None) }
    let Some(key) = random::<32>().map(Zeroizing::new) else { return Ok(None) };
    let collection = Proxy::new(&bus, SERVICE, place, "org.freedesktop.Secret.Collection")?;
    let named: HashMap<&str, Value> = HashMap::from([("org.freedesktop.Secret.Item.Label", Value::from("The small taskbar apps")), ("org.freedesktop.Secret.Item.Attributes", Value::from(about))]);
    let (item, prompt): (OwnedObjectPath, OwnedObjectPath) = collection.call("CreateItem", &(named, (&session, Vec::<u8>::new(), key.to_vec(), "application/octet-stream"), false))?;
    if !ask(&bus, &prompt)? || item.as_str() == "/" { return Ok(None) }
    // Only once it's really there is it used. Another of the apps may have been first.
    let (open, _): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service.call("SearchItems", &(&about_again(),))?;
    open.iter().min_by_key(|item| item.as_str().to_owned()).map_or(Ok(None), |item| read(item))
}

fn about_again() -> HashMap<&'static str, &'static str> { HashMap::from([("application", "cc.taskbar"), ("for", "this computer")]) }

fn with_key<T>(use_it: impl FnOnce(&[u8; 32]) -> Option<T>) -> Option<T> {
    let mut key = KEY.lock().unwrap();
    if key.is_none() {
        // Someone who just said no isn't asked again right away.
        let mut refused = REFUSED.lock().unwrap();
        if refused.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) { return None }
        *key = if crate::desk::is_real() { from_keyring().ok().flatten() } else { Some(Zeroizing::new([7; 32])) };
        if key.is_none() { *refused = Some(Instant::now()) }
    }
    use_it(key.as_deref()?)
}

/// `word` has to be the same when it's opened, and may be empty.
pub fn lock(word: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    let once = random::<24>()?;
    let made = with_key(|key| XChaCha20Poly1305::new(key.into()).encrypt(&XNonce::from(once), Payload { msg: plain, aad: word }).ok())?;
    Some([MAGIC, &once, &made].concat())
}

pub fn unlock(word: &[u8], locked: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (once, made) = locked.strip_prefix(MAGIC)?.split_at_checked(24)?;
    let once = <[u8; 24]>::try_from(once).ok()?;
    with_key(|key| XChaCha20Poly1305::new(key.into()).decrypt(&XNonce::from(once), Payload { msg: made, aad: word }).ok()).map(Zeroizing::new)
}

/// Whether there's a keyring at all.
pub fn works() -> bool { with_key(|_| Some(())).is_some() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_locked_opens_again_and_nothing_else_does() {
        let locked = lock(b"", b"word").unwrap();
        assert!(locked.windows(4).all(|part| part != b"word"));
        assert_ne!(locked, lock(b"", b"word").unwrap(), "never the same twice");
        assert_eq!(unlock(b"", &locked).unwrap()[..], b"word"[..]);
        assert!(unlock(b"another", &locked).is_none() && unlock(b"", b"word").is_none());
        let mut bent = locked.clone();
        *bent.last_mut().unwrap() ^= 1;
        assert!(unlock(b"", &bent).is_none());
    }
}
