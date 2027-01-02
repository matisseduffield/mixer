//! What only Windows can do: the icon on the bar, placing the popup over it, starting along with Windows, a quiet message.

use crate::shade;
use crate::{
    look::ROOM,
    store,
    taskbar::{self, Screen},
    watch::{Sight, Verdict, Watch},
};
use std::{
    path::{Path, PathBuf},
    ptr,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::*, Registry::*, SystemInformation::GetTickCount64, Threading::*},
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

static NAME: OnceLock<&'static str> = OnceLock::new();

/// Before anything else.
pub fn call_it(name: &'static str) {
    let _ = NAME.set(name);
}

pub(crate) fn name() -> &'static str {
    NAME.get().copied().unwrap_or("Popup")
}

/// `<APP>_DIR` puts the files somewhere else, for testing.
pub fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os(format!("{}_DIR", name().to_uppercase())) {
        return folder.into();
    }
    std::env::var_os("APPDATA").map_or_else(|| ".".into(), PathBuf::from).join(name())
}

/// The person's own Documents, wherever that is: OneDrive likes to move it.
pub fn documents() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path = [0u16; 260];
    let what = (CSIDL_PERSONAL | CSIDL_FLAG_DONT_VERIFY) as i32;
    let found = unsafe { SHGetFolderPathW(ptr::null_mut(), what, ptr::null_mut(), SHGFP_TYPE_CURRENT as u32, path.as_mut_ptr()) } >= 0;
    let long = path.iter().position(|letter| *letter == 0)?;
    (found && long > 0).then(|| std::ffi::OsString::from_wide(&path[..long]).into())
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Copies what fits, and always leaves the nought at the end.
fn fill(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    for (to, from) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The popup is about to open, or its menu, after a click with the other button.
    Opened { menu: bool },
    /// From here on it can be seen.
    Shown,
    /// A click on the icon has put it away.
    Closed,
    /// It never had the focus, and someone clicked beside it or another program came to the front.
    Beside,
    /// The icon was clicked twice in a row, and the popup is open.
    Swap,
    /// The icon was clicked with the wheel: the settings are wanted, and aren't open yet.
    Middle,
    /// The app's big window is wanted rather than the popup. Only for apps that said so, see `opens_big`.
    Big,
    /// These keys were pressed, from the second of `set_shortcuts` on. The first opens the popup.
    Keys(usize),
    /// Another program has these already.
    Refused(usize),
}

// Messages to the icon's window.
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const LATER: u32 = WM_APP + 3;
const LEAVE: u32 = WM_APP + 4;
const ICON: u32 = WM_APP + 5;
const CHECK: u32 = WM_APP + 6;
const HAND_OVER: u32 = WM_APP + 8;
const SHORTCUTS: u32 = WM_APP + 7;
// Its timers.
const RETRY: usize = 1;
const UNCLOAK: usize = 2;
const WATCH: usize = 6;
/// How often it's looked at whether the popup should go, in milliseconds, while it's open and doesn't have the focus.
const LOOK: isize = 30;
/// Clicks beside it don't count this long, as the second of a double one on the icon is one too.
const PATIENCE: u64 = 500;
/// The first of a few, one for each of `CHECKS`.
const EARLY: usize = 10;
/// How long after the start, and after a bar says it's new, the icon is put there again, in milliseconds.
const CHECKS: [u32; 4] = [5_000, 15_000, 45_000, 120_000];

/// Where the popup belongs: the middle of its icon, and the y its nearest edge keeps.
static ANCHOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static HIDDEN_AT: AtomicU64 = AtomicU64::new(0);
/// The settings are open: an ordinary window rather than the popup.
static SPREAD: AtomicBool = AtomicBool::new(false);
/// What's open is the app's big window: one that can be pulled to any size and stays around, so it has a place on the bar like any other.
static LOOSE: AtomicBool = AtomicBool::new(false);
/// How small that can get, before scaling.
static LEAST: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));
/// A click on the icon opens it, and not the popup.
static BIG: AtomicBool = AtomicBool::new(false);
/// How it was when the menu took its window.
static BEFORE: Mutex<Option<Before>> = Mutex::new(None);
/// The settings have been put in the middle, and may be dragged from there.
static CENTRED: AtomicBool = AtomicBool::new(false);
/// The keys that do something from anywhere: those held down, and the last one.
static KEYS: Mutex<[Option<(u32, u32)>; 3]> = Mutex::new([None; 3]);
/// The bar said that this is the second click of a double one. It comes just before the button is let go.
static DOUBLE: AtomicBool = AtomicBool::new(false);
/// When the icon was last clicked, for a bar that doesn't say so.
static CLICKED_AT: AtomicU64 = AtomicU64::new(0);
/// Whether the menu was what opened last.
static MENU: AtomicBool = AtomicBool::new(false);
/// Open, and not known to have had the focus yet.
static WATCHED: Mutex<Option<Watch>> = Mutex::new(None);
/// Started along with Windows.
static QUIET: AtomicBool = AtomicBool::new(false);
static TRAY_WINDOW: AtomicIsize = AtomicIsize::new(0);
static HAS_ICON: AtomicBool = AtomicBool::new(false);
/// There's a new version, so the icon has a dot.
static DOT: AtomicBool = AtomicBool::new(false);
/// What says that this is the only copy, for as long as it's open.
static ONLY: AtomicIsize = AtomicIsize::new(0);
/// A new version is taking over.
static ASIDE: AtomicBool = AtomicBool::new(false);
/// What the icon should be, and the words when pointing at it.
static WANTED: Mutex<Option<(Picture, String)>> = Mutex::new(None);
/// Messages that are waiting to be shown, the oldest first.
static MESSAGES: Mutex<Vec<(Picture, String, String)>> = Mutex::new(Vec::new());

/// A square of red, green, blue and how solid, four bytes a dot, from the top.
#[derive(Clone)]
pub struct Picture {
    pub size: usize,
    pub dots: Vec<u8>,
}

struct Shell {
    window: Window,
    tell: Box<dyn Fn(Event) + Send + Sync>,
    taskbar_created: u32,
}
static SHELL: OnceLock<Shell> = OnceLock::new();

fn tray_window() -> HWND {
    TRAY_WINDOW.load(Relaxed) as HWND
}

fn tray_class() -> Vec<u16> {
    wide(&format!("{}Tray", name()))
}

/// Starts one of the timers, or starts it over. Only the thread that owns the icon's window may, so it's asked to.
fn later(timer: usize, milliseconds: isize) -> bool {
    !tray_window().is_null() && unsafe { PostMessageW(tray_window(), LATER, timer, milliseconds) } != 0
}

/// For when there's no window to say it in.
pub fn alert(text: &str) {
    unsafe { MessageBoxW(ptr::null_mut(), wide(text).as_ptr(), wide(name()).as_ptr(), MB_ICONERROR | MB_SETFOREGROUND) };
}

