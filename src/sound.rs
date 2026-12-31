//! Windows' own sound: which outputs there are, which programs play on them and how loud. One thread does all of it. It sleeps
//! until Windows says something changed or somebody asks something, and only looks at how loud things are while the popup is open.

use crate::{
    mix::{self, Hush, Kind, Output, State, Stream, Whole},
    sonar::{self, Routes},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::{CloseHandle, E_NOTIMPL, HANDLE, PROPERTYKEY, STILL_ACTIVE},
    Media::Audio::{Endpoints::*, *},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW},
    System::{Com::*, Threading::*, WinRT::RoGetActivationFactory},
};
use windows_core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, Result, implement, interface};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The popup opened or closed.
    Watch(bool),
    Output(String),
    Input(String),
    Volume(String, u8),
    Mute(String, bool),
    /// A program's own output, or nothing for the same as all others.
    Own(String, Option<String>),
    WholeVolume(u8),
    WholeMute(bool),
    /// The microphone's.
    TalkVolume(u8),
    TalkMute(bool),
    Rules(Rules),
    /// Where calls went, see `Kept::calls`, if that was only read by now.
    Calls(BTreeMap<String, String>),
    /// How the microphones were left the last time, see `Kept::hush`. Nothing if that was never written down.
    Hushed(Option<Hush>),
    /// Windows said that something changed.
    Look,
    /// The same, but only about programs or how loud something is. Windows takes long to say which devices there are, and those are
    /// still the same.
    Programs,
    /// Sonar said where it sends things, or didn't answer.
    Sonar(Option<Routes>),
}

/// What the settings say about how things are done.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// How long a program that has gone quiet stays, in seconds.
    pub stays: u64,
    /// Whether calls go along to another output.
    pub calls_along: bool,
    /// The keys of programs that never show up. They're told about all the same, as the settings have them.
    pub hidden: BTreeSet<String>,
    /// Whether programs can have an output of their own, and which were given one here. Switched off, those lose it again.
    pub own: bool,
    pub given: BTreeMap<String, String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self { stays: mix::STAYS, calls_along: true, hidden: BTreeSet::new(), own: false, given: BTreeMap::new() }
    }
}

/// Goes along with every change made here, so that Windows' message about it can be told apart.
const OURS: GUID = GUID::from_u128(0x6d697865_7220_4d61_7469_737365203031);

// Windows has no official way to choose the output for everything. This is the one that every program like this uses. The first
// ten aren't used and only keep their places.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

// The same goes for the output of a single program: this is what Windows' own volume mixer uses. Only the two at the end are used here.
macro_rules! own_policy {
    ($name:ident, $id:literal) => {
        #[interface($id)]
        unsafe trait $name: IUnknown {
            fn a(&self) -> HRESULT; fn b(&self) -> HRESULT; fn c(&self) -> HRESULT; fn d(&self) -> HRESULT; fn e(&self) -> HRESULT;
            fn f(&self) -> HRESULT; fn g(&self) -> HRESULT; fn h(&self) -> HRESULT; fn i(&self) -> HRESULT; fn j(&self) -> HRESULT;
            fn k(&self) -> HRESULT; fn l(&self) -> HRESULT; fn m(&self) -> HRESULT; fn n(&self) -> HRESULT; fn o(&self) -> HRESULT;
            fn p(&self) -> HRESULT; fn q(&self) -> HRESULT; fn r(&self) -> HRESULT; fn s(&self) -> HRESULT; fn t(&self) -> HRESULT;
            fn u(&self) -> HRESULT; fn v(&self) -> HRESULT;
            fn set_own(&self, process: u32, flow: EDataFlow, role: ERole, output: *mut core::ffi::c_void) -> HRESULT;
            fn get_own(&self, process: u32, flow: EDataFlow, role: ERole, output: *mut *mut core::ffi::c_void) -> HRESULT;
        }
    };
}
own_policy!(IOwnPolicy, "ab3d4648-e242-459f-b02f-541c70306324");
// As it was called before Windows 11.
own_policy!(IOwnPolicyBefore, "2a59116d-6c4f-45e0-a74f-707e3fef9258");

/// Windows has a longer name for an output here.
const OWN_START: &str = r"\\?\SWD#MMDEVAPI#";
const OWN_END: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

fn own_policy() -> Result<IOwnPolicy> {
    let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
    // Both have the same parts in the same places.
    unsafe { RoGetActivationFactory(&name).or_else(|_| RoGetActivationFactory::<IOwnPolicyBefore>(&name).map(|before| IOwnPolicy::from_raw(before.into_raw()))) }
}

impl IOwnPolicy {
    /// The output a program was given, if it was.
    fn own(&self, process: u32) -> Result<Option<String>> {
        let mut name = HSTRING::new();
        unsafe { self.get_own(process, eRender, eMultimedia, (&raw mut name).cast()).ok()? };
        let name = name.to_string();
        Ok((!name.is_empty()).then(|| name.trim_start_matches(OWN_START).trim_end_matches(OWN_END).to_owned()))
    }

    fn give(&self, process: u32, output: Option<&str>) -> Result<()> {
        let name = output.map(|id| HSTRING::from(format!("{OWN_START}{id}{OWN_END}"))).unwrap_or_default();
        // It stays ours, and an empty one is nothing at all.
        let raw = || unsafe { core::mem::transmute_copy::<HSTRING, *mut core::ffi::c_void>(&name) };
        unsafe {
            self.set_own(process, eRender, eMultimedia, raw()).ok()?;
            self.set_own(process, eRender, eConsole, raw()).ok()?;
            // Calls belong to the program as well. Windows' own mixer leaves them out, so nothing depends on it.
            let _ = self.set_own(process, eRender, eCommunications, raw());
        }
        Ok(())
    }
}

/// Hears from Windows. It only passes on that there's something to look at: these calls come on Windows' own threads.
#[implement(IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents, IAudioEndpointVolumeCallback)]
struct Ear(mpsc::Sender<Ask>);

impl Ear {
    fn look(&self) -> Result<()> {
        let _ = self.0.send(Ask::Look);
        Ok(())
    }

    fn programs(&self) -> Result<()> {
        let _ = self.0.send(Ask::Programs);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.look()
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.look()
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.look()
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.look()
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        if *key == PKEY_Device_FriendlyName { self.look() } else { Ok(()) }
    }
}

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, what: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if unsafe { what.as_ref() }.is_some_and(|what| what.guidEventContext == OURS) { Ok(()) } else { self.programs() }
    }
}

impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, _: windows_core::Ref<'_, IAudioSessionControl>) -> Result<()> {
        self.programs()
    }
}

impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, by: *const GUID) -> Result<()> {
        if unsafe { by.as_ref() } == Some(&OURS) { Ok(()) } else { self.programs() }
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.programs()
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.look()
    }
}

/// An output that's plugged in and listened to.
struct Place {
    output: Output,
    manager: IAudioSessionManager2,
    ear: IAudioSessionNotification,
    whole: IAudioEndpointVolume,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.ear) };
    }
}

/// The microphone in use. It's listened to, as the icon says when it's muted.
struct Talk {
    id: String,
    whole: IAudioEndpointVolume,
    ear: IAudioEndpointVolumeCallback,
    /// Whether it's muted or not like the one before it. Until then it only just took over.
    settled: bool,
}

impl Drop for Talk {
    fn drop(&mut self) {
        let _ = unsafe { self.whole.UnregisterControlChangeNotify(&self.ear) };
    }
}

