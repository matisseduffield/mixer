//! Everything about sound that can be tested without a window. Only `sound` talks to Windows.

pub mod ask;
pub mod chime;
pub mod drawing;
#[cfg(windows)]
pub mod icon;
#[cfg(target_os = "linux")]
#[path = "linux/icon.rs"]
pub mod icon;
pub mod keep;
pub mod logos;
pub mod mix;
#[cfg(windows)]
pub mod sonar;
#[cfg(target_os = "linux")]
#[path = "linux/sonar.rs"]
pub mod sonar;
#[cfg(windows)]
pub mod sound;
#[cfg(target_os = "linux")]
#[path = "linux/sound.rs"]
pub mod sound;

pub const NAME: &str = "Mixer";