/// Opens one of Windows' own pages, such as `ms-settings:sound`.
pub fn open_page(address: &str) {
    unsafe { ShellExecuteW(ptr::null_mut(), wide("open").as_ptr(), wide(address).as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
}

/// Which keys do something from anywhere, the first being those that open the popup. `Event::Refused` comes for what another program
/// has.
pub fn set_shortcuts(keys: [Option<(u32, u32)>; 3]) {
    *KEYS.lock().unwrap() = keys;
    if !tray_window().is_null() {
        unsafe { PostMessageW(tray_window(), SHORTCUTS, 0, 0) };
    }
}

/// Only the thread that owns the icon's window may ask for keys.
fn hear_keys(shell: &Shell, hwnd: HWND) {
    let all = *KEYS.lock().unwrap();
    for (at, keys) in all.into_iter().enumerate() {
        let id = at as i32 + 1;
        unsafe {
            UnregisterHotKey(hwnd, id);
            if let Some((held, key)) = keys
                && RegisterHotKey(hwnd, id, held | MOD_NOREPEAT, key) == 0
            {
                (shell.tell)(Event::Refused(at));
            }
        }
    }
}

pub fn show_folder(folder: &Path) {
    let folder = wide(&crate::store::really(folder).to_string_lossy());
    unsafe { ShellExecuteW(ptr::null_mut(), wide("explore").as_ptr(), folder.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
}

// ------------------------------------------------------------ the window

/// The monitor the popup is on, or goes to. If nothing is known, the main one: that's where the bar is.
fn here() -> Screen {
    let (x, y) = anchor().unwrap_or((0, 0));
    Screen::at(x, y, ROOM)
}

/// Where the popup goes just now: the screen, and how it's aimed there. `None` without a window, as in tests.
pub(crate) fn stand() -> Option<(Screen, taskbar::Aim)> {
    if crate::run::window() == 0 {
        return None;
    }
    let screen = here();
    let aim = screen.aim(None, anchor());
    Some((screen, aim))
}

/// Where the mouse is on the screen, whatever the window does meanwhile.
pub(crate) fn pointer_at() -> Option<(i32, i32)> {
    let mut at = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut at) } != 0).then_some((at.x, at.y))
}

/// Puts the popup's window there, between two of the screen's own pictures: what's drawn for that place has to follow at once.
pub(crate) fn put_at([x, y, w, h]: [i32; 4]) {
    unsafe {
        DwmFlush();
        SetWindowPos(crate::run::window() as HWND, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
    }
}

/// The left, top, width and height of a window, in the screen's own dots.
pub type Place = (i32, i32, i32, i32);

/// How the big window comes up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// In front of everything, with the focus.
    Front,
    /// Only on the bar.
    Minimised,
    /// As it was before the menu or the settings took its place. Nothing else loses the focus for it.
    Back,
}

#[derive(Clone, Copy)]
struct Before {
    place: Place,
    minimised: bool,
    /// The window that was right over it.
    over: isize,
}

fn scale_of(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
}

/// Which edge of a window of this size is there, if any, as Windows calls them.
fn edge((w, h): (i32, i32), (x, y): (i32, i32), scale: f32) -> Option<u32> {
    let near = |far: f32| (far * scale).round() as i32;
    let (thin, corner) = (near(6.0), near(14.0));
    if x < 0 || y < 0 || x >= w || y >= h || (x >= thin && y >= thin && x < w - thin && y < h - thin) {
        return None;
    }
    Some(match (x < corner, x >= w - corner, y < corner, y >= h - corner) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        _ if x < thin => HTLEFT,
        _ if x >= w - thin => HTRIGHT,
        _ if y < thin => HTTOP,
        _ => HTBOTTOM,
    })
}

/// Where a window goes that was there the last time: all of it in view, and not bigger than there's room for.
fn within(work: RECT, (x, y, w, h): Place, least: (i32, i32)) -> Place {
    let (wide, high) = (work.right - work.left, work.bottom - work.top);
    let (w, h) = (w.max(least.0).min(wide), h.max(least.1).min(high));
    (x.min(work.right - w).max(work.left), y.min(work.bottom - h).max(work.top), w, h)
}

/// The window library leaves the top row of dots to Windows, which draws a white line there. This way all of it is ours. Nor may
/// Windows draw a title bar over it, as it does for a moment when the popup gets the focus before `stay_out` has had its say.
unsafe extern "system" fn all_of_it(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    /// Two that Windows sends itself to draw the title bar and the frame. They have no names.
    const DRAW_CAPTION: u32 = 0xAE;
    const DRAW_FRAME: u32 = 0xAF;
    match message {
        WM_NCCALCSIZE if w != 0 => 0,
        // All of it is the app's, so Windows doesn't know by itself that its edges can be pulled.
        WM_NCHITTEST if LOOSE.load(Relaxed) => unsafe {
            let mut rect: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut rect);
            let at = (i32::from(l as i16) - rect.left, i32::from((l >> 16) as i16) - rect.top);
            edge((rect.right - rect.left, rect.bottom - rect.top), at, scale_of(hwnd)).unwrap_or(HTCLIENT) as LRESULT
        },
        WM_GETMINMAXINFO if LOOSE.load(Relaxed) && l != 0 => unsafe {
            let answer = DefSubclassProc(hwnd, message, w, l);
            let (least, scale) = (*LEAST.lock().unwrap(), scale_of(hwnd));
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (least.0 * scale).round() as i32, y: (least.1 * scale).round() as i32 };
            answer
        },
        WM_NCPAINT | DRAW_CAPTION | DRAW_FRAME => 0,
        // A bar can close the settings while they're minimised. The app isn't drawn then, so it couldn't say that only its window goes,
        // and all of it would stop.
        WM_CLOSE => unsafe {
            Window(hwnd as isize).unminimise();
            DefSubclassProc(hwnd, message, w, l)
        },
        WM_WINDOWPOSCHANGED => unsafe {
            let answer = DefSubclassProc(hwnd, message, w, l);
            shade::follow(hwnd);
            answer
        },
        // Minus one: take note, but draw nothing.
        WM_NCACTIVATE => unsafe { DefSubclassProc(hwnd, message, w, -1) },
        _ => unsafe { DefSubclassProc(hwnd, message, w, l) },
    }
}

/// The popup is on its way: since when, and since when it has the size of what's on it now. The app gives it that as soon as it draws,
/// which can take longer than usual on a busy PC. Seen before that, its lower end would be cut off.
#[derive(Clone, Copy)]
struct Coming { asked: u64, sized: Option<(u64, (i32, i32))> }

static COMING: Mutex<Option<Coming>> = Mutex::new(None);

impl Coming {
    /// Not yet to be seen. The picture comes a moment after the size, and an app that never says a size isn't waited for any longer.
    fn waits(self, now: u64) -> bool {
        match self.sized {
            Some((at, _)) => now.saturating_sub(at) < 20,
            None => now.saturating_sub(self.asked) < 1500,
        }
    }
}

/// The popup. The handle may cross threads.
#[derive(Clone, Copy)]
pub struct Window(isize);

