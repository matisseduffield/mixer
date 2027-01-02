//! What Mixer hears and asks for on Linux. All of the work is in `desk`.

pub use crate::desk::*;
use std::sync::atomic::Ordering::Relaxed;

pub type Place = (i32, i32, i32, i32);

/// How the big window comes up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How { Front, Minimised, Back }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event { Opened { menu: bool }, Shown, Closed, Beside, Swap, Middle, Big, Keys(usize), Refused(usize) }

impl Window {
    pub fn unfold(self, last: Option<Place>, size: (f32, f32), least: (f32, f32), how: How) {
        if self.id() != 0 {
            self.loosen(last, size, least, how == How::Minimised);
        }
    }
    /// Where the big window is now. `None` while it's minimised, or something else has its place.
    pub fn at(self) -> Option<Place> {
        (is_loose() && self.visible() && !self.minimised()).then(|| self.whole()).flatten()
    }
    pub fn is_there(self) -> bool {
        self.visible()
    }
    pub fn is_lost(self) -> bool {
        false
    }
}

/// Whether a click on the icon, the shortcut and another start of the app open its big window, by `Event::Big`, and not the popup.
pub fn opens_big(on: bool) {
    BIG.store(on, Relaxed);
}

fn heard(what: Heard) -> Option<Event> {
    Some(match what {
        Heard::Opened { menu } => Event::Opened { menu },
        Heard::Again | Heard::Keys(0) => Event::Opened { menu: false },
        Heard::Shown => Event::Shown,
        Heard::Closed => Event::Closed,
        Heard::Beside => Event::Beside,
        Heard::Twice => Event::Swap,
        Heard::Middle => Event::Middle,
        Heard::Big => Event::Big,
        Heard::Keys(at) => Event::Keys(at),
        Heard::Refused(at) => Event::Refused(at),
        Heard::Locked | Heard::Back | Heard::Due | Heard::Quit => return None,
    })
}

pub fn start_shell(window: Window, tell: impl Fn(Event) + Send + Sync + 'static) {
    TWICE.store(true, Relaxed);
    // The first ones open the popup, and the others only say so.
    FIRST.store(true, Relaxed);
    keys_open(true);
    start(window, move |what| _ = heard(what).map(&tell));
}

/// Which keys do something from anywhere, the first being those that open the popup.
pub fn set_shortcuts(keys: [Option<(u32, u32)>; 3]) {
    set_all_keys(&keys);
}