struct Session {
    stream: Stream,
    /// Which process made it, or 0 if nobody knows.
    process: u32,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
    ear: IAudioSessionEvents,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { self.control.UnregisterAudioSessionNotification(&self.ear) };
    }
}

fn text(from: PWSTR) -> String {
    // Windows made it for us, and wants it given back.
    unsafe {
        let text = from.to_string().unwrap_or_default();
        CoTaskMemFree(Some(from.0.cast()));
        text
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn described_output(device: &IMMDevice) -> Result<Output> {
    let id = text(unsafe { device.GetId()? });
    // Opened once for all that's asked: Windows takes longer for that than for the answers.
    let about = unsafe { device.OpenPropertyStore(STGM_READ) };
    let property = |key: &PROPERTYKEY| about.as_ref().ok().and_then(|about| unsafe { about.GetValue(key) }.ok()).map(|value| value.to_string()).unwrap_or_default();
    let full = property(&PKEY_Device_FriendlyName);
    let kind = Kind::guess(property(&PKEY_AudioEndpoint_FormFactor).parse().unwrap_or(1), &full);
    let output = Output::new(&id, &mix::short_name(&full), kind);
    Ok(Output { made_up: mix::is_made_up(&full), full, ..output })
}

/// Turns `\Device\HarddiskVolume3\...` into `C:\...`.
fn on_a_drive(path: &str) -> String {
    for letter in 'A'..='Z' {
        let mut to = [0u16; 512];
        let long = unsafe { QueryDosDeviceW(PCWSTR(wide(&format!("{letter}:")).as_ptr()), Some(&mut to)) };
        if long > 0 {
            let device = String::from_utf16_lossy(to.split(|c| *c == 0).next().unwrap_or_default());
            if let Some(rest) = path.strip_prefix(&device).filter(|rest| rest.starts_with('\\')) {
                return format!("{letter}:{rest}");
            }
        }
    }
    path.to_owned()
}

/// The file in a session's own name: `{output}|\Device\...\steam.exe%b{...}|1%b16756`. The last %b counts, as a folder may have one
/// too. Store apps and sessions shared by several programs have something else there.
fn path_in(instance: &str) -> Option<&str> {
    instance.split('|').nth(1)?.rsplit_once("%b").map(|(path, _)| path).filter(|path| path.starts_with('\\'))
}

fn is_this(path: &str) -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().eq_ignore_ascii_case(path))
}

/// The file of the program that a session belongs to.
fn program(control: &IAudioSessionControl2, instance: &str) -> String {
    path_in(instance).map(on_a_drive).or_else(|| of_process(control, |process| file_of(process, PROCESS_NAME_WIN32))).unwrap_or_default()
}

/// Asks something of the process that made a session, if Windows still knows it.
fn of_process<T>(control: &IAudioSessionControl2, ask: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let process = control.GetProcessId().and_then(|id| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)).ok()?;
        let answer = ask(process);
        let _ = CloseHandle(process);
        answer
    }
}

fn file_of(process: HANDLE, form: PROCESS_NAME_FORMAT) -> Option<String> {
    let (mut path, mut long) = ([0u16; 1024], 1024);
    unsafe { QueryFullProcessImageNameW(process, form, PWSTR(path.as_mut_ptr()), &mut long) }.ok().map(|()| String::from_utf16_lossy(&path[..long as usize]))
}

/// Windows knows a process for as long as anybody holds on to it, also after it ended.
fn still_runs(process: HANDLE) -> bool {
    let mut code = 0;
    unsafe { GetExitCodeProcess(process, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32
}

/// Whether the program in a session's name was deleted, as Windows may still list it. One that runs is there whatever became of its
/// file, and only for others is the disk looked at. If that can't be read, or it's on a network, nobody knows, so it stays.
fn is_gone(control: &IAudioSessionControl2, path: &str) -> bool {
    // This form is as it was when the program started, also after an update gave its file another name.
    if of_process(control, |process| file_of(process, PROCESS_NAME_NATIVE).filter(|_| still_runs(process))).is_some_and(|runs| runs.eq_ignore_ascii_case(path)) {
        return false;
    }
    let path = on_a_drive(path);
    // No such file, and no such folder.
    !path.starts_with('\\') && std::fs::metadata(path).is_err_and(|why| matches!(why.raw_os_error(), Some(2 | 3)))
}

/// What Steam calls a game, as the game itself often doesn't say: PUBG's file is only "TslGame". It's in a small file of Steam's
/// own next to the games, `appmanifest_578080.acf`, which has the game's folder and its name.
fn steam_name(path: &str) -> Option<String> {
    // Lowering only plain letters leaves everything in its place.
    let at = path.to_ascii_lowercase().rfind("\\steamapps\\common\\")?;
    let (apps, folder) = (&path[..at + "\\steamapps".len()], path[at + "\\steamapps\\common\\".len()..].split_once('\\')?.0);
    let said = |text: &str, what: &str| {
        let line = text.lines().find_map(|line| line.trim().strip_prefix(what))?;
        line.trim().strip_prefix('"')?.strip_suffix('"').map(str::to_owned)
    };
    let files = std::fs::read_dir(apps).ok()?.flatten().filter(|file| file.file_name().to_str().is_some_and(|name| name.starts_with("appmanifest_") && name.ends_with(".acf")));
    let games = files.filter_map(|file| std::fs::read_to_string(file.path()).ok()).filter(|text| said(text, "\"installdir\"").is_some_and(|there| there.eq_ignore_ascii_case(folder)));
    // An extra part of a game, such as its multiplayer, may be in the same folder under a longer name.
    games.filter_map(|text| said(&text, "\"name\"")).map(|name| name.replace(['®', '™'], "")).filter(|name| !name.is_empty()).min_by_key(|name| name.chars().count())
}

/// What Steam calls it if it's a game of theirs, what it calls itself, or its file's name without the ending.
pub fn program_name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    let plain = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).to_owned();
    steam_name(path).or_else(|| described(path)).filter(|name| !name.is_empty() && name.chars().count() <= 40).unwrap_or(plain)
}

fn described(path: &str) -> Option<String> {
    details(path, ["FileDescription"]).map(|[text]| text)
}

/// What a program's file says about itself, with nothing for what it doesn't say. `None` if it says nothing at all or can't be read.
fn details<const N: usize>(path: &str, what: [&str; N]) -> Option<[String; N]> {
    let path = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, data.as_mut_ptr().cast()).ok()?;
        let ask = |what: &str| {
            let (mut at, mut long) = (std::ptr::null_mut(), 0);
            VerQueryValueW(data.as_ptr().cast(), PCWSTR(wide(what).as_ptr()), &mut at, &mut long).as_bool().then_some((at.cast::<u16>(), long as usize)).filter(|(at, long)| !at.is_null() && *long > 0)
        };
        // Two numbers of two bytes each.
        let (tongue, _) = ask("\\VarFileInfo\\Translation").filter(|(_, long)| *long >= 4)?;
        let (tongue, letters) = (*tongue, *tongue.add(1));
        Some(what.map(|what| {
            let Some((at, long)) = ask(&format!("\\StringFileInfo\\{tongue:04x}{letters:04x}\\{what}")) else { return String::new() };
            String::from_utf16_lossy(std::slice::from_raw_parts(at, long)).trim_matches(['\0', ' ']).to_owned()
        }))
    }
}

/// Whether a file is a copy of Mixer, by what it says about itself: it may be called anything and be anywhere.
pub fn is_mixer(path: &str) -> bool {
    is_this(path) || details(path, ["Comments", "ProductName", "FileDescription", "OriginalFilename", "CompanyName", "FileVersion"]).is_some_and(|says| says_mixer(says.each_ref().map(String::as_str)))
}