impl Window {
    pub fn of(cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => Self(h.hwnd.get()),
            _ => Self(crate::run::window()),
        };
        // It draws its own corners, edge and shadow.
        let (square, none) = (DWMWCP_DONOTROUND, DWMWA_COLOR_NONE);
        unsafe {
            DwmSetWindowAttribute(window.hwnd(), DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const square).cast(), 4);
            DwmSetWindowAttribute(window.hwnd(), DWMWA_BORDER_COLOR as u32, (&raw const none).cast(), 4);
            SetWindowSubclass(window.hwnd(), Some(all_of_it), 1, 0);
        }
        window
    }

    fn hwnd(self) -> HWND {
        self.0 as HWND
    }

    /// Open and on a screen. Before it's first used it is "visible" as well, but far off to the side.
    pub fn visible(self) -> bool {
        unsafe { IsWindowVisible(self.hwnd()) != 0 && !MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONULL).is_null() }
    }

    pub fn hide(self) {
        *COMING.lock().unwrap() = None;
        if self.visible() {
            HIDDEN_AT.store(unsafe { GetTickCount64() }, Relaxed);
        }
        unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
    }

    /// Hidden by its own thread. Windows only gives the focus back to the program before it when that thread does it,
    /// and what's done with the icon comes in on another.
    fn hide_itself(self) {
        if self.visible() {
            HIDDEN_AT.store(unsafe { GetTickCount64() }, Relaxed);
        }
        unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) };
    }

    /// Started with Windows: it has to draw once, off to the side, before it can be put away.
    pub fn hide_once_drawn(self) {
        std::thread::spawn(move || {
            // A PC that's still starting up can take its time over the first picture.
            for _ in 0..600 {
                std::thread::sleep(Duration::from_millis(100));
                if unsafe { IsWindowVisible(self.hwnd()) } != 0 {
                    break;
                }
            }
            // Someone may be opening it just now: it's shown a moment before it's put against the bar.
            if !self.visible() && WATCHED.lock().unwrap().is_none() {
                self.hide();
            }
        });
    }

    /// While cloaked the window draws but isn't seen, so an old picture never flashes up.
    fn cloak(self, on: bool) {
        let on = i32::from(on);
        unsafe { DwmSetWindowAttribute(self.hwnd(), DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
    }

    /// Without the frame and close button that Windows would draw behind it, which
    /// show through where the popup is clear.
    fn stay_out(self) {
        unsafe {
            let now = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
            // Without these two Windows wouldn't let anyone pull at its edges, nor would its place on the bar minimise it.
            let own = if LOOSE.load(Relaxed) { WS_THICKFRAME | WS_MINIMIZEBOX } else { 0 };
            let wanted = (now | (WS_POPUP | own) as isize) & !(((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) & !own) as isize);
            if wanted != now {
                SetWindowLongPtrW(self.hwnd(), GWL_STYLE, wanted);
                SetWindowPos(self.hwnd(), ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
            let now = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            // Ordinary windows are in the taskbar and Alt+Tab. Tool windows, like the popup, stay out of both.
            let (add, drop) = if SPREAD.load(Relaxed) { (WS_EX_APPWINDOW, WS_EX_TOOLWINDOW) } else { (WS_EX_TOOLWINDOW, WS_EX_APPWINDOW) };
            let wanted = (now | add as isize) & !(drop as isize);
            if wanted != now {
                SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, wanted);
            }
        }
    }

    /// To the front, with the focus. Windows may refuse that to a program that wasn't itself clicked just now;
    /// an empty mouse event counts as being used, and moves nothing.
    fn front(self) {
        unsafe {
            if SetForegroundWindow(self.hwnd()) == 0 {
                let nothing: INPUT = std::mem::zeroed();
                SendInput(1, &nothing, size_of::<INPUT>() as i32);
                SetForegroundWindow(self.hwnd());
            }
        }
    }

    /// Asked for the way the taskbar does it, so that winit hears of it too.
    fn unminimise(self) {
        unsafe {
            if IsIconic(self.hwnd()) != 0 {
                SendMessageW(self.hwnd(), WM_SYSCOMMAND, SC_RESTORE as usize, 0);
            }
        }
    }

    /// Turns the popup into an ordinary window in the middle of the screen, for the settings. Windows rounds it off and gives it a
    /// shadow.
    pub fn spread(self) {
        unsafe {
            SPREAD.store(true, Relaxed);
            LOOSE.store(false, Relaxed);
            *COMING.lock().unwrap() = None;
            CENTRED.store(false, Relaxed);
            self.cloak(true);
            // The taskbar only looks at what kind of window it is when it appears.
            ShowWindow(self.hwnd(), SW_HIDE);
            self.round(true);
            self.stay_out();
            SetWindowPos(self.hwnd(), HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            ShowWindow(self.hwnd(), SW_SHOW);
            self.front();
            if !later(UNCLOAK, 120) {
                self.cloak(false);
            }
        }
    }

    /// Turns it into the app's big window: an ordinary one on the bar and in Alt + Tab, which can be pulled to any size down to `least`.
    /// It goes where it was the last time, or to the middle of the screen the popup is on, `size` big. Both sizes are before scaling.
    pub fn unfold(self, last: Option<Place>, size: (f32, f32), least: (f32, f32), how: How) {
        // Tests have none.
        if self.0 == 0 {
            return;
        }
        let before = BEFORE.lock().unwrap().take();
        let last = before.map(|before| before.place).or(last);
        unsafe {
            *LEAST.lock().unwrap() = least;
            SPREAD.store(true, Relaxed);
            LOOSE.store(true, Relaxed);
            *COMING.lock().unwrap() = None;
            CENTRED.store(true, Relaxed);
            self.cloak(true);
            self.unminimise();
            // As with the settings.
            ShowWindow(self.hwnd(), SW_HIDE);
            self.round(true);
            self.stay_out();
            let screen = last.map_or_else(here, |(x, y, w, h)| Screen::at(x + w / 2, y + h / 2, ROOM));
            let scale = screen.room as f32 / ROOM;
            let dots = |(w, h): (f32, f32)| ((w * scale).round() as i32, (h * scale).round() as i32);
            let (w, h) = dots(size);
            let middle = || ((screen.work.left + screen.work.right - w) / 2, (screen.work.top + screen.work.bottom - h) / 2, w, h);
            let (x, y, w, h) = within(screen.work, last.unwrap_or_else(middle), dots(least));
            // The second time for a screen with another scale: coming there, it was made bigger or smaller by that.
            for _ in 0..2 {
                SetWindowPos(self.hwnd(), HWND_NOTOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
            match (how, before) {
                (How::Minimised, _) | (How::Back, Some(Before { minimised: true, .. })) => {
                    ShowWindow(self.hwnd(), SW_SHOWMINNOACTIVE);
                }
                (How::Back, Some(Before { over, .. })) => {
                    let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                    let over = over as HWND;
                    // Under something that's always on top it would be that too.
                    let under = !over.is_null() && IsWindow(over) != 0 && GetWindowLongPtrW(over, GWL_EXSTYLE) & WS_EX_TOPMOST as isize == 0;
                    if !under || SetWindowPos(self.hwnd(), over, 0, 0, 0, 0, still) == 0 {
                        SetWindowPos(self.hwnd(), HWND_TOP, 0, 0, 0, 0, still);
                    }
                }
                _ => {
                    ShowWindow(self.hwnd(), SW_SHOW);
                    self.front();
                }
            }
            if !later(UNCLOAK, 120) {
                self.cloak(false);
            }
        }
    }

    /// Where the big window is now. `None` while it's minimised, or something else has its place.
    pub fn at(self) -> Option<Place> {
        unsafe {
            let mut now: RECT = std::mem::zeroed();
            let there = LOOSE.load(Relaxed) && !self.minimised() && IsWindowVisible(self.hwnd()) != 0 && GetWindowRect(self.hwnd(), &mut now) != 0;
            there.then_some((now.left, now.top, now.right - now.left, now.bottom - now.top))
        }
    }

    pub fn minimised(self) -> bool {
        unsafe { IsIconic(self.hwnd()) != 0 }
    }

    pub fn minimise(self) {
        unsafe { ShowWindow(self.hwnd(), SW_MINIMIZE) };
    }

    /// Whether the window library has shown it after the start, wherever that was.
    pub fn is_there(self) -> bool {
        unsafe { IsWindowVisible(self.hwnd()) != 0 }
    }

    /// The big window was put away by something that didn't ask the app, such as a new version that couldn't start after all.
    pub fn is_lost(self) -> bool {
        self.0 != 0 && LOOSE.load(Relaxed) && !is_aside() && !self.is_there()
    }

    /// Notes how the big window is, as the menu is about to take its place.
    fn remember(self) {
        unsafe {
            let minimised = self.minimised();
            let mut over = GetWindow(self.hwnd(), GW_HWNDPREV);
            while !over.is_null() && IsWindowVisible(over) == 0 {
                over = GetWindow(over, GW_HWNDPREV);
            }
            self.cloak(true);
            self.unminimise();
            let mut now: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd(), &mut now);
            *BEFORE.lock().unwrap() = Some(Before { place: (now.left, now.top, now.right - now.left, now.bottom - now.top), minimised, over: over as isize });
        }
    }

    /// Puts the settings away, or the big window. What opens next is the popup.
    pub fn gather(self) {
        // Before it's hidden: the app may look in between, and would take it for lost and bring it back.
        LOOSE.store(false, Relaxed);
        unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
        SPREAD.store(false, Relaxed);
        self.round(false);
    }

    fn round(self, on: bool) {
        shade::round(self.hwnd(), on);
    }

    /// The part of the screen it's on that the bar leaves free. Until it has been put in the middle, that's the screen the popup is on.
    fn work(self) -> RECT {
        if !CENTRED.load(Relaxed) {
            return here().work;
        }
        let mut now: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(self.hwnd(), &mut now) };
        Screen::at(now.left, now.top, ROOM).work
    }

    /// How big the settings can be there, in the screen's own dots. `centre` cuts off what's more, so whatever is drawn in there has to
    /// be smaller then. `None` without a window.
    pub fn room(self) -> Option<(i32, i32)> {
        (self.0 != 0).then(|| self.work()).map(|work| (work.right - work.left, work.bottom - work.top))
    }

    /// Gives the settings their size, at first in the middle of the screen the popup is on. After that they stay where they were
    /// dragged, also when that is a screen with another scale.
    pub fn centre(self, size: (i32, i32)) {
        unsafe {
            self.stay_out();
            let mut now: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd(), &mut now);
            let work = self.work();
            let moved = CENTRED.swap(true, Relaxed);
            if moved && (now.right - now.left, now.bottom - now.top) == size {
                return;
            }
            let (w, h) = (size.0.min(work.right - work.left), size.1.min(work.bottom - work.top));
            // As big as there's room for, so there's nothing to do with every frame.
            if moved && (now.right - now.left, now.bottom - now.top) == (w, h) {
                return;
            }
            let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
            SetWindowPos(self.hwnd(), ptr::null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | if moved { SWP_NOMOVE } else { 0 });
        }
    }

    fn show(self) {
        if SPREAD.load(Relaxed) {
            self.unminimise();
            unsafe { ShowWindow(self.hwnd(), SW_SHOW) };
            self.front();
            return;
        }
        self.cloak(true);
        self.stay_out();
        // Before it's shown: the app's thread may draw right away, and if that was all there was to draw, it says the size only once.
        *COMING.lock().unwrap() = Some(Coming { asked: unsafe { GetTickCount64() }, sized: None });
        unsafe { ShowWindow(self.hwnd(), SW_SHOW) };
        // At once, so that nothing typed goes elsewhere: the next one waits for the app's thread, which may be busy with its first picture.
        self.front();
        self.place(None);
        if !later(UNCLOAK, 90) {
            self.cloak(false);
        }
    }

    /// Sizes the popup, shadow included, and keeps it against its icon. `None` keeps the current size.
    pub fn place(self, size: Option<(i32, i32)>) {
        unsafe {
            // Winit has its own idea of what kind of window this is, and gets its way when it first shows it.
            self.stay_out();
            let mut now: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd(), &mut now);
            let (w, h) = size.unwrap_or((now.right - now.left, now.bottom - now.top));
            let screen = here();
            let (x, y) = screen.put(&screen.aim(None, anchor()), (w, h));
            if size.is_none() || (now.left, now.top, now.right - now.left, now.bottom - now.top) != (x, y, w, h) {
                SetWindowPos(self.hwnd(), HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            }
            if size.is_some()
                && let Some(coming) = COMING.lock().unwrap().as_mut()
            {
                let since = coming.sized.map_or_else(|| GetTickCount64(), |(since, _)| since);
                coming.sized = Some((since, (w, h)));
            }
        }
    }

    /// Whether the popup can be seen from now on. If its old size came back in between, as both threads place it, it gets its own again.
    fn is_sized(self) -> bool {
        let Some(coming) = *COMING.lock().unwrap() else { return true };
        if coming.waits(unsafe { GetTickCount64() }) {
            return false;
        }
        *COMING.lock().unwrap() = None;
        if let Some((_, size)) = coming.sized
            && !SPREAD.load(Relaxed)
        {
            self.place(Some(size));
        }
        true
    }
}

/// Whether the popup or the settings can be seen, or the big window while it isn't minimised.
pub fn is_open() -> bool {
    SHELL.get().is_some_and(|shell| shell.window.visible() && !(LOOSE.load(Relaxed) && shell.window.minimised()))
}

/// Whether a click on the icon, the shortcut and another start of the app open its big window, by `Event::Big`, and not the popup.
pub fn opens_big(on: bool) {
    BIG.store(on, Relaxed);
}

pub fn anchor() -> Option<(i32, i32)> {
    *ANCHOR.lock().unwrap()
}

pub fn set_anchor(at: Option<(i32, i32)>) {
    *ANCHOR.lock().unwrap() = at;
}

/// Whether the popup hangs down from a bar along the top, instead of standing on one.
pub fn hangs() -> bool {
    here().aim(None, anchor()).hangs
}

/// The same as `free_height`, and whether the popup hangs down from a bar along the top.
pub fn room() -> (i32, bool) {
    let screen = here();
    let aim = screen.aim(None, anchor());
    (screen.free(&aim), aim.hangs)
}

/// How high the popup can be without covering the bar or leaving the screen, in the screen's own dots and without its shadow.
pub fn free_height() -> i32 {
    let screen = here();
    screen.free(&screen.aim(None, anchor()))
}

// ------------------------------------------------------------ closing without the focus

fn sight(window: Window) -> Sight {
    unsafe {
        let keys = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2].map(|key| GetAsyncKeyState(i32::from(key)));
        let (mut at, mut rect) = (POINT { x: 0, y: 0 }, std::mem::zeroed::<RECT>());
        let known = GetCursorPos(&mut at) != 0 && GetWindowRect(window.hwnd(), &mut rect) != 0;
        let front = GetForegroundWindow();
        Sight {
            now: GetTickCount64(),
            open: window.visible() && !SPREAD.load(Relaxed),
            front: front as isize,
            ours: front == window.hwnd(),
            down: keys.iter().any(|key| *key < 0),
            tapped: keys.iter().any(|key| key & 1 != 0),
            beside: known && PtInRect(&rect, at) == 0,
        }
    }
}

/// The popup is about to open. `Event::Beside` comes if it should go before it has had the focus.
pub fn watch() {
    *WATCHED.lock().unwrap() = Some(Watch::new(unsafe { GetTickCount64() }, PATIENCE));
    later(WATCH, LOOK);
}

/// The popup has the focus, so from now on it knows by itself when to go.
pub fn has_focus() {
    *WATCHED.lock().unwrap() = None;
}

fn look(hwnd: HWND, shell: &Shell) {
    let sight = sight(shell.window);
    let verdict = WATCHED.lock().unwrap().as_mut().map_or(Verdict::Over, |watch| watch.look(sight));
    if verdict == Verdict::Stay {
        return;
    }
    unsafe { KillTimer(hwnd, WATCH) };
    *WATCHED.lock().unwrap() = None;
    if verdict == Verdict::Go {
        (shell.tell)(Event::Beside);
    }
}

// ------------------------------------------------------------ the icon

/// The popup was opened as its menu, and shows its main page now: the next click on the icon puts it away, as with any other.
pub fn left_menu() {
    MENU.store(false, Relaxed);
}

/// The icon was clicked: open above it (or below, for a bar along the top).
fn clicked(shell: &Shell, menu: bool) {
    let window = shell.window;
    if SPREAD.load(Relaxed) {
        if !menu {
            // The big window stays open while the sound is swapped, and the first click has only brought it to the front.
            let now = unsafe { GetTickCount64() };
            let quick = now.saturating_sub(CLICKED_AT.swap(now, Relaxed)) < u64::from(unsafe { GetDoubleClickTime() });
            if (DOUBLE.swap(false, Relaxed) || quick) && LOOSE.load(Relaxed) {
                CLICKED_AT.store(0, Relaxed);
                (shell.tell)(Event::Swap);
            }
            window.show();
            return;
        }
        if LOOSE.load(Relaxed) {
            window.remember();
        }
        // The menu comes from the same window, so the settings make way for it. Minimised, they'd take it along.
        window.cloak(true);
        window.unminimise();
        window.gather();
    }
    unsafe {
        // The click already took the focus, which closed the popup: that was the whole point of it.
        let now = GetTickCount64();
        let just_closed = now.saturating_sub(HIDDEN_AT.load(Relaxed)) < 300;
        // The second of two quick ones. The popup stays, so that it shows what it did.
        let quick = now.saturating_sub(CLICKED_AT.swap(if menu { 0 } else { now }, Relaxed)) < u64::from(GetDoubleClickTime());
        // On a busy PC the first click can take so long that the time says nothing.
        let double = DOUBLE.swap(false, Relaxed);
        if !menu && (double || quick && !MENU.load(Relaxed) && (window.visible() || just_closed)) {
            CLICKED_AT.store(0, Relaxed);
            if !window.visible() || MENU.load(Relaxed) {
                open(shell, false);
            }
            (shell.tell)(Event::Swap);
            return;
        }
        if (window.visible() || just_closed) && MENU.load(Relaxed) == menu {
            CLICKED_AT.store(0, Relaxed);
            window.hide_itself();
            // It may never have had the focus, and then nothing else would say so.
            (shell.tell)(Event::Closed);
            return;
        }
        let mut at = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut at) != 0 {
            let (x, y) = taskbar::middle(tray_window(), 1, (at.x, at.y));
            set_anchor(Some(Screen::at(x, y, ROOM).icon_at(x, y)));
        }
    }
    open(shell, menu);
}

