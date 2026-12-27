//! Everything about sound that can be tested without a window. Only `sound` talks to Windows.

pub mod chime;
pub mod drawing;
pub mod icon;
pub mod keep;
pub mod logos;
pub mod mix;
pub mod sonar;
pub mod sound;

pub const NAME: &str = "Mixer";