/// Every copy later than 0.4.0 says where it's from. Those before are known by how little they said, as others may be called Mixer too. One
/// for testing has a longer name, such as MixerTest.
fn says_mixer([from, name, about, file, maker, version]: [&str; 6]) -> bool {
    from == env!("CARGO_PKG_REPOSITORY") || from.is_empty() && maker.is_empty() && version.starts_with("0.") && name.starts_with(crate::NAME) && about == name && file.strip_suffix(".exe") == Some(name)
}

/// How loud a whole output or microphone is, if it's still there.
fn level(of: &IAudioEndpointVolume) -> Option<Whole> {
    unsafe { Some(Whole { volume: mix::percent(of.GetMasterVolumeLevelScalar().ok()?), muted: of.GetMute().ok()?.as_bool() }) }
}

/// A program that was given another output a moment ago.
struct Going {
    /// Where to. Without one of its own, that's where all others are.
    to: Option<String>,
    own: bool,
    since: u64,
    /// What it had at the time, also what was paused. Most programs take those along, but some go on with them until they're started again.
    before: Vec<String>,
    /// How loud it was, or was made since. Windows keeps that for each output, and nobody wants to be startled by the new one.
    volume: f32,
}

impl Going {
    /// Where it should play by now. The rest may have gone elsewhere since.
    fn goal<'a>(&'a self, current: Option<&'a str>) -> Option<&'a str> {
        if self.own { self.to.as_deref() } else { current }
    }
}

/// How many seconds a program gets to move before that's said.
const MOVES: u64 = 2;

/// What Windows said about devices the last time it was asked.
#[derive(Clone)]
struct Known {
    /// Those that are plugged in come first and are listened to, then those that are switched off.
    outputs: Vec<Output>,
    mics: Vec<Output>,
    current: Option<String>,
    mic: Option<String>,
}

struct Sound {
    devices: IMMDeviceEnumerator,
    /// Nothing if it has to be asked again.
    known: Option<Known>,
    ear: mpsc::Sender<Ask>,
    places: HashMap<String, Place>,
    /// By Windows' own name for each. In order, so that of two that are alike it's always the same one that speaks for a program.
    sessions: BTreeMap<String, Session>,
    /// When each program made sound the last time, by its file. Windows may give it a new session at any time, which knows nothing of that.
    heard: HashMap<String, u64>,
    names: HashMap<String, String>,
    /// Which files are copies of Mixer, by the names that sessions have for them. Each is only read once.
    mixers: HashMap<String, bool>,
    /// Programs that were muted here, or no longer, by their key. Windows keeps that for each output, but here it counts everywhere.
    hushed: HashMap<String, bool>,
    talk: Option<Talk>,
    /// Another one that Windows has for calls. Muted counts for both.
    calls_talk: Option<Talk>,
    /// Whether the microphone is meant to be muted, whichever it is.
    hush: Hush,
    /// What was written down about that is known by now, so this may take its place.
    hush_read: bool,
    /// There was nothing to know.
    hush_new: bool,
    /// Somebody muted it or not since the start, and that's newer than what was written down.
    hush_said: bool,
    /// Whether those in use were muted the last time. If that's different now, somebody else did it.
    hush_seen: Option<bool>,
    rules: Rules,
    /// Where calls went, see `Kept::calls`.
    calls: BTreeMap<String, String>,
    begun: Instant,
    /// Seconds that a test skips. Going back in time instead fails on a PC that was only just switched on.
    #[cfg(test)]
    skipped: u64,
    refused: bool,
    /// An output is there but couldn't be listened to, as when Windows' sound is only just starting.
    trouble: bool,
    /// Made anew each time. Tests have their own, so that they never change this PC's output.
    policy: fn() -> Result<IPolicyConfig>,
    own_policy: fn() -> Result<IOwnPolicy>,
    /// Kept while it works, as it's asked about every program at every look.
    owns: Option<IOwnPolicy>,
    going: HashMap<String, Going>,
    routes: Routes,
    /// Everything there was the last time, to ask Sonar again when that changes. Tests don't ask the real one.
    before: Vec<String>,
    ask_sonar: fn(mpsc::Sender<Ask>, Duration),
    /// Until when it's no use to ask it again, in seconds.
    sonar_later: u64,
}

/// It may take a moment, and nothing waits for it.
fn ask_sonar(tell: mpsc::Sender<Ask>, later: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(later);
        tell.send(Ask::Sonar(sonar::ask()))
    });
}

/// Started along with Windows, Mixer is there before Sonar answers. So for a while it's asked again, this many seconds apart.
const SONAR_STARTS: u64 = 120;
const SONAR_AGAIN: u64 = 10;