/// The icon was clicked with the wheel: straight to the settings, or to the front with them if they're open.
fn wheeled(shell: &Shell) {
    if SPREAD.load(Relaxed) && !LOOSE.load(Relaxed) {
        shell.window.show();
        return;
    }
    if LOOSE.load(Relaxed) {
        shell.window.unminimise();
    }
    MENU.store(false, Relaxed);
    (shell.tell)(Event::Middle);
}

fn open(shell: &Shell, menu: bool) {
    if SPREAD.load(Relaxed) {
        shell.window.show();
        return;
    }
    if !menu && BIG.load(Relaxed) {
        MENU.store(false, Relaxed);
        (shell.tell)(Event::Big);
        return;
    }
    open_small(shell, menu);
}

fn open_small(shell: &Shell, menu: bool) {
    MENU.store(menu, Relaxed);
    watch();
    (shell.tell)(Event::Opened { menu });
    shell.window.show();
}

/// Finds the copy that's running already.
fn other() -> Option<HWND> {
    let other = unsafe { FindWindowW(tray_class().as_ptr(), ptr::null()) };
    (!other.is_null()).then_some(other)
}

/// False if the app is already running, in which case its popup has been opened, unless this was a quiet start.
pub fn first_instance(quietly: bool) -> bool {
    QUIET.store(quietly, Relaxed);
    unsafe {
        // The other copy may only just have been started and have no window yet, or be stopping and have none any more.
        for _ in 0..50 {
            // Held for the life of the process, if it's ours, or until a new version takes over.
            let ours = CreateMutexW(ptr::null(), 0, wide(&format!("Local\\{}.single-instance", name())).as_ptr());
            let why = GetLastError();
            // Refused: it exists, and belongs to a copy that was started as administrator.
            if why != ERROR_ALREADY_EXISTS && !(ours.is_null() && why == ERROR_ACCESS_DENIED) {
                ONLY.store(ours as isize, Relaxed);
                return true;
            }
            // Otherwise it would go on existing after the other copy is gone.
            if !ours.is_null() {
                CloseHandle(ours);
            }
            if quietly {
                break;
            }
            if let Some(other) = other() {
                let mut process = 0;
                GetWindowThreadProcessId(other, &mut process);
                AllowSetForegroundWindow(process);
                PostMessageW(other, OPEN, 0, 0);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

/// Asks the copy that's running to stop, as its own menu does, and waits until it has: only then can its file be replaced.
pub fn quit_other() {
    let Some(other) = other() else { return };
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(other, &mut id);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        PostMessageW(other, LEAVE, 0, 0);
        if !process.is_null() {
            // Most stop at once. One that's finishing something takes as long as that does.
            WaitForSingleObject(process, 90_000);
            CloseHandle(process);
        }
    }
}

/// Windows' own kind of icon. Whoever asks for it has to give it back.
fn handle(picture: &Picture) -> HICON {
    unsafe {
        let size = picture.size as i32;
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits = ptr::null_mut();
        let colour = CreateDIBSection(ptr::null_mut(), &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if colour.is_null() {
            return ptr::null_mut();
        }
        let to = std::slice::from_raw_parts_mut(bits.cast::<u8>(), picture.size * picture.size * 4);
        for (to, from) in to.chunks_exact_mut(4).zip(picture.dots.chunks_exact(4)) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        let mask = CreateBitmap(size, size, 1, 1, ptr::null());
        let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: colour });
        DeleteObject(mask);
        DeleteObject(colour);
        icon
    }
}

/// How big the icon should be drawn: twice what's asked for, as bars like to scale it.
pub fn icon_size() -> usize {
    (unsafe { GetSystemMetrics(SM_CXSMICON) } * 2).max(16) as usize
}

pub fn set_icon(picture: Picture, words: String) {
    *WANTED.lock().unwrap() = Some((picture, words));
    if !tray_window().is_null() {
        unsafe { PostMessageW(tray_window(), ICON, 0, 0) };
    }
}

/// Whether the icon has a dot, for a new version.
pub fn set_dot(on: bool) {
    if DOT.swap(on, Relaxed) != on && !tray_window().is_null() {
        unsafe { PostMessageW(tray_window(), ICON, 0, 0) };
    }
}

/// Lets go of all that only one copy can have, for a new version that's about to start: being the only one, the icon, and the keys.
/// Nothing should be written to the app's files from here on, see `is_aside`.
pub fn step_aside() {
    ASIDE.store(true, Relaxed);
    if let Some(shell) = SHELL.get() {
        shell.window.hide_itself();
    }
    unsafe {
        if !tray_window().is_null() {
            SendMessageW(tray_window(), HAND_OVER, 1, 0);
        }
        let only = ONLY.swap(0, Relaxed);
        if only != 0 {
            CloseHandle(only as _);
        }
    }
}

/// The new version didn't start, so this one goes on. `open` brings the popup back for whoever had it open.
pub fn come_back(open: bool) {
    unsafe {
        ONLY.store(CreateMutexW(ptr::null(), 0, wide(&format!("Local\\{}.single-instance", name())).as_ptr()) as isize, Relaxed);
        ASIDE.store(false, Relaxed);
        if !tray_window().is_null() {
            SendMessageW(tray_window(), HAND_OVER, 0, 0);
            if open {
                PostMessageW(tray_window(), OPEN, 0, 0);
            }
        }
    }
}

/// Whether a new version is taking over just now. The files are its own then.
pub fn is_aside() -> bool {
    ASIDE.load(Relaxed)
}

/// One quiet message from Windows, without a sound, which waits while it's asked not to disturb.
pub fn notify(picture: Picture, title: String, text: String) {
    MESSAGES.lock().unwrap().push((picture, title, text));
    if !tray_window().is_null() {
        unsafe { PostMessageW(tray_window(), ICON, 0, 0) };
    }
}

fn entry(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut entry: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    entry.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    entry.hWnd = hwnd;
    entry.uID = 1;
    entry
}

fn tray_icon(hwnd: HWND, message: NOTIFY_ICON_MESSAGE) -> bool {
    let Some((mut picture, words)) = WANTED.lock().unwrap().clone() else { return false };
    if taskbar::draw_light() {
        taskbar::ink(&mut picture.dots);
    }
    if DOT.load(Relaxed) {
        crate::notice::dot(&mut picture);
    }
    let mut entry = entry(hwnd);
    entry.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    entry.uCallbackMessage = TRAY;
    entry.hIcon = handle(&picture);
    fill(&mut entry.szTip, &words);
    unsafe {
        let done = Shell_NotifyIconW(message, &entry) != 0;
        // The bar keeps a copy.
        DestroyIcon(entry.hIcon);
        done
    }
}

/// Shows all that waited: two can come in a row, before there was time for the first.
fn messages(hwnd: HWND) {
    if !HAS_ICON.load(Relaxed) {
        return;
    }
    let waiting = std::mem::take(&mut *MESSAGES.lock().unwrap());
    for (picture, title, text) in waiting {
        let mut entry = entry(hwnd);
        entry.uFlags = NIF_INFO;
        entry.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        entry.hBalloonIcon = handle(&picture);
        fill(&mut entry.szInfoTitle, &title);
        fill(&mut entry.szInfo, &text);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &entry);
            DestroyIcon(entry.hBalloonIcon);
        }
    }
}

