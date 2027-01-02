//! Small sounds for what happens, made here instead of kept in files. They're off until somebody turns them on.

use std::time::Duration;
#[cfg(windows)]
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT};
#[cfg(windows)]
use windows_core::PCWSTR;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chime {
    /// Another output or microphone.
    Swap,
    Mute,
    Unmute,
    /// The volume of everything was let go: this is how loud it is now.
    Level,
}

const RATE: u32 = 44_100;

impl Chime {
    /// When each note begins, how high it is, and how long it takes to die away, in seconds.
    fn notes(self) -> &'static [(f32, f32, f32)] {
        match self {
            Self::Swap => &[(0.0, 659.3, 0.16), (0.075, 987.8, 0.24)],
            Self::Mute => &[(0.0, 587.3, 0.12), (0.065, 392.0, 0.18)],
            Self::Unmute => &[(0.0, 392.0, 0.12), (0.065, 587.3, 0.18)],
            Self::Level => &[(0.0, 784.0, 0.14)],
        }
    }

    /// A whole sound file. `loud` goes from 0 to 1.
    pub fn wave(self, loud: f32) -> Vec<u8> {
        // An output that was asleep swallows the first bit.
        let before = 0.05;
        let long = before + self.notes().iter().map(|(at, _, fades)| at + fades).fold(0.0, f32::max);
        let dots = (long * RATE as f32) as u32;
        let mut file = Vec::with_capacity(44 + 2 * dots as usize);
        file.extend(b"RIFF");
        file.extend((36 + 2 * dots).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        // Plain numbers, one channel.
        file.extend([1u16, 1].map(u16::to_le_bytes).concat());
        file.extend([RATE, 2 * RATE].map(u32::to_le_bytes).concat());
        file.extend([2u16, 16].map(u16::to_le_bytes).concat());
        file.extend(b"data");
        file.extend((2 * dots).to_le_bytes());
        for dot in 0..dots {
            let now = dot as f32 / RATE as f32 - before;
            let all: f32 = self.notes().iter().map(|&(at, high, fades)| note(now - at, high, fades)).sum();
            file.extend((((all * loud * 0.5).clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16).to_le_bytes());
        }
        file
    }
}

/// Soft at both ends, or it would click.
fn note(now: f32, high: f32, fades: f32) -> f32 {
    if !(0.0..fades).contains(&now) {
        return 0.0;
    }
    let turn = std::f32::consts::TAU * high * now;
    let rest = 1.0 - now / fades;
    (turn.sin() + 0.18 * (2.0 * turn).sin()) * (now / 0.006).min(1.0) * rest * rest * rest
}

/// Plays it on the output of that moment, after `wait`: a new output needs a little to be the one in use.
pub fn play(chime: Chime, loud: f32, wait: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        let file = chime.wave(loud);
        // It plays until its end before this goes on, so the file is there for as long as it's needed.
        #[cfg(windows)]
        let _ = unsafe { PlaySoundW(PCWSTR(file.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT) };
        #[cfg(target_os = "linux")]
        popup::platform::play(file);
    });
}