impl Sound {
    fn new(ear: mpsc::Sender<Ask>, calls: BTreeMap<String, String>) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let hears: IMMNotificationClient = Ear(ear.clone()).into();
            // For as long as the program runs.
            devices.RegisterEndpointNotificationCallback(&hears)?;
            std::mem::forget(hears);
            Ok(Self { ask_sonar, own_policy, ..Self::on(devices, ear, calls, || CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)) })
        }
    }

    fn on(devices: IMMDeviceEnumerator, ear: mpsc::Sender<Ask>, calls: BTreeMap<String, String>, policy: fn() -> Result<IPolicyConfig>) -> Self {
        Self { devices, known: None, ear, places: HashMap::new(), sessions: BTreeMap::new(), heard: HashMap::new(), names: HashMap::new(), mixers: HashMap::new(), hushed: HashMap::new(), talk: None, calls_talk: None, hush: Hush::default(), hush_read: false, hush_new: true, hush_said: false, hush_seen: None, rules: Rules::default(), calls, begun: Instant::now(), #[cfg(test)] skipped: 0, refused: false, trouble: false, policy, own_policy: || Err(E_NOTIMPL.into()), owns: None, going: HashMap::new(), routes: Routes::new(), before: Vec::new(), ask_sonar: |_, _| (), sonar_later: 0 }
    }

    /// In seconds since the start.
    fn now(&self) -> u64 {
        let now = self.begun.elapsed().as_secs();
        #[cfg(test)]
        let now = now + self.skipped;
        now
    }

    fn default(&self, role: ERole) -> Option<String> {
        self.default_of(eRender, role)
    }

    fn default_of(&self, flow: EDataFlow, role: ERole) -> Option<String> {
        unsafe { self.devices.GetDefaultAudioEndpoint(flow, role).and_then(|device| device.GetId()) }.ok().map(text)
    }

    /// The output in use, without asking Windows if it's known.
    fn current(&self) -> Option<String> {
        self.known.as_ref().map_or_else(|| self.default(eMultimedia), |known| known.current.clone())
    }

    /// Goes over the programs only, as long as all devices are still there and answer.
    fn look_at_programs(&mut self) -> State {
        let now = self.now();
        for Session { stream, .. } in self.sessions.values() {
            if let Some(at) = if stream.playing { Some(now) } else { stream.heard } {
                let last = self.heard.entry(stream.path.clone()).or_default();
                *last = at.max(*last);
            }
        }
        let answers = |talk: &Option<Talk>| talk.as_ref().is_none_or(|talk| level(&talk.whole).is_some());
        let sessions = |place: &Place| unsafe { place.whole.GetMute().and_then(|_| place.manager.GetSessionEnumerator()).ok() };
        let found = self.known.as_ref().filter(|_| !self.trouble && answers(&self.talk) && answers(&self.calls_talk)).and_then(|known| {
            let on = known.outputs.iter().filter(|o| !o.off);
            on.map(|o| Some((o.id.clone(), Some(sessions(self.places.get(&o.id)?)?)))).collect::<Option<Vec<_>>>()
        });
        let Some(found) = found else { return self.look() };
        self.listen_to_programs(&found, now);
        self.state(now)
    }

    /// Goes over all outputs and programs, and starts or stops listening to what came or went.
    fn look(&mut self) -> State {
        let mut found = Vec::new();
        let all = unsafe { self.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) };
        self.trouble = all.is_err();
        if let Ok(all) = all {
            for i in 0..unsafe { all.GetCount() }.unwrap_or(0) {
                // Whatever is unplugged at this very moment is left out.
                match unsafe { all.Item(i) }.and_then(|device| self.place(&device)) {
                    Ok(place) => {
                        self.trouble |= place.1.is_none();
                        found.push(place);
                    }
                    Err(_) => self.trouble = true,
                }
            }
        }
        self.places.retain(|id, _| found.iter().any(|(there, _)| there == id));
        let now = self.now();
        self.listen_to_programs(&found, now);
        let there: Vec<String> = found.into_iter().map(|(id, _)| id).collect();
        self.look_at_devices(&there);
        self.state(now)
    }

    fn listen_to_programs(&mut self, found: &[(String, Option<IAudioSessionEnumerator>)], now: u64) {
        let mut seen = Vec::new();
        for (id, all) in found {
            let Some(all) = all else { continue };
            for i in 0..unsafe { all.GetCount() }.unwrap_or(0) {
                if let Ok(control) = unsafe { all.GetSession(i) }
                    && let Ok(Some(name)) = self.session(id, &control, now)
                {
                    seen.push(name);
                }
            }
        }
        self.sessions.retain(|name, _| seen.contains(name));
    }

    /// Those that Windows has in one of its lists, without listening to them.
    fn list(&self, flow: EDataFlow, state: DEVICE_STATE) -> Vec<Output> {
        let Ok(all) = (unsafe { self.devices.EnumAudioEndpoints(flow, state) }) else { return Vec::new() };
        let count = unsafe { all.GetCount() }.unwrap_or(0);
        (0..count).filter_map(|i| unsafe { all.Item(i) }.ok()).filter_map(|device| described_output(&device).ok()).collect()
    }

    /// Listens to an output if that isn't done yet. With what plays there, if Windows will say.
    fn place(&mut self, device: &IMMDevice) -> Result<(String, Option<IAudioSessionEnumerator>)> {
        unsafe {
            let output = described_output(device)?;
            let id = output.id.clone();
            if let Some(place) = self.places.get_mut(&id) {
                if let (Ok(all), Ok(_)) = (place.manager.GetSessionEnumerator(), place.whole.GetMute()) {
                    place.output = output;
                    return Ok((id, Some(all)));
                }
                // It went and came back between two looks, or Windows' sound was started again. What there was of it is dead for good.
                self.places.remove(&id);
                self.sessions.retain(|_, session| session.stream.output != id);
            }
            let (manager, whole): (IAudioSessionManager2, _) = (device.Activate(CLSCTX_ALL, None)?, device.Activate(CLSCTX_ALL, None)?);
            let ear: IAudioSessionNotification = Ear(self.ear.clone()).into();
            manager.RegisterSessionNotification(&ear)?;
            let all = manager.GetSessionEnumerator().ok();
            self.places.insert(id.clone(), Place { output, manager, ear, whole });
            Ok((id, all))
        }
    }

    /// `None` for what isn't a program that's still there.
    fn session(&mut self, output: &str, control: &IAudioSessionControl, now: u64) -> Result<Option<String>> {
        unsafe {
            let control: IAudioSessionControl2 = control.cast()?;
            let state = control.GetState()?;
            // Zero is yes: it's Windows' own dings.
            if state == AudioSessionStateExpired || control.IsSystemSoundsSession().0 == 0 {
                return Ok(None);
            }
            let name = text(control.GetSessionInstanceIdentifier()?);
            // Its own small sounds don't make it a program that plays, nor do those of another copy, which Windows may still list long
            // after it was closed.
            if let Some(path) = path_in(&name)
                && (*self.mixers.entry(path.to_owned()).or_insert_with(|| is_mixer(&on_a_drive(path))) || state != AudioSessionStateActive && is_gone(&control, path))
            {
                return Ok(None);
            }
            // A program that stopped and began again between two looks has a new one by the same name, and the old one does nothing.
            let dead = |old: &Session| old.control.GetState().map_or(true, |state| state == AudioSessionStateExpired);
            if self.sessions.get(&name).is_some_and(dead) {
                self.sessions.remove(&name);
            }
            if !self.sessions.contains_key(&name) {
                let (volume, meter): (ISimpleAudioVolume, _) = (control.cast()?, control.cast()?);
                let ear: IAudioSessionEvents = Ear(self.ear.clone()).into();
                control.RegisterAudioSessionNotification(&ear)?;
                let path = program(&control, &name);
                if let Some(on) = self.hushed.get(&mix::key(&path)) {
                    let _ = volume.SetMute(*on, &OURS);
                }
                if let Some(going) = self.going.get(&mix::key(&path)).filter(|going| going.to.as_deref() == Some(output)) {
                    let _ = volume.SetMasterVolume(going.volume, &OURS);
                }
                let process = control.GetProcessId().unwrap_or(0);
                // Only for one that takes the place of others. Beside those, the one that was heard goes on speaking for the program.
                let heard = if self.sessions.values().any(|s| s.stream.path == path && !dead(s)) { None } else { self.heard.get(&path).copied() };
                let stream = Stream { path, output: output.to_owned(), volume: 1.0, muted: volume.GetMute().is_ok_and(BOOL::as_bool), playing: false, heard };
                self.sessions.insert(name.clone(), Session { stream, process, control, volume, meter, ear });
            }
            if let Some(session) = self.sessions.get_mut(&name) {
                let stream = &mut session.stream;
                // Asked again: it may have begun just before anybody listened, and then nothing would ever say so.
                let playing = session.control.GetState()? == AudioSessionStateActive;
                // When it began, or when it stopped: whichever was last.
                if playing != stream.playing {
                    stream.heard = Some(now);
                }
                stream.playing = playing;
                stream.volume = session.volume.GetMasterVolume()?;
                let muted = session.volume.GetMute()?.as_bool();
                if muted != stream.muted {
                    // Somebody did that in Windows, and what was said here no longer counts.
                    self.hushed.remove(&mix::key(&stream.path));
                }
                stream.muted = muted;
            }
            Ok(Some(name))
        }
    }

    /// Which devices there are besides the outputs that are listened to, and which are in use.
    fn look_at_devices(&mut self, there: &[String]) {
        let mut outputs: Vec<Output> = there.iter().filter_map(|id| self.places.get(id)).map(|place| place.output.clone()).collect();
        // A screen that's switched off is worth showing, as people forget that it has speakers. Of the rest there are too many.
        outputs.extend(self.list(eRender, DEVICE_STATE_DISABLED).into_iter().filter(|o| o.kind == Kind::Screen).map(|o| Output { off: true, ..o }));
        let mics: Vec<Output> = self.list(eCapture, DEVICE_STATE_ACTIVE).into_iter().map(|o| Output { kind: Kind::Mic, ..o }).collect();
        let all: Vec<String> = outputs.iter().chain(&mics).map(|o| o.id.clone()).collect();
        if all != self.before {
            self.before = all;
            if outputs.iter().any(|o| o.sonar().is_some()) {
                (self.ask_sonar)(self.ear.clone(), Duration::ZERO);
            }
        }
        let mic = self.default_of(eCapture, eMultimedia);
        let current = self.default(eMultimedia);
        self.listen_to_mic(mic.as_deref());
        // One that's there but can't be listened to yet. Its volume and whether it's muted would stay unknown until a device changes.
        self.trouble |= mic.is_some() && self.talk.is_none();
        self.known = Some(Known { outputs, mics, current, mic });
    }

    fn state(&mut self, now: u64) -> State {
        let Some(Known { mut outputs, mut mics, current, mic }) = self.known.clone() else { return State::default() };
        for one in outputs.iter_mut().chain(&mut mics) {
            one.behind = one.sonar().and_then(|role| self.routes.get(role)).cloned();
        }
        let streams: Vec<Stream> = self.sessions.values().map(|session| session.stream.clone()).collect();
        for stream in &streams {
            if !self.names.contains_key(&stream.path) {
                self.names.insert(stream.path.clone(), program_name(&stream.path));
            }
        }
        let mut apps = mix::apps(&streams, &outputs, current.as_deref(), (now, self.rules.stays), &self.rules.hidden, |path| self.names.get(path).cloned().unwrap_or_default());
        self.follow_going(current.as_deref(), now);
        self.hear_mute();
        let undone = if self.rules.own {
            for app in &mut apps {
                app.own = self.own_of(&app.key).ok().flatten();
                app.late = self.is_late(&app.key, current.as_deref(), now);
            }
            Vec::new()
        } else {
            self.take_back()
        };
        State { undone, apps, whole: self.whole(current.as_deref()), talk: self.talk(), outputs, current, mics, mic, refused: self.refused, every: false, hush: self.hush_read.then(|| self.hush.clone()) }
    }

    /// Every process that plays for a program.
    fn processes_of(&self, key: &str) -> BTreeSet<u32> {
        self.sessions.values().filter(|s| s.process != 0 && mix::key(&s.stream.path) == key).map(|s| s.process).collect()
    }

    fn owns(&mut self) -> Result<IOwnPolicy> {
        if self.owns.is_none() {
            self.owns = Some((self.own_policy)()?);
        }
        self.owns.clone().ok_or_else(|| E_NOTIMPL.into())
    }

    /// The output that a program was given, here or in Windows. Windows has it by the program's file, so any of its processes will do.
    fn own_of(&mut self, key: &str) -> Result<Option<String>> {
        let owns = self.owns()?;
        let mut answer = Err(E_NOTIMPL.into());
        for process in self.processes_of(key) {
            answer = owns.own(process);
            if answer.is_ok() {
                return answer;
            }
        }
        // It may be Windows' sound that was started again, and then this one is dead.
        self.owns = None;
        answer
    }

    /// Whether a program still plays where it was, a while after it was given another output.
    fn is_late(&self, key: &str, current: Option<&str>, now: u64) -> bool {
        self.going.get(key).is_some_and(|going| now >= going.since + MOVES && self.stays(going, current))
    }

    fn stays(&self, going: &Going, current: Option<&str>) -> bool {
        going.before.iter().filter_map(|name| self.sessions.get(name)).any(|s| s.stream.playing && Some(s.stream.output.as_str()) != going.goal(current))
    }

    /// Forgets those that got there. One that's paused or closed may still play where it was, or be as loud as Windows likes on the new one.
    fn follow_going(&mut self, current: Option<&str>, now: u64) {
        let mut going = std::mem::take(&mut self.going);
        going.retain(|key, going| {
            let there = self.sessions.values().any(|s| s.stream.playing && Some(s.stream.output.as_str()) == going.goal(current) && mix::key(&s.stream.path) == *key);
            now < going.since + MOVES || !there || self.stays(going, current)
        });
        self.going = going;
    }

    /// Until somebody has to look again because of that, in seconds.
    fn until_late(&self, now: u64) -> Option<u64> {
        self.going.values().map(|going| going.since + MOVES).filter(|at| *at > now).map(|at| at - now).min()
    }

    /// Gives a program its own output, or takes it away. False if Windows doesn't.
    fn give(&mut self, key: &str, to: Option<&str>) -> bool {
        let Ok(owns) = self.owns() else { return false };
        // One that has just ended doesn't count.
        let given = self.processes_of(key).into_iter().filter(|process| owns.give(*process, to).is_ok()).count();
        // It's undocumented too, so here as well its word isn't enough.
        if given == 0 || self.own_of(key).ok().as_ref().map(Option::as_deref) != Some(to) {
            return false;
        }
        // Asked, as nobody looks after a volume that was only just changed here.
        let volume = self.sessions_of(key).first().map_or(1.0, |s| unsafe { s.volume.GetMasterVolume() }.unwrap_or(s.stream.volume));
        let own = to.is_some();
        let to = to.map(str::to_owned).or_else(|| self.default(eMultimedia));
        let its = || self.sessions.iter().filter(|(_, s)| mix::key(&s.stream.path) == key);
        for (_, session) in its().filter(|(_, s)| Some(&s.stream.output) == to.as_ref() && !s.stream.playing) {
            let _ = unsafe { session.volume.SetMasterVolume(volume, &OURS) };
        }
        let before = its().map(|(name, _)| name.clone()).collect();
        self.going.insert(key.to_owned(), Going { to, own, since: self.now(), before, volume });
        true
    }

    /// Programs that were given an output here lose it once that's switched off, unless they were given another one elsewhere since. Those
    /// that don't run have to wait. Says which are done.
    fn take_back(&mut self) -> Vec<String> {
        let mut done = Vec::new();
        for (key, output) in self.rules.given.clone() {
            if self.processes_of(&key).is_empty() {
                continue;
            }
            match self.own_of(&key) {
                Ok(Some(own)) if own == output => {
                    if !self.give(&key, None) {
                        continue;
                    }
                }
                Ok(_) => {}
                Err(_) => continue,
            }
            self.rules.given.remove(&key);
            done.push(key);
        }
        done
    }

    fn whole(&self, current: Option<&str>) -> Whole {
        current.and_then(|id| self.places.get(id)).and_then(|place| level(&place.whole)).unwrap_or_default()
    }

    fn talk(&self) -> Whole {
        let now = self.talk.as_ref().and_then(|talk| level(&talk.whole)).unwrap_or_default();
        // Nobody should think they're muted while a call still hears them.
        let calls = self.calls_talk.as_ref().is_none_or(|talk| level(&talk.whole).is_some_and(|now| now.muted));
        Whole { muted: now.muted && calls, ..now }
    }

    /// Follows the microphone to another one, or to the same one when it was unplugged in between. The one for calls too.
    fn listen_to_mic(&mut self, id: Option<&str>) {
        // The last word of those that were in use until now.
        self.hear_mute();
        let calls = self.default_of(eCapture, eCommunications).filter(|calls| Some(calls.as_str()) != id);
        let (now, for_calls) = (self.talk.take(), self.calls_talk.take());
        self.talk = self.listened(now, id);
        self.calls_talk = self.listened(for_calls, calls.as_deref());
        self.settle();
    }

    fn in_use(&self) -> impl Iterator<Item = &Talk> {
        self.talk.iter().chain(&self.calls_talk)
    }

    /// `None` if there's no microphone, or one doesn't answer: that isn't the same as not muted.
    fn all_muted(&self) -> Option<bool> {
        self.talk.as_ref()?;
        self.in_use().map(|talk| level(&talk.whole).map(|now| now.muted)).collect::<Option<Vec<_>>>().map(|all| !all.contains(&false))
    }

    /// Somebody may have muted the microphone in Windows, or with a button on it, and that counts just as much as doing it here.
    fn hear_mute(&mut self) {
        let Some(now) = self.all_muted().filter(|_| self.in_use().all(|talk| talk.settled)) else { return };
        if self.hush_seen.replace(now).is_none_or(|before| before == now) {
            return;
        }
        (self.hush.on, self.hush_said) = (now, true);
        let used: Vec<(String, bool)> = self.in_use().map(|talk| (talk.id.clone(), level(&talk.whole).is_some_and(|now| now.muted))).collect();
        for (id, muted) in used {
            if now { self.hush.mics.insert(id) } else { !muted && self.hush.mics.remove(&id) };
        }
        if !now {
            self.let_go();
        }
    }

    /// Mutes one, and remembers it if it wasn't already: only those are let go of again.
    fn hush_one(&mut self, id: &str, whole: &IAudioEndpointVolume) -> bool {
        let live = level(whole).is_some_and(|now| !now.muted) && unsafe { whole.SetMute(true, &OURS) }.is_ok();
        live && self.hush.mics.insert(id.to_owned())
    }

    /// One that took over is as muted as the one before it. Otherwise whoever muted that one would be heard without knowing.
    fn settle(&mut self) {
        let fresh: Vec<(String, IAudioEndpointVolume)> = self.in_use().filter(|talk| !talk.settled).map(|talk| (talk.id.clone(), talk.whole.clone())).collect();
        if fresh.is_empty() {
            return;
        }
        let first = self.hush_seen.is_none() && !self.hush_said;
        let live = |whole: &IAudioEndpointVolume| level(whole).is_some_and(|now| !now.muted);
        let unmuted: Vec<&String> = fresh.iter().filter(|(id, whole)| self.hush.mics.contains(id) && live(whole)).map(|(id, _)| id).collect();
        if first && !unmuted.is_empty() {
            // It was muted when Mixer closed, so somebody wanted to be heard since.
            self.hush.on = false;
            self.hush.mics.retain(|id| !unmuted.contains(&id));
        }
        for (id, whole) in &fresh {
            if self.hush.on {
                self.hush_one(id, whole);
            // It wasn't there when the others were let go of. At the start nothing is ever unmuted: a lot may have happened since.
            } else if !first && self.hush.mics.contains(id) && unsafe { whole.SetMute(false, &OURS) }.is_ok() {
                self.hush.mics.remove(id);
            }
        }
        self.talk.iter_mut().chain(&mut self.calls_talk).for_each(|talk| talk.settled = true);
        self.hush_seen = self.all_muted();
        // With nothing written down, what the icon says at the start is what counts.
        if first && self.hush_new {
            self.hush.on = self.hush_seen == Some(true);
        }
    }

    /// Nobody is muted any more, so those that aren't in use needn't be either. What's unplugged has to wait until it's back.
    fn let_go(&mut self) {
        let used: Vec<String> = self.in_use().map(|talk| talk.id.clone()).collect();
        let devices = &self.devices;
        self.hush.mics.retain(|id| used.contains(id) || open(devices, id).and_then(|whole| unsafe { whole.SetMute(false, &OURS) }.ok()).is_none());
    }

    fn mute_talk(&mut self, on: bool) {
        (self.hush.on, self.hush_said) = (on, true);
        let used: Vec<(String, IAudioEndpointVolume)> = self.in_use().map(|talk| (talk.id.clone(), talk.whole.clone())).collect();
        for (id, whole) in &used {
            if on {
                self.hush_one(id, whole);
            } else if unsafe { whole.SetMute(false, &OURS) }.is_ok() {
                self.hush.mics.remove(id);
            }
        }
        if !on {
            self.let_go();
        }
        self.hush_seen = self.all_muted();
    }

    /// How it was left the last time.
    fn recall(&mut self, last: Option<Hush>) {
        self.hush_read = true;
        let Some(last) = last else { return };
        self.hush.mics.extend(last.mics);
        if !self.hush_said {
            (self.hush.on, self.hush_new, self.hush_seen) = (last.on, false, None);
            self.talk.iter_mut().chain(&mut self.calls_talk).for_each(|talk| talk.settled = false);
            self.settle();
        }
    }

    /// While it's meant to be muted, nothing comes before that when Windows takes another microphone.
    fn follow_mute(&mut self) {
        if self.hush.on {
            let mic = self.default_of(eCapture, eMultimedia);
            self.listen_to_mic(mic.as_deref());
        }
    }

    fn listened(&self, now: Option<Talk>, id: Option<&str>) -> Option<Talk> {
        if now.as_ref().is_some_and(|talk| Some(talk.id.as_str()) == id && level(&talk.whole).is_some()) {
            return now;
        }
        // It stops listening to that one before it begins with the next.
        drop(now);
        id.and_then(|id| unsafe {
            let whole = open(&self.devices, id)?;
            let ear: IAudioEndpointVolumeCallback = Ear(self.ear.clone()).into();
            whole.RegisterControlChangeNotify(&ear).ok()?;
            Some(Talk { id: id.to_owned(), whole, ear, settled: false })
        })
    }

    /// Everything goes there: programs, Windows itself and calls. Unless calls went elsewhere the last time it was chosen.
    fn choose(&mut self, id: &str) -> bool {
        let (before, now, calls) = (self.default(eConsole), self.default(eMultimedia), self.default(eCommunications));
        let mut memory = self.calls.clone();
        if let (Some(now), Some(calls)) = (&now, calls) {
            if *now != calls {
                memory.insert(now.clone(), calls);
            } else if memory.get(now).is_some_and(|usual| self.places.contains_key(usual)) {
                // They could have gone there and don't any more. If it's only unplugged, it's remembered.
                memory.remove(now);
            }
        }
        let calls = memory.get(id).filter(|calls| self.places.contains_key(*calls)).cloned().unwrap_or_else(|| id.to_owned());
        let Ok(policy) = (self.policy)() else { return false };
        let set = |to: &str, role| unsafe { policy.set_default_endpoint(PCWSTR(wide(to).as_ptr()), role) }.is_ok();
        if !(set(id, eConsole) && set(id, eMultimedia)) {
            // Never half of it: what did go over goes back, and calls stay where they are.
            for (was, role) in [(before, eConsole), (now, eMultimedia)] {
                if let Some(was) = was.filter(|was| self.default(role).as_ref() != Some(was)) {
                    set(&was, role);
                }
            }
            return false;
        }
        if self.rules.calls_along {
            set(&calls, eCommunications);
        }
        // It's undocumented, so its word isn't enough.
        let done = self.default(eMultimedia).as_deref() == Some(id) && self.default(eConsole).as_deref() == Some(id);
        // Left alone, calls say nothing about where they'd like to be.
        if done && self.rules.calls_along {
            self.calls = memory;
        }
        done
    }

    /// Everything listens there, calls too: hardly anybody wants one microphone for calls and another for the rest.
    fn choose_mic(&self, id: &str) -> bool {
        let Ok(policy) = (self.policy)() else { return false };
        let roles = [eConsole, eMultimedia, eCommunications];
        let before = roles.map(|role| self.default_of(eCapture, role));
        let set = |to: &str, role| unsafe { policy.set_default_endpoint(PCWSTR(wide(to).as_ptr()), role) }.is_ok();
        let done = roles.iter().all(|role| set(id, *role) && self.default_of(eCapture, *role).as_deref() == Some(id));
        if !done {
            for (was, role) in before.into_iter().zip(roles) {
                if let Some(was) = was.filter(|was| self.default_of(eCapture, role).as_ref() != Some(was)) {
                    set(&was, role);
                }
            }
        }
        done
    }

    /// A program's sessions wherever it plays now, or on the output where it would. Discord has a call on one output and its other
    /// sounds on another, and has one row for both.
    fn sessions_of(&self, key: &str) -> Vec<&Session> {
        let streams: Vec<Stream> = self.sessions.values().map(|session| session.stream.clone()).collect();
        let place = mix::where_it_plays(&streams, key, self.current().as_deref());
        self.sessions.values().filter(|s| mix::key(&s.stream.path) == key && (s.stream.playing || Some(&s.stream.output) == place.as_ref())).collect()
    }

    /// Does it. False if Windows has to be asked how things are now: after anything but a volume, and after a volume that failed.
    fn act(&mut self, ask: &Ask) -> bool {
        let whole = || self.current().and_then(|id| self.places.get(&id)).map(|place| place.whole.clone());
        unsafe {
            match ask {
                Ask::Volume(key, to) => {
                    if let Some(going) = self.going.get_mut(key) {
                        going.volume = f32::from(*to) / 100.0;
                    }
                    let sessions = self.sessions_of(key);
                    // All of them, also after one that failed.
                    let failed = sessions.iter().filter(|s| s.volume.SetMasterVolume(f32::from(*to) / 100.0, &OURS).is_err()).count();
                    return failed == 0 && !sessions.is_empty();
                }
                Ask::WholeVolume(to) => return whole().is_some_and(|w| w.SetMasterVolumeLevelScalar(f32::from(*to) / 100.0, &OURS).is_ok()),
                // On every output, also where it's quiet now or gets to later: muted, it shouldn't be heard from there.
                Ask::Mute(key, on) => {
                    self.hushed.insert(key.clone(), *on);
                    for s in self.sessions.values_mut().filter(|s| mix::key(&s.stream.path) == *key) {
                        let _ = s.volume.SetMute(*on, &OURS);
                        s.stream.muted = *on;
                    }
                }
                Ask::Own(key, to) => self.refused = !self.give(key, to.as_deref()),
                Ask::WholeMute(on) => drop(whole().map(|w| w.SetMute(*on, &OURS))),
                Ask::TalkVolume(to) => return self.talk.as_ref().is_some_and(|t| t.whole.SetMasterVolumeLevelScalar(f32::from(*to) / 100.0, &OURS).is_ok()),
                Ask::TalkMute(on) => self.mute_talk(*on),
                Ask::Hushed(last) => self.recall(last.clone()),
                Ask::Rules(rules) => self.rules = rules.clone(),
                Ask::Calls(calls) => add_calls(&mut self.calls, calls.clone()),
                Ask::Output(id) => {
                    self.known = None;
                    self.refused = !self.choose(id);
                }
                // Said until the popup closes, so that it's also there after a click with the wheel, when nothing was open to say it.
                Ask::Watch(false) => return !std::mem::take(&mut self.refused),
                Ask::Input(id) => {
                    self.known = None;
                    // Muted before anybody can hear it.
                    let ahead = if self.hush.on { open(&self.devices, id).filter(|whole| self.hush_one(id, whole)) } else { None };
                    self.refused = !self.choose_mic(id);
                    if let Some(whole) = ahead.filter(|_| self.refused) {
                        let _ = whole.SetMute(false, &OURS);
                        self.hush.mics.remove(id);
                    }
                    // What's asked for next, before anybody looks, is about this one.
                    let now = self.default_of(eCapture, eMultimedia);
                    self.listen_to_mic(now.as_deref());
                }
                Ask::Sonar(routes) => {
                    let now = self.now();
                    if routes.is_none() && now < SONAR_STARTS && now >= self.sonar_later && self.places.values().any(|place| place.output.sonar().is_some()) {
                        self.sonar_later = now + SONAR_AGAIN;
                        (self.ask_sonar)(self.ear.clone(), Duration::from_secs(SONAR_AGAIN));
                    }
                    // Without an answer nobody knows any more: it was closed, or it's streaming.
                    let routes = routes.clone().unwrap_or_default();
                    return std::mem::replace(&mut self.routes, routes) == self.routes;
                }
                // Sonar may have been set to something else since.
                Ask::Watch(true) if self.places.values().any(|place| place.output.sonar().is_some()) => (self.ask_sonar)(self.ear.clone(), Duration::ZERO),
                Ask::Watch(true) | Ask::Look | Ask::Programs => {}
            }
        }
        false
    }

    /// How loud each program is, and all of it. True if anything moved.
    fn peaks(&self, state: &mut State) -> bool {
        let mut moved = false;
        for app in &mut state.apps {
            let peak = self.sessions.values().filter(|s| s.stream.playing && mix::key(&s.stream.path) == app.key).map(|s| unsafe { s.meter.GetPeakValue() }.unwrap_or(0.0)).fold(0.0, f32::max);
            let peak = if peak < 0.001 { 0.0 } else { peak };
            moved |= app.peak != peak;
            app.peak = peak;
        }
        // Nothing says when this one changes. Also with programs about: a popup that opened without any still shows it.
        let whole = self.whole(state.current.as_deref());
        moved |= whole != state.whole;
        state.whole = whole;
        let talk = self.talk();
        moved |= talk != state.talk;
        state.talk = talk;
        moved
    }
}