/// Puts the icon there, or brings it up to date. Windows may refuse while it's still starting, so then it's asked again in a
/// while, and only then: nothing has to wake up once it's there.
fn settle(hwnd: HWND) {
    if ASIDE.load(Relaxed) {
        return;
    }
    // A busy bar can say no and still add it. Then changing it works.
    let there = if HAS_ICON.load(Relaxed) { tray_icon(hwnd, NIM_MODIFY) || tray_icon(hwnd, NIM_ADD) } else { tray_icon(hwnd, NIM_ADD) || tray_icon(hwnd, NIM_MODIFY) };
    HAS_ICON.store(there, Relaxed);
    unsafe {
        if there {
            KillTimer(hwnd, RETRY);
        } else {
            SetTimer(hwnd, RETRY, 5000, None);
        }
    }
    messages(hwnd);
}

/// Only the thread that owns the icon's window can give up its keys.
fn hand_over(hwnd: HWND, away: bool) {
    if away {
        HAS_ICON.store(false, Relaxed);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &entry(hwnd));
            KillTimer(hwnd, RETRY);
            (1..=3).for_each(|id| {
                UnregisterHotKey(hwnd, id);
            });
        }
    } else {
        check(hwnd);
        if let Some(shell) = SHELL.get() {
            hear_keys(shell, hwnd);
        }
    }
}

/// Puts the icon there again, even if it was there already. A bar that replaces Windows' own may start later than this does,
/// or say it's new before it listens. The icon then went to the other bar, which said yes, and nobody sees it.
pub fn check_icon() {
    if !tray_window().is_null() {
        unsafe { PostMessageW(tray_window(), CHECK, 0, 0) };
    }
}

fn check(hwnd: HWND) {
    HAS_ICON.store(false, Relaxed);
    settle(hwnd);
}

/// A few checks while everything is still starting, then none.
fn check_early(hwnd: HWND) {
    for (at, after) in CHECKS.into_iter().enumerate() {
        unsafe { SetTimer(hwnd, EARLY + at, after, None) };
    }
}

