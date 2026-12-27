//! What only Windows can do: the icon on the bar, placing the popup over it, starting along with Windows, a quiet message.

use crate::look::ROOM;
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
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

static NAME: OnceLock<&'static str> = OnceLock::new();

/// Before anything else.
pub fn call_it(name: &'static str) {
    let _ = NAME.set(name);
}

fn name() -> &'static str {
    NAME.get().copied().unwrap_or("Popup")
}

/// `<APP>_DIR` puts the files somewhere else, for testing.
pub fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os(format!("{}_DIR", name().to_uppercase())) {
        return folder.into();
    }
    std::env::var_os("APPDATA").map_or_else(|| ".".into(), PathBuf::from).join(name())
}

fn wide(text: &str) -> Vec<u16> {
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
    /// The icon was clicked with the wheel. Nothing opens.
    Middle,
}

// Messages to the icon's window.
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const LATER: u32 = WM_APP + 3;
const LEAVE: u32 = WM_APP + 4;
const ICON: u32 = WM_APP + 5;
// Its timers.
const RETRY: usize = 1;
const UNCLOAK: usize = 2;
/// Space between the popup and the bar, before scaling.
const GAP: f32 = 8.0;

/// Where the popup belongs: x of its icon, and the y its nearest edge keeps.
static ANCHOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static HIDDEN_AT: AtomicU64 = AtomicU64::new(0);
/// Whether the menu was what opened last.
static MENU: AtomicBool = AtomicBool::new(false);
static TRAY_WINDOW: AtomicIsize = AtomicIsize::new(0);
static HAS_ICON: AtomicBool = AtomicBool::new(false);
/// What the icon should be, and the words when pointing at it.
static WANTED: Mutex<Option<(Picture, String)>> = Mutex::new(None);
/// A message that's waiting to be shown.
static MESSAGE: Mutex<Option<(Picture, String, String)>> = Mutex::new(None);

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

// ------------------------------------------------------------ the window

/// A monitor: the part that the bar leaves free, all of it, and the gap and the shadow's room in its own dots.
struct Screen {
    work: RECT,
    whole: RECT,
    gap: i32,
    room: i32,
}

impl Screen {
    fn at(x: i32, y: i32) -> Self {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let scaled = |size: f32| (size * dpi as f32 / 96.0).round() as i32;
            Self { work: info.rcWork, whole: info.rcMonitor, gap: scaled(GAP), room: scaled(ROOM) }
        }
    }
}