fn open(devices: &IMMDeviceEnumerator, id: &str) -> Option<IAudioEndpointVolume> {
    unsafe { devices.GetDevice(PCWSTR(wide(id).as_ptr())).ok()?.Activate(CLSCTX_ALL, None).ok() }
}

/// What's known already is newer, and stays.
fn add_calls(to: &mut BTreeMap<String, String>, late: BTreeMap<String, String>) {
    for (at, calls) in late {
        to.entry(at).or_insert(calls);
    }
}

/// How long to wait before trying something again that didn't work. After a few minutes it only happens when there's a reason to.
fn pause(tries: u32) -> Option<Duration> {
    (tries < 8).then(|| Duration::from_secs(1 << tries))
}

/// Shows what was asked for as if it's done already, just as the popup does.
fn expect(state: &mut State, ask: &Ask) {
    match ask {
        Ask::Output(id) => state.current = Some(id.clone()),
        Ask::Input(id) => state.mic = Some(id.clone()),
        Ask::Volume(key, to) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.volume = *to),
        Ask::Mute(key, on) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.muted = *on),
        Ask::Own(key, to) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| (app.own, app.late) = (to.clone(), false)),
        Ask::WholeVolume(to) => state.whole.volume = *to,
        Ask::WholeMute(on) => state.whole.muted = *on,
        Ask::TalkVolume(to) => state.talk.volume = *to,
        Ask::TalkMute(on) => state.talk.muted = *on,
        Ask::Watch(_) | Ask::Look | Ask::Programs | Ask::Sonar(_) | Ask::Rules(_) | Ask::Calls(_) | Ask::Hushed(_) => {}
    }
}

