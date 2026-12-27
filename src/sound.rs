//! Windows' own sound: which outputs there are, which programs play on them and how loud. One thread does all of it. It sleeps
//! until Windows says something changed or somebody asks something, and only looks at how loud things are while the popup is open.

use crate::mix::{self, Kind, Output, State, Stream, Whole};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::PROPERTYKEY,
    Media::Audio::{Endpoints::*, *},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW},
    System::{Com::*, Threading::*},
};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, Result, implement, interface};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The popup opened or closed.
    Watch(bool),
    Output(String),
    Volume(String, u8),
    Mute(String, bool),
    WholeVolume(u8),
    WholeMute(bool),
    /// Windows said that something changed.
    Look,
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

/// Hears from Windows. It only passes on that there's something to look at: these calls come on Windows' own threads.
#[implement(IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents)]
struct Ear(mpsc::Sender<Ask>);

impl Ear {
    fn look(&self) -> Result<()> {
        let _ = self.0.send(Ask::Look);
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

impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, _: windows_core::Ref<'_, IAudioSessionControl>) -> Result<()> {
        self.look()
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
        if unsafe { by.as_ref() } == Some(&OURS) { Ok(()) } else { self.look() }
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.look()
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

struct Session {
    stream: Stream,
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

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> String {
    unsafe { device.OpenPropertyStore(STGM_READ).and_then(|store| store.GetValue(key)) }.map(|value| value.to_string()).unwrap_or_default()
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

/// The file of the program that a session belongs to.
fn program(control: &IAudioSessionControl2, instance: &str) -> String {
    if let Some(path) = path_in(instance) {
        return on_a_drive(path);
    }
    unsafe {
        let Ok(process) = control.GetProcessId().and_then(|id| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)) else { return String::new() };
        let (mut path, mut long) = ([0u16; 1024], 1024);
        let asked = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut long);
        let _ = windows::Win32::Foundation::CloseHandle(process);
        if asked.is_ok() { String::from_utf16_lossy(&path[..long as usize]) } else { String::new() }
    }
}

/// What a program calls itself, or its file's name without the ending.
pub fn program_name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    let plain = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).to_owned();
    described(path).filter(|name| !name.is_empty() && name.chars().count() <= 40).unwrap_or(plain)
}

fn described(path: &str) -> Option<String> {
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
        let (at, long) = ask(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", *tongue, *tongue.add(1)))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(at, long));
        Some(text.trim_matches(['\0', ' ']).to_owned())
    }
}

struct Sound {
    devices: IMMDeviceEnumerator,
    ear: mpsc::Sender<Ask>,
    places: HashMap<String, Place>,
    /// By Windows' own name for each. In order, so that of two that are alike it's always the same one that speaks for a program.
    sessions: BTreeMap<String, Session>,
    names: HashMap<String, String>,
    /// Where calls went, see `Kept::calls`.
    calls: BTreeMap<String, String>,
    begun: Instant,
    refused: bool,
    /// An output is there but couldn't be listened to, as when Windows' sound is only just starting.
    trouble: bool,
    /// Made anew each time. Tests have their own, so that they never change this PC's output.
    policy: fn() -> Result<IPolicyConfig>,
}