/// Says once where Windows has put the icon, and how to get it out from there. After a quiet start only at the last check: a bar
/// that replaces Windows' own may take that long to come.
fn tip(hwnd: HWND, check: usize) {
    if !HAS_ICON.load(Relaxed) || QUIET.load(Relaxed) && check + 1 < CHECKS.len() {
        return;
    }
    let Some((title, text)) = taskbar::tip(name(), &data_folder(), hwnd) else { return };
    let mut entry = entry(hwnd);
    entry.uFlags = NIF_INFO;
    entry.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
    unsafe {
        // The app's own icon, which can be seen on any colour.
        let size = GetSystemMetrics(SM_CXICON);
        entry.hBalloonIcon = LoadImageW(GetModuleHandleW(ptr::null()), 1 as *const u16, IMAGE_ICON, size, size, LR_SHARED);
        fill(&mut entry.szInfoTitle, &title);
        fill(&mut entry.szInfo, &text);
        Shell_NotifyIconW(NIM_MODIFY, &entry);
    }
}

/// The bar has gone from dark to light or back, so the icon is drawn again.
fn turn(hwnd: HWND) {
    if HAS_ICON.load(Relaxed) && taskbar::has_turned() {
        settle(hwnd);
    }
}

/// Windows has a switch for animations, under Accessibility.
pub fn wants_calm() -> bool {
    let mut on = 1i32;
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    asked != 0 && on == 0
}

unsafe extern "system" fn tray_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(shell) = SHELL.get() else { return unsafe { DefWindowProcW(hwnd, message, w, l) } };
    match message {
        TRAY => match l as u32 {
            WM_LBUTTONDBLCLK => DOUBLE.store(true, Relaxed),
            WM_LBUTTONDOWN => DOUBLE.store(false, Relaxed),
            // Whoever points at the icon is about to press it.
            WM_MOUSEMOVE => crate::run::soon(),
            WM_LBUTTONUP => clicked(shell, false),
            WM_RBUTTONUP => clicked(shell, true),
            WM_MBUTTONUP => wheeled(shell),
            _ => {}
        },
        OPEN => open(shell, w == 1),
        LATER => unsafe {
            SetTimer(hwnd, w, l as u32, None);
        },
        WM_TIMER if w == WATCH => look(hwnd, shell),
        WM_TIMER if w == UNCLOAK && !shell.window.is_sized() => unsafe {
            SetTimer(hwnd, UNCLOAK, 15, None);
        },
        WM_TIMER if w == UNCLOAK => {
            unsafe { KillTimer(hwnd, UNCLOAK) };
            shell.window.cloak(false);
            (shell.tell)(Event::Shown);
        }
        WM_TIMER if (EARLY..EARLY + CHECKS.len()).contains(&w) => {
            unsafe { KillTimer(hwnd, w) };
            check(hwnd);
            tip(hwnd, w - EARLY);
        }
        CHECK => check(hwnd),
        HAND_OVER => hand_over(hwnd, w == 1),
        SHORTCUTS => hear_keys(shell, hwnd),
        WM_HOTKEY if w > 1 => (shell.tell)(Event::Keys(w - 1)),
        WM_HOTKEY if !SPREAD.load(Relaxed) && shell.window.visible() && !MENU.load(Relaxed) => {
            shell.window.hide_itself();
            (shell.tell)(Event::Closed);
        }
        // The same keys put it away again.
        WM_HOTKEY if LOOSE.load(Relaxed) && unsafe { GetForegroundWindow() } == shell.window.hwnd() => unsafe {
            ShowWindowAsync(shell.window.hwnd(), SW_MINIMIZE);
        },
        WM_HOTKEY => open(shell, false),
        WM_TIMER | ICON => settle(hwnd),
        LEAVE => crate::ending::asked(false),
        // The PC is being shut down or someone signs out, and it wasn't called off. Once this is answered it can be over at any time.
        WM_ENDSESSION if w != 0 => crate::ending::asked(true),
        // Colours may have changed, and those of the bar with them.
        WM_SETTINGCHANGE => turn(hwnd),
        // Only the app itself decides when the icon goes.
        WM_CLOSE => {}
        // The bar was restarted or replaced, and has forgotten every icon.
        _ if message == shell.taskbar_created => {
            check(hwnd);
            check_early(hwnd);
        }
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    0
}

/// Puts the icon on the bar, as soon as `set_icon` has said what it is, and listens for it.
pub fn start_shell(window: Window, tell: impl Fn(Event) + Send + Sync + 'static) {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let class = tray_class();
        let module = GetModuleHandleW(ptr::null());
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let _ = SHELL.set(Shell { window, tell: Box::new(tell), taskbar_created });
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.lpfnWndProc = Some(tray_proc);
        kind.hInstance = module;
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind);
        // Never shown, but a real top-level window: only those hear that the bar was restarted.
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), module, ptr::null());
        // When run as administrator, these would otherwise not get through from ordinary programs.
        for message in [taskbar_created, TRAY, OPEN, LEAVE] {
            ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, ptr::null_mut());
        }
        TRAY_WINDOW.store(hwnd as isize, Relaxed);
        settle(hwnd);
        check_early(hwnd);
        if let Some(shell) = SHELL.get() {
            hear_keys(shell, hwnd);
        }
        let _ = send.send(());
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    });
    let _ = receive.recv();
}

/// Waits, and still answers what's sent to this thread's windows meanwhile, as others may be waiting for that. Nothing new is begun.
pub(crate) fn answer_until(done: impl Fn() -> bool) {
    while !done() {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE | QS_SENDMESSAGE << 16) };
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Takes the icon off the bar and stops. Everything worth keeping has been saved by then.
pub fn leave() -> ! {
    crate::ending::last_words();
    if !tray_window().is_null() {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &entry(tray_window())) };
    }
    std::process::exit(0)
}

// ------------------------------------------------------------ starting with Windows

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Where Task Manager keeps what was switched off there. An odd first byte means off.
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const QUIETLY: &str = " --minimized";

/// What Windows starts under this app's name.
fn run_entry() -> Option<String> {
    let (mut text, mut size) = ([0u16; 2048], 4096);
    let (key, name) = (wide(RUN), wide(name()));
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
    (result == 0).then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}

fn switched_off() -> bool {
    let (mut state, mut size) = ([0u8; 64], 64);
    let (key, name) = (wide(APPROVED), wide(name()));
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, ptr::null_mut(), state.as_mut_ptr().cast(), &mut size) };
    result == 0 && state[0] & 1 == 1
}

fn run_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\"{QUIETLY}", exe.display()))
}

fn write_run_entry() -> Result<(), String> {
    let command = wide(&run_command()?);
    let (key, name, size) = (wide(RUN), wide(name()), (command.len() * 2) as u32);
    let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), size) };
    if result == 0 { Ok(()) } else { Err(format!("Windows refused the change (error {result}).")) }
}

fn remove_value(key: &str) -> u32 {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name()).as_ptr()) }
}

/// Whether this entry starts that program. The same file can be written in several ways: with a short name, or through a link or
/// another drive, and Windows tells a program the one it was started by.
fn starts(entry: &str, exe: &Path) -> bool {
    let Some((there, then)) = entry.strip_prefix('"').and_then(|rest| rest.split_once('"')) else { return false };
    let same = || Some(std::fs::canonicalize(there).ok()? == std::fs::canonicalize(exe).ok()?);
    then.eq_ignore_ascii_case(QUIETLY) && (there.eq_ignore_ascii_case(&exe.to_string_lossy()) || same().unwrap_or(false))
}

/// True only if Windows really will start this copy of the program.
pub fn starts_with_windows() -> bool {
    if store::from_store() {
        return store::starts_with_windows();
    }
    run_entry().zip(std::env::current_exe().ok()).is_some_and(|(entry, exe)| starts(&entry, &exe)) && !switched_off()
}

pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
    if store::from_store() {
        return store::set_starts_with_windows(on);
    }
    if on {
        write_run_entry()?;
        remove_value(APPROVED);
        return Ok(());
    }
    match remove_value(RUN) {
        0 | 2 => Ok(()), // gone, or never there
        result => Err(format!("Windows refused the change (error {result}).")),
    }
}