/// What the thread does all day.
struct Desk<F> {
    sound: Sound,
    asked: mpsc::Receiver<Ask>,
    /// Came in during a look.
    waiting: Vec<Ask>,
    /// What everybody sees. The popup changes it too, ahead of Windows.
    shown: Arc<Mutex<State>>,
    /// What Windows said last, which `changed` has heard.
    told: State,
    told_calls: BTreeMap<String, String>,
    changed: F,
    watched: bool,
    /// When to look without being asked: a program was quiet for long enough to go, or something didn't work.
    wake: Option<Instant>,
    tries: u32,
}

impl<F: Fn(&BTreeMap<String, String>)> Desk<F> {
    fn new(sound: Sound, asked: mpsc::Receiver<Ask>, shown: Arc<Mutex<State>>, watched: bool, changed: F) -> Self {
        let mut desk = Self { told_calls: sound.calls.clone(), sound, asked, waiting: Vec::new(), shown, told: State::default(), changed, watched, wake: None, tries: 0 };
        if !desk.look() {
            // Also if there's nothing at all, as the icon has to be there.
            (desk.changed)(&desk.sound.calls);
        }
        desk
    }

    /// Waits for something to do, and does it. False once nobody can ask anything any more.
    fn turn(&mut self) -> bool {
        let mut asks = std::mem::take(&mut self.waiting);
        if asks.is_empty() {
            let until = self.wake.map(|at| at.saturating_duration_since(Instant::now()));
            let first = match if self.watched { Some(Duration::from_millis(33)) } else { until } {
                Some(long) => self.asked.recv_timeout(long),
                None => self.asked.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match first {
                Ok(first) => asks.push(first),
                Err(mpsc::RecvTimeoutError::Timeout) if self.wake.is_some_and(|at| at <= Instant::now()) => asks.push(Ask::Look),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.watched {
                        self.listen();
                    }
                    return true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            }
        }
        // Changes come in bunches, such as while a program fades. With nobody watching, a bunch gets the time to arrive.
        let news = |ask: &Ask| matches!(ask, Ask::Look | Ask::Programs);
        if asks.contains(&Ask::Look) {
            self.sound.follow_mute();
        }
        if !self.watched && asks.iter().all(news) {
            let until = Instant::now() + Duration::from_millis(30);
            while asks.last().is_none_or(news)
                && let Ok(ask) = self.asked.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                // It can't wait that long: Windows says that a microphone is gone before it says which one is next.
                if ask == Ask::Look {
                    self.sound.follow_mute();
                }
                asks.push(ask);
            }
        }
        // All of them are done, and looked at once.
        asks.extend(self.asked.try_iter());
        // When it opens, all of it is asked again as well, whatever Windows may have forgotten to say.
        if asks.iter().any(|ask| matches!(ask, Ask::Look | Ask::Watch(true))) {
            self.sound.known = None;
        }
        let mut look = false;
        for (at, ask) in asks.iter().enumerate() {
            if let Ask::Watch(on) = ask {
                self.watched = *on;
            }
            // Only the last of a row of volumes for the same thing counts.
            let again = asks.get(at + 1).is_some_and(|next| match (ask, next) {
                (Ask::Volume(a, _), Ask::Volume(b, _)) => a == b,
                (Ask::WholeVolume(_), Ask::WholeVolume(_)) | (Ask::TalkVolume(_), Ask::TalkVolume(_)) => true,
                _ => false,
            });
            look |= !again && !self.sound.act(ask);
        }
        if look {
            self.look();
        } else {
            // Windows doesn't tell about our own changes. If a look came in between, it put back what there was before.
            // The popup may have gone on since, and mustn't go back to what it asked for first.
            self.waiting.extend(self.asked.try_iter());
            let mut shown = self.shown.lock().unwrap();
            let before = shown.clone();
            asks.iter().chain(&self.waiting).for_each(|ask| expect(&mut shown, ask));
            let differs = *shown != before;
            drop(shown);
            if differs {
                (self.changed)(&self.sound.calls);
            }
        }
        true
    }