impl Sound {
    fn new(ear: mpsc::Sender<Ask>, calls: BTreeMap<String, String>) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let hears: IMMNotificationClient = Ear(ear.clone()).into();
            // For as long as the program runs.
            devices.RegisterEndpointNotificationCallback(&hears)?;
            std::mem::forget(hears);
            Ok(Self::on(devices, ear, calls, || CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)))
        }
    }

    fn on(devices: IMMDeviceEnumerator, ear: mpsc::Sender<Ask>, calls: BTreeMap<String, String>, policy: fn() -> Result<IPolicyConfig>) -> Self {
        Self { devices, ear, places: HashMap::new(), sessions: BTreeMap::new(), names: HashMap::new(), calls, begun: Instant::now(), refused: false, trouble: false, policy }
    }

    fn default(&self, role: ERole) -> Option<String> {
        unsafe { self.devices.GetDefaultAudioEndpoint(eRender, role).and_then(|device| device.GetId()) }.ok().map(text)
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
        let now = self.begun.elapsed().as_secs();
        let mut seen = Vec::new();
        for (id, all) in &found {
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
        let there: Vec<String> = found.into_iter().map(|(id, _)| id).collect();
        self.state(&there, now)
    }

    /// Listens to an output if that isn't done yet. With what plays there, if Windows will say.
    fn place(&mut self, device: &IMMDevice) -> Result<(String, Option<IAudioSessionEnumerator>)> {
        unsafe {
            let id = text(device.GetId()?);
            let full = property(device, &PKEY_Device_FriendlyName);
            let output = Output {
                id: id.clone(),
                name: mix::short_name(&full),
                kind: Kind::guess(property(device, &PKEY_AudioEndpoint_FormFactor).parse().unwrap_or(1), &full),
                made_up: mix::is_made_up(&full),
            };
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
            // A program that stopped and began again between two looks has a new one by the same name, and the old one does nothing.
            let dead = |old: &Session| old.control.GetState().map_or(true, |state| state == AudioSessionStateExpired);
            let heard = if self.sessions.get(&name).is_some_and(dead) { self.sessions.remove(&name).and_then(|old| old.stream.heard) } else { None };
            if !self.sessions.contains_key(&name) {
                let (volume, meter) = (control.cast()?, control.cast()?);
                let ear: IAudioSessionEvents = Ear(self.ear.clone()).into();
                control.RegisterAudioSessionNotification(&ear)?;
                let stream = Stream { path: program(&control, &name), output: output.to_owned(), volume: 1.0, muted: false, playing: false, heard };
                self.sessions.insert(name.clone(), Session { stream, control, volume, meter, ear });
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
                stream.muted = session.volume.GetMute()?.as_bool();
            }
            Ok(Some(name))
        }
    }

    fn state(&mut self, there: &[String], now: u64) -> State {
        let outputs: Vec<Output> = there.iter().filter_map(|id| self.places.get(id)).map(|place| place.output.clone()).collect();
        let current = self.default(eMultimedia);
        let streams: Vec<Stream> = self.sessions.values().map(|session| session.stream.clone()).collect();
        for stream in &streams {
            if !self.names.contains_key(&stream.path) {
                self.names.insert(stream.path.clone(), program_name(&stream.path));
            }
        }
        let apps = mix::apps(&streams, &outputs, current.as_deref(), now, |path| self.names.get(path).cloned().unwrap_or_default());
        State { apps, whole: self.whole(current.as_deref()), outputs, current, refused: self.refused }
    }

    fn whole(&self, current: Option<&str>) -> Whole {
        current
            .and_then(|id| self.places.get(id))
            .and_then(|place| unsafe { Some(Whole { volume: mix::percent(place.whole.GetMasterVolumeLevelScalar().ok()?), muted: place.whole.GetMute().ok()?.as_bool() }) })
            .unwrap_or_default()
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
        set(&calls, eCommunications);
        // It's undocumented, so its word isn't enough.
        let done = self.default(eMultimedia).as_deref() == Some(id) && self.default(eConsole).as_deref() == Some(id);
        if done {
            self.calls = memory;
        }
        done
    }

    /// A program's sessions on the output where it plays.
    fn sessions_of(&self, key: &str) -> Vec<&Session> {
        let streams: Vec<Stream> = self.sessions.values().map(|session| session.stream.clone()).collect();
        let place = mix::where_it_plays(&streams, key, self.default(eMultimedia).as_deref());
        self.sessions.values().filter(|s| mix::key(&s.stream.path) == key && Some(&s.stream.output) == place.as_ref()).collect()
    }

    /// Does it. False if Windows has to be asked how things are now: after anything but a volume, and after a volume that failed.
    fn act(&mut self, ask: &Ask) -> bool {
        let whole = || self.default(eMultimedia).and_then(|id| self.places.get(&id)).map(|place| place.whole.clone());
        unsafe {
            match ask {
                Ask::Volume(key, to) => {
                    let sessions = self.sessions_of(key);
                    // All of them, also after one that failed.
                    let failed = sessions.iter().filter(|s| s.volume.SetMasterVolume(f32::from(*to) / 100.0, &OURS).is_err()).count();
                    return failed == 0 && !sessions.is_empty();
                }
                Ask::WholeVolume(to) => return whole().is_some_and(|w| w.SetMasterVolumeLevelScalar(f32::from(*to) / 100.0, &OURS).is_ok()),
                Ask::Mute(key, on) => self.sessions_of(key).iter().for_each(|s| drop(s.volume.SetMute(*on, &OURS))),
                Ask::WholeMute(on) => drop(whole().map(|w| w.SetMute(*on, &OURS))),
                Ask::Output(id) => self.refused = !self.choose(id),
                // Said until the popup closes, so that it's also there after a click with the wheel, when nothing was open to say it.
                Ask::Watch(false) => return !std::mem::take(&mut self.refused),
                Ask::Watch(true) | Ask::Look => {}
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
        moved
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
        Ask::Volume(key, to) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.volume = *to),
        Ask::Mute(key, on) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.muted = *on),
        Ask::WholeVolume(to) => state.whole.volume = *to,
        Ask::WholeMute(on) => state.whole.muted = *on,
        Ask::Watch(_) | Ask::Look => {}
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
        if !self.watched && asks.iter().all(|ask| *ask == Ask::Look) {
            std::thread::sleep(Duration::from_millis(30));
        }
        // All of them are done, and looked at once.
        asks.extend(self.asked.try_iter());
        let mut look = false;
        for (at, ask) in asks.iter().enumerate() {
            if let Ask::Watch(on) = ask {
                self.watched = *on;
            }
            // Only the last of a row of volumes for the same thing counts.
            let again = asks.get(at + 1).is_some_and(|next| match (ask, next) {
                (Ask::Volume(a, _), Ask::Volume(b, _)) => a == b,
                (Ask::WholeVolume(_), Ask::WholeVolume(_)) => true,
                _ => false,
            });
            look |= !again && !self.sound.act(ask);
        }
        if look {
            self.look();
        } else {
            // Windows doesn't tell about our own changes. If a look came in between, it put back what there was before.
            let mut shown = self.shown.lock().unwrap();
            let before = shown.clone();
            asks.iter().for_each(|ask| expect(&mut shown, ask));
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
        let mut fresh = self.sound.look();
        if self.watched {
            self.sound.peaks(&mut fresh);
        }
        self.tries = if self.sound.trouble { self.tries + 1 } else { 0 };
        let again = if self.sound.trouble { pause(self.tries - 1) } else { None };
        let streams: Vec<Stream> = self.sound.sessions.values().map(|session| session.stream.clone()).collect();
        let goes = mix::until_one_goes(&streams, self.sound.begun.elapsed().as_secs()).map(Duration::from_secs);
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
        let before = self.told.whole;
        if !self.sound.peaks(&mut self.told) {
            return;
        }
        {
            let mut shown = self.shown.lock().unwrap();
            for app in &mut shown.apps {
                if let Some(now) = self.told.apps.iter().find(|now| now.key == app.key) {
                    app.peak = now.peak;
                }
            }
            if self.told.whole != before {
                shown.whole = self.told.whole;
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
        let (mut watched, mut tries) = (false, 0);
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
                if let Ask::Watch(on) = ask {
                    watched = on;
                }
            }
            tries += 1;
        };
        let mut desk = Desk::new(sound, asked, state, watched, changed);
        let _ = ready.0.send(());
        while desk.turn() {}
    });
    let _ = ready.1.recv_timeout(Duration::from_secs(3));
    ask
}
