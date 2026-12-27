//! Writes every sound to a folder: `cargo run -p popup --example sounds -- <folder>`

use popup::sound::Sound;

fn main() -> std::io::Result<()> {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder to put them in"));
    std::fs::create_dir_all(&folder)?;
    for sound in [Sound::Open, Sound::Page, Sound::Tick, Sound::Done, Sound::No] {
        std::fs::write(folder.join(format!("{sound:?}.wav").to_lowercase()), sound.wave(0.8))?;
    }
    Ok(())
}