    /// True if there was something new.
    fn look(&mut self) -> bool {
        // That's everything, unless the devices are known.
        let mut fresh = self.sound.look_at_programs();
        if self.watched {
            self.sound.peaks(&mut fresh);
        }
        // Only looks for that reason count. Windows may say a lot while its sound starts, and that would use them up within a second.
        let due = self.tries == 0 || self.wake.is_none_or(|at| at <= Instant::now());
        self.tries = if self.sound.trouble { self.tries + u32::from(due) } else { 0 };
        let again = if self.sound.trouble { pause(self.tries - 1) } else { None };
        let streams: Vec<Stream> = self.sound.sessions.values().map(|session| session.stream.clone()).collect();
        let goes = mix::until_one_goes(&streams, self.sound.now(), self.sound.rules.stays).into_iter().chain(self.sound.until_late(self.sound.now())).min().map(Duration::from_secs);
        self.wake = again.into_iter().chain(goes).min().map(|long| Instant::now() + long);
        // The popup already shows what it asked for since, so that stays.
        let mut show = fresh.clone();
        self.waiting.extend(self.asked.try_iter());
        self.waiting.iter().for_each(|ask| expect(&mut show, ask));
        // Not only what's shown counts: the popup is ahead of Windows there, and nobody else has heard of it.
        let mut news = fresh != self.told || self.sound.calls != self.told_calls;
        {
            let mut shown = self.shown.lock().unwrap();
            news |= *shown != show;
            *shown = show;
        }
        self.told = fresh;
        if news {
            self.told_calls = self.sound.calls.clone();
            (self.changed)(&self.sound.calls);
        }
        news
    }