/// The window library leaves the top row of dots to Windows, which draws a white line there. This way all of it is ours. Nor may
/// Windows draw a title bar over it, as it does for a moment when the popup gets the focus before `stay_out` has had its say.
unsafe extern "system" fn all_of_it(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    /// Two that Windows sends itself to draw the title bar and the frame. They have no names.
    const DRAW_CAPTION: u32 = 0xAE;
    const DRAW_FRAME: u32 = 0xAF;
    match message {
        WM_NCCALCSIZE if w != 0 => 0,
        WM_NCPAINT | DRAW_CAPTION | DRAW_FRAME => 0,
        // Minus one: take note, but draw nothing.
        WM_NCACTIVATE => unsafe { DefSubclassProc(hwnd, message, w, -1) },
        _ => unsafe { DefSubclassProc(hwnd, message, w, l) },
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
            _ => Self(0),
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
        if self.visible() {
            HIDDEN_AT.store(unsafe { GetTickCount64() }, Relaxed);
        }
        unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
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
            if !self.visible() {
                self.hide();
            }
        });
    }

    /// While cloaked the window draws but isn't seen, so an old picture never flashes up.
    fn cloak(self, on: bool) {
        let on = i32::from(on);
        unsafe { DwmSetWindowAttribute(self.hwnd(), DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
    }

    /// Kept out of the taskbar and Alt+Tab, and without the frame and close button that Windows would draw behind it, which
    /// show through where the popup is clear.
    fn stay_out(self) {
        unsafe {
            let now = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
            let wanted = (now | WS_POPUP as isize) & !((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize);
            if wanted != now {
                SetWindowLongPtrW(self.hwnd(), GWL_STYLE, wanted);
                SetWindowPos(self.hwnd(), ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
            let now = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            let wanted = (now | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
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

    fn show(self) {
        self.cloak(true);
        self.stay_out();
        unsafe { ShowWindow(self.hwnd(), SW_SHOW) };
        self.place(None);
        self.front();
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
            let (x, edge) = anchor().unwrap_or_else(|| {
                let Screen { work, gap, room, .. } = Screen::at(0, 0);
                ((work.left + work.right - w) / 2 + room, work.bottom - gap)
            });
            let Screen { work, whole, gap, room } = Screen::at(x, edge);
            // What's seen is smaller than the window by the shadow's room.
            let (seen_w, seen_h) = (w - 2 * room, h - 2 * room);
            let x = x.min(work.right - seen_w - gap).max(work.left + gap);
            // In the top half it hangs down from a bar along the top, otherwise it stands on the bar.
            let y = if edge < (whole.top + whole.bottom) / 2 { edge } else { edge - seen_h };
            // The screen may have changed since: whatever happens, all of it has to be in view.
            let y = y.min(work.bottom - seen_h).max(work.top);
            let (x, y) = (x - room, y - room);
            if size.is_none() || (now.left, now.top, now.right - now.left, now.bottom - now.top) != (x, y, w, h) {
                SetWindowPos(self.hwnd(), HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            }
        }
    }
}

pub fn anchor() -> Option<(i32, i32)> {
    *ANCHOR.lock().unwrap()
}

pub fn set_anchor(at: Option<(i32, i32)>) {
    *ANCHOR.lock().unwrap() = at;
}

/// How high the popup can be without covering the bar or leaving the screen, in the screen's own dots and without its shadow.
pub fn free_height() -> i32 {
    let (x, edge) = anchor().unwrap_or((0, 0));
    let Screen { work, whole, gap, .. } = Screen::at(x, edge);
    let most = work.bottom - work.top - 2 * gap;
    match anchor() {
        None => most,
        Some(_) if edge < (whole.top + whole.bottom) / 2 => (work.bottom - gap - edge).min(most),
        Some(_) => (edge - work.top - gap).min(most),
    }
}

// ------------------------------------------------------------ the icon

/// The icon was clicked: open above it (or below, for a bar along the top).
fn clicked(shell: &Shell, menu: bool) {
    let window = shell.window;
    unsafe {
        // The click already took the focus, which closed the popup: that was the whole point of it.
        let just_closed = GetTickCount64().saturating_sub(HIDDEN_AT.load(Relaxed)) < 300;
        if (window.visible() || just_closed) && MENU.load(Relaxed) == menu {
            window.hide();
            // It may never have had the focus, and then nothing else would say so.
            (shell.tell)(Event::Closed);
            return;
        }
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let Screen { work, whole, gap, .. } = Screen::at(at.x, at.y);
        let half_bar = gap * 3;
        let down = at.y < (whole.top + whole.bottom) / 2;
        let edge = if down { work.top.max(at.y + half_bar) } else { work.bottom.min(at.y - half_bar) };
        // Not past the side: that would be the next screen.
        set_anchor(Some(((at.x - half_bar).max(whole.left), edge)));
    }
    open(shell, menu);
}

fn open(shell: &Shell, menu: bool) {
    MENU.store(menu, Relaxed);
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
    unsafe {
        // The other copy may only just have been started and have no window yet, or be stopping and have none any more.
        for _ in 0..50 {
            // Held for the life of the process on purpose, if it's ours.
            let ours = CreateMutexW(ptr::null(), 0, wide(&format!("Local\\{}.single-instance", name())).as_ptr());
            let why = GetLastError();
            // Refused: it exists, and belongs to a copy that was started as administrator.
            if why != ERROR_ALREADY_EXISTS && !(ours.is_null() && why == ERROR_ACCESS_DENIED) {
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
            WaitForSingleObject(process, 5000);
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

/// One quiet message from Windows, without a sound, which waits while it's asked not to disturb.
pub fn notify(picture: Picture, title: String, text: String) {
    *MESSAGE.lock().unwrap() = Some((picture, title, text));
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
    let Some((picture, words)) = WANTED.lock().unwrap().clone() else { return false };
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

fn message(hwnd: HWND) {
    if !HAS_ICON.load(Relaxed) {
        return;
    }
    let Some((picture, title, text)) = MESSAGE.lock().unwrap().take() else { return };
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

/// Puts the icon there, or brings it up to date. Windows may refuse while it's still starting, so then it's asked again in a
/// while, and only then: nothing has to wake up once it's there.
fn settle(hwnd: HWND) {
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
    message(hwnd);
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
            WM_LBUTTONUP => clicked(shell, false),
            WM_RBUTTONUP => clicked(shell, true),
            WM_MBUTTONUP => (shell.tell)(Event::Middle),
            _ => {}
        },
        OPEN => open(shell, w == 1),
        LATER => unsafe {
            SetTimer(hwnd, w, l as u32, None);
        },
        WM_TIMER if w == UNCLOAK => {
            unsafe { KillTimer(hwnd, UNCLOAK) };
            shell.window.cloak(false);
            (shell.tell)(Event::Shown);
        }
        WM_TIMER | ICON => settle(hwnd),
        LEAVE => leave(),
        // Only the app itself decides when the icon goes.
        WM_CLOSE => {}
        // The bar was restarted or replaced, and has forgotten every icon.
        _ if message == shell.taskbar_created => {
            HAS_ICON.store(false, Relaxed);
            settle(hwnd);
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
        let _ = send.send(());
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    });
    let _ = receive.recv();
}

/// Takes the icon off the bar and stops. Everything worth keeping has been saved by then.
pub fn leave() -> ! {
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

/// True only if Windows really will start this copy of the program.
pub fn starts_with_windows() -> bool {
    let ours = run_command().unwrap_or_default();
    run_entry().is_some_and(|entry| entry.eq_ignore_ascii_case(&ours)) && !switched_off()
}

pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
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
    let moved = run_entry().is_some_and(|entry| entry.trim_start_matches('"').split('"').next().is_some_and(|exe| !Path::new(exe).exists()));
    if moved {
        let _ = write_run_entry();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_while_the_last_copy_is_still_stopping_waits_for_it() {
        // A name of its own, or it would meet a real one.
        call_it("PopupTestOfStarting");
        let old = unsafe { CreateMutexW(ptr::null(), 0, wide("Local\\PopupTestOfStarting.single-instance").as_ptr()) } as isize;
        assert!(!first_instance(true), "there is one, and a quiet start leaves it at that");
        let stopping = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            unsafe { CloseHandle(old as _) };
        });
        assert!(first_instance(false));
        stopping.join().unwrap();
    }
}
