//! `chimes <folder>` writes the small sounds as files, to listen to or to put under a film.
use mixer::chime::Chime;
fn main() -> std::io::Result<()> {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    for (name, chime) in [("swap", Chime::Swap), ("mute", Chime::Mute), ("unmute", Chime::Unmute), ("level", Chime::Level)] {
        std::fs::write(folder.join(format!("{name}.wav")), chime.wave(0.4))?;
    }
    Ok(())
}