/// The program was moved: Windows is told where it is now, unless the entry is for another copy that's still there.
pub fn follow_move() {
    // One from the Store never moves, and what it reads there may be about the other copy.
    if store::from_store() {
        return;
    }
    let moved = run_entry().is_some_and(|entry| entry.trim_start_matches('"').split('"').next().is_some_and(|exe| !Path::new(exe).exists()));
    if moved {
        let _ = write_run_entry();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// This test is also the programs in it, when it's started with a word for what they do.
    #[test]
    fn whoever_is_asked_to_stop_finishes_first() {
        const WHAT: &str = "POPUP_TEST_OF_LEAVING";
        let this = "platform::tests::whoever_is_asked_to_stop_finishes_first";
        if let Ok(what) = std::env::var(WHAT) {
            let (does, file) = what.split_once(' ').unwrap();
            call_it("PopupTestOfLeaving");
            if does == "asks" {
                return quit_other();
            }
            let file = PathBuf::from(file);
            let then = move |more: &str| std::fs::write(&file, std::fs::read_to_string(&file).unwrap_or_default() + more).unwrap();
            let (first, last, halfway) = (then.clone(), then.clone(), then);
            crate::ending::before_leaving(move || {
                std::thread::sleep(Duration::from_millis(700));
                first("first ");
            });
            crate::ending::at_last(move || last("last"));
            let under_way = crate::ending::under_way().unwrap();
            start_shell(Window(0), |_| {});
            while crate::ending::under_way().is_some() {
                std::thread::sleep(Duration::from_millis(20));
            }
            // It's to stop, but this isn't over yet.
            std::thread::sleep(Duration::from_millis(300));
            halfway("whole ");
            drop(under_way);
            panic!("it went on");
        }
        let file = std::env::temp_dir().join(format!("popup-leaving-{}", std::process::id()));
        let run = |does: &str| {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command.args(["--exact", this]).env(WHAT, format!("{does} {}", file.display())).stdout(std::process::Stdio::null()).spawn().unwrap()
        };
        for by_windows in [false, true] {
            let mut app = run("works");
            let class = wide("PopupTestOfLeavingTray");
            let window = (0..500).find_map(|_| {
                std::thread::sleep(Duration::from_millis(20));
                Some(unsafe { FindWindowW(class.as_ptr(), ptr::null()) }).filter(|window| !window.is_null())
            });
            if by_windows {
                // Only asked whether it may, and then it doesn't happen after all.
                unsafe { SendMessageW(window.unwrap(), WM_ENDSESSION, 0, 0) };
                assert!(app.try_wait().unwrap().is_none());
                unsafe { SendMessageW(window.unwrap(), WM_ENDSESSION, 1, 0) };
            } else {
                window.unwrap();
                assert!(run("asks").wait().unwrap().success());
            }
            // Whoever asked has waited for it.
            assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), "first whole last", "{by_windows}");
            assert!(app.wait().unwrap().success());
            std::fs::remove_file(&file).unwrap();
        }
    }

    #[test]
    fn the_same_program_is_known_however_its_path_is_written() {
        let folder = std::env::temp_dir().join(format!("popup-starts-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("inside")).unwrap();
        let (exe, other) = (folder.join("Made up.exe"), folder.join("inside").join("Made up.exe"));
        for file in [&exe, &other] {
            std::fs::write(file, b"").unwrap();
        }
        let entry = |path: &Path| format!("\"{}\"{QUIETLY}", path.display());
        let around = folder.join("inside").join("..").join("Made up.exe");
        let answers = [
            starts(&entry(&exe), &exe),
            starts(&entry(&exe).to_uppercase(), &exe),
            starts(&entry(&around), &exe),
            starts(&entry(&exe), &around),
            // Another copy, one that's gone, and one that would open its window.
            starts(&entry(&other), &exe),
            starts(&entry(&folder.join("gone.exe")), &exe),
            starts(&format!("\"{}\"", exe.display()), &exe),
            starts("", &exe),
        ];
        // Also when it can't be found out.
        let gone = Path::new("Z:\\nowhere\\Made up.exe");
        let by_words = starts(&entry(gone), gone);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(answers, [true, true, true, true, false, false, false, false]);
        assert!(by_words);
    }

    #[test]
    fn settings_that_are_bigger_than_the_screen_are_only_placed_once() {
        static PLACED: AtomicIsize = AtomicIsize::new(0);
        unsafe extern "system" fn count(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
            if message == WM_WINDOWPOSCHANGING {
                PLACED.fetch_add(1, Relaxed);
            }
            unsafe { DefSubclassProc(hwnd, message, w, l) }
        }
        let _turn = TURN.lock();
        // It's never shown.
        let hwnd = unsafe { CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), WS_POPUP, 40, 40, 90, 60, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null()) };
        if hwnd.is_null() {
            // No screen here.
            return;
        }
        let window = Window(hwnd as isize);
        window.centre((20_000, 20_000));
        unsafe { SetWindowSubclass(hwnd, Some(count), 2, 0) };
        for _ in 0..5 {
            window.centre((20_000, 20_000));
        }
        assert_eq!(PLACED.load(Relaxed), 0);
        // Another size still counts.
        window.centre((300, 200));
        let mut now: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(hwnd, &mut now) };
        assert_eq!((now.right - now.left, now.bottom - now.top), (300, 200));
        unsafe { DestroyWindow(hwnd) };
        CENTRED.store(false, Relaxed);
    }

    #[test]
    fn a_start_while_the_last_copy_is_still_stopping_waits_for_it() {
        // A name of its own, or it would meet a real one.
        call_it("PopupTestOfStarting");
        let _turn = STARTING.lock();
        let old = unsafe { CreateMutexW(ptr::null(), 0, wide("Local\\PopupTestOfStarting.single-instance").as_ptr()) } as isize;
        assert!(!first_instance(true), "there is one, and a quiet start leaves it at that");
        let stopping = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            unsafe { CloseHandle(old as _) };
        });
        assert!(first_instance(false));
        stopping.join().unwrap();
        unsafe { CloseHandle(ONLY.swap(0, Relaxed) as _) };
    }

    /// It's only somewhere else where someone has moved it.
    #[test]
    fn documents_are_where_windows_has_them() {
        let (mut text, mut size) = ([0u16; 1024], 2048);
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
        // As it's written with names in it, such as %USERPROFILE%, those are filled in.
        let asked = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("Personal").as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
        assert_eq!(asked, 0);
        assert_eq!(documents(), Some(String::from_utf16_lossy(&text[..size as usize / 2 - 1]).into()));
    }

    /// Both tests that are about being the only copy use the same name.
    static STARTING: Mutex<()> = Mutex::new(());

    /// One test at a time: there's one window in front, and one popup being watched.
    pub(crate) static TURN: Mutex<()> = Mutex::new(());

    /// Windows that belong to another thread, as the popup does. They wait off to the side, and aren't shown yet.
    fn made_elsewhere(name: &str, many: usize) -> Vec<Window> {
        let class = wide(&format!("Popup test of {name} {}", std::process::id()));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(DefWindowProcW);
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            for _ in 0..many {
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, -10_000, -10_000, 50, 50, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
                send.send(Window(hwnd as isize)).unwrap();
            }
            drop(send);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        });
        receive.iter().collect()
    }

    fn soon(what: impl Fn() -> bool) -> bool {
        (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            what()
        })
    }

    #[test]
    fn two_messages_in_a_row_both_wait_their_turn() {
        for title in ["one", "two"] {
            notify(Picture { size: 1, dots: vec![0; 4] }, title.into(), String::new());
        }
        assert_eq!(MESSAGES.lock().unwrap().iter().map(|(_, title, _)| title.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    }

    #[test]
    fn a_quiet_start_puts_the_popup_away_but_not_from_under_a_click() {
        let _turn = TURN.lock();
        let popup = made_elsewhere("starting", 1)[0];
        let shown = || unsafe { IsWindowVisible(popup.hwnd()) != 0 };
        unsafe { ShowWindow(popup.hwnd(), SW_SHOWNOACTIVATE) };
        popup.hide_once_drawn();
        assert!(soon(|| !shown()), "it has been drawn");
        // The icon was clicked, and the popup is on its way to the bar.
        watch();
        unsafe { ShowWindow(popup.hwnd(), SW_SHOWNOACTIVATE) };
        assert!(shown() && !popup.visible());
        popup.hide_once_drawn();
        std::thread::sleep(Duration::from_millis(400));
        assert!(shown(), "whoever clicked wants to see it");
        has_focus();
        popup.hide();
    }

    #[test]
    fn a_minimised_window_is_there_again_when_the_app_hears_it_should_close() {
        let _alone = crate::taskbar::SHOWING.lock();
        static MINIMISED: AtomicIsize = AtomicIsize::new(-1);
        unsafe extern "system" fn app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == WM_CLOSE {
                MINIMISED.store(unsafe { IsIconic(hwnd) } as isize, Relaxed);
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, message, w, l) }
        }
        let _turn = TURN.lock();
        unsafe {
            let class = wide(&format!("Popup test of closing {}", std::process::id()));
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(app);
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 10, 10, 50, 50, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
            SetWindowSubclass(hwnd, Some(all_of_it), 1, 0);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            ShowWindow(hwnd, SW_MINIMIZE);
            assert_ne!(IsIconic(hwnd), 0);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
            DestroyWindow(hwnd);
        }
        assert_eq!(MINIMISED.load(Relaxed), 0);
    }

    /// The app looks at every chance, so also while the big window is just being hidden. Taken for lost, it would come back over the menu.
    #[test]
    fn a_big_window_that_makes_way_for_the_menu_is_not_lost() {
        let _alone = crate::taskbar::SHOWING.lock();
        static LOST: AtomicIsize = AtomicIsize::new(-1);
        unsafe extern "system" fn app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == WM_WINDOWPOSCHANGED && unsafe { IsWindowVisible(hwnd) } == 0 {
                LOST.store(Window(hwnd as isize).is_lost() as isize, Relaxed);
            }
            unsafe { DefWindowProcW(hwnd, message, w, l) }
        }
        let _turn = TURN.lock();
        unsafe {
            let class = wide(&format!("Popup test of making way {}", std::process::id()));
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(app);
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 10, 10, 50, 50, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            LOOSE.store(true, Relaxed);
            Window(hwnd as isize).gather();
            assert!(!LOOSE.load(Relaxed) && !SPREAD.load(Relaxed));
            DestroyWindow(hwnd);
        }
        assert_eq!(LOST.load(Relaxed), 0);
    }

    #[test]
    fn a_new_version_can_start_while_this_one_steps_aside() {
        call_it("PopupTestOfStarting");
        let _turn = STARTING.lock();
        assert!(first_instance(true));
        assert!(!first_instance(true), "there's one");
        step_aside();
        assert!(is_aside());
        let new = unsafe { CreateMutexW(ptr::null(), 0, wide("Local\\PopupTestOfStarting.single-instance").as_ptr()) };
        assert_ne!(unsafe { GetLastError() }, ERROR_ALREADY_EXISTS, "it could still be told that there's another");
        // It didn't get far.
        unsafe { CloseHandle(new) };
        come_back(false);
        assert!(!is_aside() && !first_instance(true));
        unsafe { CloseHandle(ONLY.swap(0, Relaxed) as _) };
    }

    /// The window in front goes away. The one before it should get what's typed next.
    #[test]
    fn putting_it_away_by_icon_or_keys_gives_the_focus_back() {
        let _turn = TURN.lock();
        let [before, popup] = made_elsewhere("focus", 2)[..] else { panic!() };
        let _ = SHELL.set(Shell { window: popup, tell: Box::new(|_| {}), taskbar_created: u32::MAX });
        for (message, w, l) in [(TRAY, 0, WM_LBUTTONUP as isize), (WM_HOTKEY, 1, 0)] {
            for window in [before, popup] {
                unsafe { SetWindowPos(window.hwnd(), ptr::null_mut(), 10, 10, 50, 50, SWP_SHOWWINDOW) };
                window.front();
            }
            assert!(soon(|| unsafe { GetForegroundWindow() } == popup.hwnd()));
            unsafe { tray_proc(ptr::null_mut(), message, w, l) };
            assert!(soon(|| !popup.visible()));
            assert!(soon(|| unsafe { GetForegroundWindow() } == before.hwnd()), "by {message}");
        }
    }

    #[test]
    fn a_popup_that_is_slow_to_draw_is_only_seen_once_it_has_its_size() {
        let start = Coming { asked: 1000, sized: None };
        assert!(start.waits(1090) && start.waits(2400) && !start.waits(2500), "for a while, but not for ever");
        let sized = Coming { sized: Some((1500, (360, 386))), ..start };
        assert!(sized.waits(1510) && !sized.waits(1520));

        const WHAT: &str = "POPUP_TEST_OF_COMING";
        if std::env::var_os(WHAT).is_none() {
            // It has an icon and timers of its own, so it's a program of its own.
            let _turn = TURN.lock();
            let this = "platform::tests::a_popup_that_is_slow_to_draw_is_only_seen_once_it_has_its_size";
            let done = std::process::Command::new(std::env::current_exe().unwrap()).args([this, "--exact"]).env(WHAT, "1").output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
            return;
        }
        /// Draws only once, the moment it's shown, and then has nothing more to draw.
        static ONCE: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn app(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == WM_SHOWWINDOW && w != 0 && ONCE.swap(false, Relaxed) {
                Window(hwnd as isize).place(Some((360, 386)));
            }
            unsafe { DefWindowProcW(hwnd, message, w, l) }
        }
        /// Lets the window's thread answer for so long, or until this has been said.
        fn go_on(heard: &std::sync::mpsc::Receiver<Event>, until: Event, most: u64) -> bool {
            let since = std::time::Instant::now();
            while since.elapsed() < Duration::from_millis(most) {
                let mut message: MSG = unsafe { std::mem::zeroed() };
                while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                    unsafe { DispatchMessageW(&message) };
                }
                if heard.try_iter().any(|event| event == until) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            false
        }
        call_it("PopupTestOfComing");
        unsafe {
            let class = wide("Popup test of coming");
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(app);
            kind.lpszClassName = class.as_ptr();
            RegisterClassW(&kind);
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, -10_000, -10_000, 360, 292, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
            let popup = Window(hwnd as isize);
            let high = || {
                let mut rect: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut rect);
                rect.bottom - rect.top
            };
            let (tell, heard) = std::sync::mpsc::channel();
            let tell = Mutex::new(tell);
            start_shell(popup, move |event| {
                let _ = tell.lock().unwrap().send(event);
            });
            PostMessageW(tray_window(), OPEN, 0, 0);
            assert!(!go_on(&heard, Event::Shown, 500), "the app hasn't drawn it yet");
            assert_eq!(high(), 292);
            popup.place(Some((360, 386)));
            // The other thread was still busy with the old size.
            SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 360, 292, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            assert!(go_on(&heard, Event::Shown, 1000), "now it can be seen");
            assert_eq!(high(), 386, "all of it");

            // An app that never gives it a size isn't left out of sight.
            popup.hide();
            HIDDEN_AT.store(0, Relaxed);
            PostMessageW(tray_window(), OPEN, 0, 0);
            assert!(go_on(&heard, Event::Shown, 4000));

            // One that said it right away, before Windows was done showing it, was heard.
            popup.hide();
            HIDDEN_AT.store(0, Relaxed);
            ONCE.store(true, Relaxed);
            PostMessageW(tray_window(), OPEN, 0, 0);
            assert!(go_on(&heard, Event::Shown, 700), "it only says so once");

            // The menu can be had while the settings are open, also minimised.
            for how in [SW_SHOW, SW_MINIMIZE] {
                popup.spread();
                ShowWindow(hwnd, how);
                go_on(&heard, Event::Shown, 300);
                PostMessageW(tray_window(), TRAY, 0, WM_RBUTTONUP as LPARAM);
                assert!(go_on(&heard, Event::Shown, 4000));
                assert!(popup.visible() && IsIconic(hwnd) == 0 && MENU.load(Relaxed) && !SPREAD.load(Relaxed));
                popup.hide();
                HIDDEN_AT.store(0, Relaxed);
            }

            // The wheel brings open settings to the front, also minimised, and otherwise asks for them.
            for how in [SW_SHOW, SW_MINIMIZE] {
                popup.spread();
                ShowWindow(hwnd, how);
                go_on(&heard, Event::Shown, 300);
                PostMessageW(tray_window(), TRAY, 0, WM_MBUTTONUP as LPARAM);
                assert!(!go_on(&heard, Event::Middle, 300), "they're open");
                assert!(popup.visible() && IsIconic(hwnd) == 0 && SPREAD.load(Relaxed));
                popup.gather();
                PostMessageW(tray_window(), TRAY, 0, WM_MBUTTONUP as LPARAM);
                assert!(go_on(&heard, Event::Middle, 1000));
                assert!(!popup.visible(), "that's for the app to do");
            }
        }
    }
}