    /// Only how loud things are. Windows is asked before anything is locked, so that the popup never waits for it.
    fn listen(&mut self) {
        let before = (self.told.whole, self.told.talk);
        if !self.sound.peaks(&mut self.told) {
            return;
        }
        self.waiting.extend(self.asked.try_iter());
        {
            let mut shown = self.shown.lock().unwrap();
            for app in &mut shown.apps {
                if let Some(now) = self.told.apps.iter().find(|now| now.key == app.key) {
                    app.peak = now.peak;
                }
            }
            if (self.told.whole, self.told.talk) != before {
                (shown.whole, shown.talk) = (self.told.whole, self.told.talk);
                // As in `look`: what was asked for since stays.
                self.waiting.iter().for_each(|ask| expect(&mut shown, ask));
            }
        }
        (self.changed)(&self.sound.calls);
    }
}

/// Starts the thread. `changed` hears whenever there's something new, with where calls went if that's worth keeping.
pub fn start(state: Arc<Mutex<State>>, calls: BTreeMap<String, String>, changed: impl Fn(&BTreeMap<String, String>) + Send + 'static) -> mpsc::Sender<Ask> {
    let (ask, asked) = mpsc::channel();
    let (ear, ready) = (ask.clone(), mpsc::channel());
    std::thread::spawn(move || {
        let (mut watched, mut tries, mut rules, mut calls, mut hushed) = (false, 0, Rules::default(), calls, None);
        // Started along with Windows, its sound may not be there yet.
        let sound = loop {
            if let Ok(sound) = Sound::new(ear.clone(), calls.clone()) {
                break sound;
            }
            if tries == 0 {
                // The icon has to be there all the same.
                changed(&calls);
                let _ = ready.0.send(());
            }
            let first = pause(tries).map_or_else(|| asked.recv().ok(), |long| asked.recv_timeout(long).ok());
            for ask in first.into_iter().chain(asked.try_iter()) {
                match ask {
                    Ask::Watch(on) => watched = on,
                    Ask::Rules(new) => rules = new,
                    Ask::Calls(late) => add_calls(&mut calls, late),
                    Ask::Hushed(last) => hushed = Some(last),
                    _ => {}
                }
            }
            tries += 1;
        };
        let mut sound = Sound { rules, ..sound };
        if let Some(last) = hushed {
            sound.recall(last);
        }
        let mut desk = Desk::new(sound, asked, state, watched, changed);
        let _ = ready.0.send(());
        while desk.turn() {}
    });
    let _ = ready.1.recv_timeout(Duration::from_secs(3));
    ask
}
