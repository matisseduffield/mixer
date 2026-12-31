//! With a made-up Windows, so nothing here touches the sound of the PC it runs on.

use super::*;
use std::{cell::RefCell, rc::Rc};
use windows::Win32::{
    Foundation::{E_FAIL, E_NOTIMPL, S_FALSE, S_OK},
    System::Com::StructuredStorage::PROPVARIANT,
    UI::Shell::PropertiesSystem::IPropertyStore,
};
use windows_core::Ref;

struct Program {
    output: &'static str,
    /// Its file: whole, the way sessions have it, or only what it's called.
    name: &'static str,
    /// 0 is nobody knows.
    process: u32,
    state: AudioSessionState,
    /// Begins to play at the moment that somebody starts to listen.
    eager: bool,
    volume: f32,
    muted: bool,
    peak: f32,
    ears: usize,
}

#[derive(Default)]
struct World {
    /// Which program has its own output, by its process.
    own: BTreeMap<u32, String>,
    /// Windows won't have that.
    stubborn: bool,
    outputs: Vec<&'static str>,
    mics: Vec<&'static str>,
    /// The microphone for everything, for media and for calls.
    mic: [String; 3],
    /// For everything, for media and for calls.
    chosen: [String; 3],
    programs: Vec<Rc<RefCell<Program>>>,
    /// How often Sonar was asked, and how long that waited.
    sonar: Vec<Duration>,
    /// Goes up when Windows' sound is started again. Whatever was made before that is dead.
    age: u32,
    off: bool,
    /// Only the microphones can't be opened.
    deaf: bool,
    whole: f32,
    /// How loud the microphones are, whether they're muted, and how many listen to that.
    talk: (f32, bool, usize),
    /// Those that are muted.
    silent: BTreeSet<String>,
    /// Won't change the output for this one.
    refuses: Option<ERole>,
    /// Says yes, and does nothing.
    lies: bool,
    /// How often everything was gone over.
    looks: usize,
    /// Something that happens in the middle of a look.
    meanwhile: Option<Box<dyn FnOnce()>>,
    /// The same while a volume is changed, or while it's asked how loud a program is.
    busy: Option<Box<dyn FnOnce()>>,
}

thread_local!(static WORLD: RefCell<World> = RefCell::default());

fn world<T>(with: impl FnOnce(&mut World) -> T) -> T {
    WORLD.with_borrow_mut(with)
}

fn busy() {
    if let Some(happens) = world(|w| w.busy.take()) {
        happens();
    }
}

fn given(text: &str) -> PWSTR {
    let text = wide(text);
    unsafe {
        let to = CoTaskMemAlloc(text.len() * 2).cast::<u16>();
        std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
        PWSTR(to)
    }
}

fn no<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

#[implement(IMMDeviceEnumerator)]
struct Devices;

impl IMMDeviceEnumerator_Impl for Devices_Impl {
    fn EnumAudioEndpoints(&self, flow: EDataFlow, state: DEVICE_STATE) -> Result<IMMDeviceCollection> {
        if flow == eCapture || state != DEVICE_STATE_ACTIVE {
            return Ok(All(if flow == eCapture { world(|w| w.mics.clone()) } else { Vec::new() }).into());
        }
        world(|w| w.looks += 1);
        if let Some(meanwhile) = world(|w| w.meanwhile.take()) {
            meanwhile();
        }
        Ok(All(world(|w| w.outputs.clone())).into())
    }
    fn GetDefaultAudioEndpoint(&self, flow: EDataFlow, role: ERole) -> Result<IMMDevice> {
        let id = world(|w| if flow == eCapture { &w.mic } else { &w.chosen }[role.0 as usize].clone());
        if id.is_empty() { Err(E_FAIL.into()) } else { Ok(Device(id).into()) }
    }
    fn GetDevice(&self, id: &PCWSTR) -> Result<IMMDevice> {
        Ok(Device(unsafe { id.to_string() }.unwrap()).into())
    }
    fn RegisterEndpointNotificationCallback(&self, _: Ref<IMMNotificationClient>) -> Result<()> {
        Ok(())
    }
    fn UnregisterEndpointNotificationCallback(&self, _: Ref<IMMNotificationClient>) -> Result<()> {
        Ok(())
    }
}

#[implement(IMMDeviceCollection)]
struct All(Vec<&'static str>);

impl IMMDeviceCollection_Impl for All_Impl {
    fn GetCount(&self) -> Result<u32> {
        Ok(self.0.len() as u32)
    }
    fn Item(&self, at: u32) -> Result<IMMDevice> {
        Ok(Device(self.0[at as usize].into()).into())
    }
}

#[implement(IMMDevice)]
struct Device(String);

impl IMMDevice_Impl for Device_Impl {
    fn Activate(&self, what: *const GUID, _: CLSCTX, _: *const PROPVARIANT, to: *mut *mut core::ffi::c_void) -> Result<()> {
        let (age, off) = world(|w| (w.age, w.off));
        if off || world(|w| w.deaf && w.mics.contains(&self.0.as_str())) {
            return Err(E_FAIL.into());
        }
        let made: IUnknown = if unsafe { *what } == IAudioEndpointVolume::IID { IAudioEndpointVolume::from(Loud(age, world(|w| w.mics.contains(&self.0.as_str())), self.0.clone())).into() } else { IAudioSessionManager2::from(Manager(self.0.clone(), age)).into() };
        unsafe { made.query(what, to).ok() }
    }
    fn OpenPropertyStore(&self, _: STGM) -> Result<IPropertyStore> {
        no()
    }
    fn GetId(&self) -> Result<PWSTR> {
        Ok(given(&self.0))
    }
    fn GetState(&self) -> Result<DEVICE_STATE> {
        Ok(DEVICE_STATE_ACTIVE)
    }
}

fn alive(age: u32) -> Result<()> {
    if world(|w| w.age == age && !w.off) { Ok(()) } else { Err(E_FAIL.into()) }
}

#[implement(IAudioSessionManager2)]
struct Manager(String, u32);

impl IAudioSessionManager_Impl for Manager_Impl {
    fn GetAudioSessionControl(&self, _: *const GUID, _: u32) -> Result<IAudioSessionControl> {
        no()
    }
    fn GetSimpleAudioVolume(&self, _: *const GUID, _: u32) -> Result<ISimpleAudioVolume> {
        no()
    }
}

impl IAudioSessionManager2_Impl for Manager_Impl {
    fn GetSessionEnumerator(&self) -> Result<IAudioSessionEnumerator> {
        alive(self.1)?;
        Ok(Programs(world(|w| w.programs.iter().filter(|p| p.borrow().output == self.0).cloned().collect())).into())
    }
    fn RegisterSessionNotification(&self, _: Ref<IAudioSessionNotification>) -> Result<()> {
        alive(self.1)
    }
    fn UnregisterSessionNotification(&self, _: Ref<IAudioSessionNotification>) -> Result<()> {
        Ok(())
    }
    fn RegisterDuckNotification(&self, _: &PCWSTR, _: Ref<IAudioVolumeDuckNotification>) -> Result<()> {
        no()
    }
    fn UnregisterDuckNotification(&self, _: Ref<IAudioVolumeDuckNotification>) -> Result<()> {
        no()
    }
}

#[implement(IAudioSessionEnumerator)]
struct Programs(Vec<Rc<RefCell<Program>>>);

impl IAudioSessionEnumerator_Impl for Programs_Impl {
    fn GetCount(&self) -> Result<i32> {
        Ok(self.0.len() as i32)
    }
    fn GetSession(&self, at: i32) -> Result<IAudioSessionControl> {
        IAudioSessionControl2::from(Control(self.0[at as usize].clone())).cast()
    }
}

#[implement(IAudioSessionControl2, ISimpleAudioVolume, IAudioMeterInformation)]
struct Control(Rc<RefCell<Program>>);

impl IAudioSessionControl_Impl for Control_Impl {
    fn GetState(&self) -> Result<AudioSessionState> {
        Ok(self.0.borrow().state)
    }
    fn GetDisplayName(&self) -> Result<PWSTR> {
        no()
    }
    fn SetDisplayName(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        no()
    }
    fn GetIconPath(&self) -> Result<PWSTR> {
        no()
    }
    fn SetIconPath(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        no()
    }
    fn GetGroupingParam(&self) -> Result<GUID> {
        no()
    }
    fn SetGroupingParam(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        no()
    }
    fn RegisterAudioSessionNotification(&self, _: Ref<IAudioSessionEvents>) -> Result<()> {
        let mut program = self.0.borrow_mut();
        program.ears += 1;
        if program.eager {
            program.state = AudioSessionStateActive;
        }
        Ok(())
    }
    fn UnregisterAudioSessionNotification(&self, _: Ref<IAudioSessionEvents>) -> Result<()> {
        self.0.borrow_mut().ears -= 1;
        Ok(())
    }
}

impl IAudioSessionControl2_Impl for Control_Impl {
    fn GetSessionIdentifier(&self) -> Result<PWSTR> {
        no()
    }
    fn GetSessionInstanceIdentifier(&self) -> Result<PWSTR> {
        let program = self.0.borrow();
        let folder = if program.name.starts_with('\\') { "" } else { r"\Device\Nowhere\" };
        Ok(given(&format!("{{{}}}|{folder}{}%b{{0}}|1%b7", program.output, program.name)))
    }
    fn GetProcessId(&self) -> Result<u32> {
        let process = self.0.borrow().process;
        if process == 0 { no() } else { Ok(process) }
    }
    fn IsSystemSoundsSession(&self) -> HRESULT {
        S_FALSE
    }
    fn SetDuckingPreference(&self, _: BOOL) -> Result<()> {
        no()
    }
}

impl ISimpleAudioVolume_Impl for Control_Impl {
    fn SetMasterVolume(&self, to: f32, _: *const GUID) -> Result<()> {
        self.0.borrow_mut().volume = to;
        busy();
        Ok(())
    }
    fn GetMasterVolume(&self) -> Result<f32> {
        Ok(self.0.borrow().volume)
    }
    fn SetMute(&self, on: BOOL, _: *const GUID) -> Result<()> {
        self.0.borrow_mut().muted = on.as_bool();
        Ok(())
    }
    fn GetMute(&self) -> Result<BOOL> {
        Ok(self.0.borrow().muted.into())
    }
}

impl IAudioMeterInformation_Impl for Control_Impl {
    fn GetPeakValue(&self) -> Result<f32> {
        busy();
        Ok(self.0.borrow().peak)
    }
    fn GetMeteringChannelCount(&self) -> Result<u32> {
        no()
    }
    fn GetChannelsPeakValues(&self, _: u32, _: *mut f32) -> Result<()> {
        no()
    }
    fn QueryHardwareSupport(&self) -> Result<u32> {
        no()
    }
}

#[implement(IAudioEndpointVolume)]
struct Loud(u32, bool, String);

impl IAudioEndpointVolume_Impl for Loud_Impl {
    fn RegisterControlChangeNotify(&self, _: Ref<IAudioEndpointVolumeCallback>) -> Result<()> {
        world(|w| w.talk.2 += 1);
        Ok(())
    }
    fn UnregisterControlChangeNotify(&self, _: Ref<IAudioEndpointVolumeCallback>) -> Result<()> {
        world(|w| w.talk.2 -= 1);
        Ok(())
    }
    fn GetChannelCount(&self) -> Result<u32> {
        no()
    }
    fn SetMasterVolumeLevel(&self, _: f32, _: *const GUID) -> Result<()> {
        no()
    }
    fn SetMasterVolumeLevelScalar(&self, to: f32, _: *const GUID) -> Result<()> {
        alive(self.0)?;
        world(|w| *if self.1 { &mut w.talk.0 } else { &mut w.whole } = to);
        Ok(())
    }
    fn GetMasterVolumeLevel(&self) -> Result<f32> {
        no()
    }
    fn GetMasterVolumeLevelScalar(&self) -> Result<f32> {
        alive(self.0)?;
        Ok(world(|w| if self.1 { w.talk.0 } else { w.whole }))
    }
    fn SetChannelVolumeLevel(&self, _: u32, _: f32, _: *const GUID) -> Result<()> {
        no()
    }
    fn SetChannelVolumeLevelScalar(&self, _: u32, _: f32, _: *const GUID) -> Result<()> {
        no()
    }
    fn GetChannelVolumeLevel(&self, _: u32) -> Result<f32> {
        no()
    }
    fn GetChannelVolumeLevelScalar(&self, _: u32) -> Result<f32> {
        no()
    }
    fn SetMute(&self, on: BOOL, _: *const GUID) -> Result<()> {
        if !self.1 {
            return no();
        }
        world(|w| {
            w.talk.1 = on.as_bool();
            if on.as_bool() { w.silent.insert(self.2.clone()) } else { w.silent.remove(&self.2) }
        });
        Ok(())
    }
    fn GetMute(&self) -> Result<BOOL> {
        alive(self.0)?;
        Ok((self.1 && world(|w| w.silent.contains(&self.2))).into())
    }
    fn GetVolumeStepInfo(&self, _: *mut u32, _: *mut u32) -> Result<()> {
        no()
    }
    fn VolumeStepUp(&self, _: *const GUID) -> Result<()> {
        no()
    }
    fn VolumeStepDown(&self, _: *const GUID) -> Result<()> {
        no()
    }
    fn QueryHardwareSupport(&self) -> Result<u32> {
        no()
    }
    fn GetVolumeRange(&self, _: *mut f32, _: *mut f32, _: *mut f32) -> Result<()> {
        no()
    }
}

#[implement(IPolicyConfig)]
struct Policy;

#[rustfmt::skip]
impl IPolicyConfig_Impl for Policy_Impl {
    unsafe fn a(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn b(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn c(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn d(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn e(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn f(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn g(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn h(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn i(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn j(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT {
        let id = unsafe { id.to_string() }.unwrap();
        world(|w| {
            let mic = w.mics.contains(&id.as_str());
            if w.refuses == Some(role) || !mic && !w.outputs.contains(&id.as_str()) {
                return E_FAIL;
            }
            if !w.lies {
                (if mic { &mut w.mic } else { &mut w.chosen })[role.0 as usize] = id;
            }
            S_OK
        })
    }
}

#[implement(IOwnPolicy)]
struct Owns;

#[rustfmt::skip]
impl IOwnPolicy_Impl for Owns_Impl {
    unsafe fn a(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn b(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn c(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn d(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn e(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn f(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn g(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn h(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn i(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn j(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn k(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn l(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn m(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn n(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn o(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn p(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn q(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn r(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn s(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn t(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn u(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn v(&self) -> HRESULT { E_NOTIMPL }
    unsafe fn set_own(&self, process: u32, flow: EDataFlow, role: ERole, output: *mut core::ffi::c_void) -> HRESULT {
        assert_eq!(flow, eRender);
        // It belongs to whoever called.
        let name = core::mem::ManuallyDrop::new(unsafe { core::mem::transmute::<*mut core::ffi::c_void, HSTRING>(output) }).to_string();
        world(|w| {
            if w.stubborn {
                return E_FAIL;
            }
            if role == eMultimedia {
                if name.is_empty() { w.own.remove(&process) } else { w.own.insert(process, name) };
            }
            S_OK
        })
    }
    unsafe fn get_own(&self, process: u32, _: EDataFlow, _: ERole, output: *mut *mut core::ffi::c_void) -> HRESULT {
        let name = HSTRING::from(world(|w| w.own.get(&process).cloned()).unwrap_or_default());
        unsafe { output.write(core::mem::transmute::<HSTRING, *mut core::ffi::c_void>(name)) };
        S_OK
    }
}

/// One that Windows knows a process of. There's none with such a number.
fn runs(output: &'static str, name: &'static str, process: u32) -> Rc<RefCell<Program>> {
    let program = plays(output, name);
    program.borrow_mut().process = process;
    program
}

const MUSIC: u32 = 4_000_000_001;
const TALK: u32 = 4_000_000_005;

/// With every program able to have its own output, and these given one here.
fn owning(own: bool, given: &[(&str, &str)]) -> Ask {
    Ask::Rules(Rules { own, given: given.iter().map(|(key, to)| (key.to_string(), to.to_string())).collect(), ..Default::default() })
}

fn owned(s: &Scene, key: &str) -> (Option<String>, bool) {
    s.shown.lock().unwrap().apps.iter().find(|app| app.key == key).map(|app| (app.own.clone(), app.late)).unwrap()
}

#[test]
fn a_program_goes_to_its_own_output_and_only_that_one() {
    let (music, _talk) = (runs("gaming", "music.exe", MUSIC), runs("gaming", "talk.exe", TALK));
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    assert_eq!(owned(&s, "music.exe"), (None, false));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    // Windows wants its longer name.
    assert_eq!(world(|w| w.own.clone()), BTreeMap::from([(MUSIC, format!("{OWN_START}speakers{OWN_END}"))]));
    assert!(!s.shown.lock().unwrap().refused);
    assert_eq!((owned(&s, "music.exe"), owned(&s, "talk.exe")), ((Some("speakers".into()), false), (None, false)));
    assert_eq!(world(|w| w.chosen.clone()), ["gaming", "gaming", "chat"]);
    // It takes a moment, and only then is it said that it's still where it was.
    assert!(s.desk.wake.is_some());
    s.desk.sound.skipped += 3;
    s.ask(Ask::Look);
    assert_eq!(owned(&s, "music.exe"), (Some("speakers".into()), true));
    // Started again it's there, as loud as it was.
    music.borrow_mut().state = AudioSessionStateExpired;
    let again = runs("speakers", "music.exe", MUSIC);
    again.borrow_mut().volume = 1.0;
    s.ask(Ask::Look);
    assert_eq!((owned(&s, "music.exe"), again.borrow().volume), ((Some("speakers".into()), false), 0.5));
    assert!(s.desk.sound.going.is_empty());
    s.ask(Ask::Own("music.exe".into(), None));
    assert!(world(|w| w.own.is_empty()) && owned(&s, "music.exe").0.is_none());
}

#[test]
fn a_program_started_again_on_its_own_output_is_as_loud_as_it_was() {
    let music = runs("gaming", "music.exe", MUSIC);
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    s.desk.sound.skipped += 3;
    s.ask(Ask::Programs);
    assert_eq!(owned(&s, "music.exe"), (Some("speakers".into()), true));
    // Turned down while it's still where it was.
    s.ask(Ask::Volume("music.exe".into(), 20));
    // Paused, closed, and only a while later started again.
    for state in [AudioSessionStateInactive, AudioSessionStateExpired] {
        music.borrow_mut().state = state;
        s.ask(Ask::Programs);
    }
    s.desk.sound.skipped += 5;
    s.ask(Ask::Programs);
    let again = runs("speakers", "music.exe", MUSIC + 4);
    again.borrow_mut().volume = 1.0;
    s.ask(Ask::Programs);
    assert_eq!(mix::percent(again.borrow().volume), 20);
    // From then on it's up to Windows again.
    assert!(s.desk.sound.going.is_empty());
}

#[test]
fn a_program_that_was_paused_is_still_late_when_it_goes_on() {
    let music = runs("gaming", "music.exe", MUSIC);
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    s.desk.sound.skipped += 3;
    s.ask(Ask::Programs);
    assert!(owned(&s, "music.exe").1);
    for state in [AudioSessionStateInactive, AudioSessionStateActive] {
        music.borrow_mut().state = state;
        s.ask(Ask::Programs);
    }
    assert!(owned(&s, "music.exe").1, "it plays where it was");
}

#[test]
fn a_program_that_was_quiet_when_it_was_given_an_output_can_be_late_too() {
    let music = runs("gaming", "music.exe", MUSIC);
    music.borrow_mut().state = AudioSessionStateInactive;
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    s.desk.sound.skipped += 3;
    s.ask(Ask::Programs);
    assert!(!owned(&s, "music.exe").1, "nobody hears it yet");
    music.borrow_mut().state = AudioSessionStateActive;
    s.ask(Ask::Programs);
    assert!(owned(&s, "music.exe").1, "it plays where it was");
}

#[test]
fn switched_off_a_program_goes_back_as_loud_as_it_was() {
    let music = runs("speakers", "music.exe", MUSIC);
    music.borrow_mut().volume = 0.2;
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    world(|w| w.own = BTreeMap::from([(MUSIC, format!("{OWN_START}speakers{OWN_END}"))]));
    s.ask(owning(false, &[("music.exe", "speakers")]));
    assert!(world(|w| w.own.is_empty()));
    // Windows moves it a moment later.
    music.borrow_mut().state = AudioSessionStateInactive;
    let moved = runs("gaming", "music.exe", MUSIC);
    moved.borrow_mut().volume = 1.0;
    s.ask(Ask::Programs);
    assert_eq!(mix::percent(moved.borrow().volume), 20);
}

#[test]
fn when_windows_gives_no_output_it_is_said_and_nothing_changes() {
    runs("gaming", "music.exe", MUSIC);
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    world(|w| w.stubborn = true);
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    assert!(s.shown.lock().unwrap().refused);
    assert_eq!(owned(&s, "music.exe"), (None, false));
    // A Windows that doesn't have this at all.
    (s.desk.sound.owns, s.desk.sound.own_policy) = (None, || Err(E_NOTIMPL.into()));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    assert!(s.shown.lock().unwrap().refused);
}

#[test]
fn switched_off_programs_go_back_once_they_run() {
    let long = |id: &str| format!("{OWN_START}{id}{OWN_END}");
    let undone = Rc::new(RefCell::new(Vec::new()));
    runs("speakers", "music.exe", MUSIC);
    let mut s = scene();
    let (shown, told) = (s.shown.clone(), undone.clone());
    s.desk.changed = Box::new(move |_| told.borrow_mut().extend(shown.lock().unwrap().undone.clone()));
    s.desk.sound.own_policy = || Ok(Owns.into());
    // One that somebody has moved in Windows since stays there, and one that was never given anything here as well.
    world(|w| w.own = BTreeMap::from([(MUSIC, long("speakers")), (TALK, long("headset")), (TALK + 4, long("speakers")), (TALK + 8, long("speakers"))]));
    s.ask(owning(false, &[("music.exe", "speakers"), ("talk.exe", "speakers"), ("later.exe", "speakers")]));
    assert_eq!(*undone.borrow(), ["music.exe"]);
    runs("headset", "talk.exe", TALK);
    runs("speakers", "other.exe", TALK + 4);
    s.ask(Ask::Look);
    assert_eq!(*undone.borrow(), ["music.exe", "talk.exe"]);
    runs("speakers", "later.exe", TALK + 8);
    s.ask(Ask::Look);
    assert_eq!(undone.borrow()[2..], ["later.exe"]);
    assert_eq!(world(|w| w.own.clone()), BTreeMap::from([(TALK, long("headset")), (TALK + 4, long("speakers"))]));
    assert!(s.desk.sound.rules.given.is_empty());
}

#[test]
fn switched_off_windows_is_not_even_asked() {
    runs("gaming", "music.exe", MUSIC);
    let mut s = scene();
    s.desk.sound.own_policy = || panic!("nobody wants to know");
    s.ask(Ask::Look);
    s.ask(owning(false, &[("gone.exe", "speakers")]));
    assert_eq!(owned(&s, "music.exe"), (None, false));
}

fn plays(output: &'static str, name: &'static str) -> Rc<RefCell<Program>> {
    let program = Rc::new(RefCell::new(Program { output, name, process: 0, state: AudioSessionStateActive, eager: false, volume: 0.5, muted: false, peak: 0.0, ears: 0 }));
    world(|w| w.programs.push(program.clone()));
    program
}

/// A file the way sessions have it: `C:\...` as `\Device\HarddiskVolume3\...`.
fn on_a_device(path: &std::path::Path) -> &'static str {
    let path = path.to_str().unwrap();
    let mut to = [0u16; 512];
    assert_ne!(unsafe { QueryDosDeviceW(PCWSTR(wide(&path[..2]).as_ptr()), Some(&mut to)) }, 0);
    let device = String::from_utf16_lossy(to.split(|c| *c == 0).next().unwrap());
    format!("{device}{}", &path[2..]).leak()
}

/// An empty folder for one test.
fn folder(what: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("mixer-{what}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

type Changed = Box<dyn Fn(&BTreeMap<String, String>)>;

struct Scene {
    desk: Desk<Changed>,
    ask: mpsc::Sender<Ask>,
    shown: Arc<Mutex<State>>,
    /// What the icon would show, and how often anything was heard.
    heard: Rc<RefCell<(Option<String>, usize)>>,
}

/// Gaming and chat, a headset and speakers, with gaming chosen and calls on chat.
fn sound() -> (Sound, mpsc::Sender<Ask>, mpsc::Receiver<Ask>) {
    world(|w| (w.outputs, w.chosen, w.whole) = (vec!["gaming", "chat", "headset", "speakers"], ["gaming", "gaming", "chat"].map(Into::into), 0.7));
    let (ask, asked) = mpsc::channel();
    (Sound::on(Devices.into(), ask.clone(), BTreeMap::new(), || Ok(Policy.into())), ask, asked)
}

fn scene() -> Scene {
    let (sound, ask, asked) = sound();
    let (shown, heard) = (Arc::new(Mutex::new(State::default())), Rc::new(RefCell::new((None, 0))));
    let changed: Changed = {
        let (shown, heard) = (shown.clone(), heard.clone());
        Box::new(move |_| {
            let mut heard = heard.borrow_mut();
            *heard = (shown.lock().unwrap().current.clone(), heard.1 + 1);
        })
    };
    Scene { desk: Desk::new(sound, asked, shown.clone(), false, changed), ask, shown, heard }
}

impl Scene {
    fn ask(&mut self, ask: Ask) {
        self.ask.send(ask).unwrap();
        self.desk.turn();
    }

    fn names(&self) -> Vec<String> {
        self.shown.lock().unwrap().apps.iter().map(|app| app.key.clone()).collect()
    }

    fn volume(&self) -> u8 {
        self.shown.lock().unwrap().apps[0].volume
    }
}

#[test]
fn the_icon_hears_of_a_switch_that_the_popup_already_showed() {
    let mut s = scene();
    // As the popup and the click with the wheel do. Nothing else differs between these two outputs.
    s.shown.lock().unwrap().current = Some("speakers".into());
    s.ask(Ask::Output("speakers".into()));
    assert_eq!(s.heard.borrow().0.as_deref(), Some("speakers"));
    // And nothing is said twice.
    let times = s.heard.borrow().1;
    s.ask(Ask::Look);
    assert_eq!(s.heard.borrow().1, times);
}

#[test]
fn a_slider_stays_where_it_was_put_during_a_look() {
    let program = plays("gaming", "game.exe");
    let mut s = scene();
    let (ask, shown) = (s.ask.clone(), s.shown.clone());
    world(|w| {
        w.meanwhile = Some(Box::new(move || {
            shown.lock().unwrap().apps[0].volume = 80;
            ask.send(Ask::Volume("game.exe".into(), 80)).unwrap();
        }));
    });
    s.ask(Ask::Look);
    assert_eq!(s.volume(), 80);
    s.desk.turn();
    assert_eq!((s.volume(), program.borrow().volume), (80, 0.8));
    // Also if the look put it back just before it was asked for.
    s.shown.lock().unwrap().apps[0].volume = 50;
    s.ask(Ask::Volume("game.exe".into(), 30));
    assert_eq!(s.volume(), 30);
}

#[test]
fn a_program_that_begins_while_it_is_first_looked_at_is_playing() {
    let program = plays("gaming", "game.exe");
    (program.borrow_mut().state, program.borrow_mut().eager) = (AudioSessionStateInactive, true);
    assert!(scene().shown.lock().unwrap().apps[0].playing);
}

#[test]
fn a_program_that_stopped_and_began_again_is_listened_to_anew() {
    let old = plays("gaming", "game.exe");
    let mut s = scene();
    old.borrow_mut().state = AudioSessionStateExpired;
    let new = plays("gaming", "game.exe");
    s.ask(Ask::Look);
    s.ask(Ask::Volume("game.exe".into(), 20));
    assert_eq!((old.borrow().volume, new.borrow().volume), (0.5, 0.2));
    // Nothing is still held on to.
    assert_eq!((old.borrow().ears, new.borrow().ears), (0, 1));
    drop(s);
    assert_eq!(new.borrow().ears, 0);
}

#[test]
fn it_goes_on_after_windows_sound_was_started_again() {
    plays("gaming", "game.exe");
    let mut s = scene();
    assert_eq!(s.desk.wake, None);
    world(|w| w.off = true);
    s.ask(Ask::Look);
    // Nothing would say when it's back, so it's tried again, but not for ever.
    assert!(s.shown.lock().unwrap().apps.is_empty() && s.desk.wake.is_some());
    let mut tried = 0;
    while s.desk.wake.is_some() {
        s.desk.wake = Some(Instant::now());
        s.desk.turn();
        tried += 1;
    }
    assert_eq!(tried, 8);
    world(|w| (w.off, w.age) = (false, 1));
    s.ask(Ask::Look);
    assert_eq!((s.volume(), s.shown.lock().unwrap().whole.volume, s.desk.tries), (50, 70, 0));
    // Back again before anybody looked: everything is there, but what was held on to is dead.
    world(|w| w.age = 2);
    s.ask(Ask::Look);
    assert_eq!((s.volume(), s.shown.lock().unwrap().whole.volume, s.desk.wake), (50, 70, None));
}

#[test]
fn without_any_output_there_is_still_an_icon() {
    let (sound, _ask, asked) = sound();
    world(|w| *w = World::default());
    let heard = Rc::new(RefCell::new(0));
    let desk = Desk::new(sound, asked, Arc::default(), false, |_: &BTreeMap<String, String>| *heard.borrow_mut() += 1);
    assert_eq!((*heard.borrow(), desk.told == State::default()), (1, true));
}

#[test]
fn closed_it_sleeps_until_a_quiet_program_goes() {
    let program = plays("gaming", "game.exe");
    let mut s = scene();
    assert_eq!(s.desk.wake, None);
    program.borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Look);
    let wait = s.desk.wake.unwrap().duration_since(Instant::now()).as_secs();
    assert!((1795..=1801).contains(&wait), "{wait}");
    // When it's time, it looks without being asked, and then there's nothing to wait for.
    s.desk.sound.skipped += 1900;
    s.desk.wake = Some(Instant::now());
    s.desk.turn();
    assert_eq!(s.desk.wake, None);
}

#[test]
fn a_bunch_of_changes_is_looked_at_once() {
    let mut s = scene();
    let before = world(|w| w.looks);
    let ask = s.ask.clone();
    let fades = std::thread::spawn(move || {
        for _ in 0..20 {
            ask.send(Ask::Look).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    while !fades.is_finished() {
        s.ask(Ask::Look);
    }
    // One for every 30 ms, even if this PC is busy.
    let looks = world(|w| w.looks) - before;
    assert!(looks < 10, "{looks}");
}

#[test]
fn how_loud_things_are_leaves_the_sliders_alone() {
    let program = plays("gaming", "game.exe");
    let mut s = scene();
    s.ask(Ask::Watch(true));
    program.borrow_mut().peak = 0.4;
    // Just moved, and not asked for yet.
    s.shown.lock().unwrap().apps[0].volume = 90;
    s.desk.turn();
    assert_eq!((s.volume(), s.shown.lock().unwrap().apps[0].peak), (90, 0.4));
    // The keys on a keyboard change the volume of everything, and nothing says so.
    world(|w| w.whole = 0.3);
    s.desk.turn();
    assert_eq!(s.shown.lock().unwrap().whole.volume, 30);
    // With nothing new, nothing is drawn.
    let times = s.heard.borrow().1;
    s.desk.turn();
    assert_eq!(s.heard.borrow().1, times);
}

#[test]
fn a_slider_that_went_on_meanwhile_does_not_jump_back() {
    let program = plays("gaming", "game.exe");
    let mut s = scene();
    s.ask(Ask::Watch(true));
    // The wheel turns once more while Windows is still busy with the turn before.
    let turned = |s: &Scene, how: fn(&mut State), ask: Ask| {
        let (shown, tell) = (s.shown.clone(), s.ask.clone());
        world(|w| w.busy = Some(Box::new(move || {
            how(&mut shown.lock().unwrap());
            tell.send(ask).unwrap();
        })));
    };
    turned(&s, |state| state.apps[0].volume = 54, Ask::Volume("game.exe".into(), 54));
    s.ask(Ask::Volume("game.exe".into(), 52));
    assert_eq!(s.volume(), 54);
    s.desk.turn();
    assert_eq!((s.volume(), mix::percent(program.borrow().volume)), (54, 54));
    // Or while it only looks at how loud things are.
    s.ask(Ask::WholeVolume(52));
    turned(&s, |state| state.whole.volume = 54, Ask::WholeVolume(54));
    s.desk.turn();
    assert_eq!(s.shown.lock().unwrap().whole.volume, 54);
    s.desk.turn();
    assert_eq!((s.shown.lock().unwrap().whole.volume, mix::percent(world(|w| w.whole))), (54, 54));
}

#[test]
fn what_sonar_said_is_forgotten_when_it_stops_answering() {
    let mut s = scene();
    let said = Routes::from([("Gaming".to_owned(), "headset".to_owned())]);
    s.ask(Ask::Sonar(Some(said.clone())));
    assert_eq!(s.desk.sound.routes, said);
    let looks = || world(|w| w.looks);
    let before = looks();
    s.ask(Ask::Sonar(Some(said)));
    assert_eq!(looks(), before, "nothing new was said");
    s.ask(Ask::Sonar(None));
    assert!(s.desk.sound.routes.is_empty());
    assert_eq!(looks(), before, "the devices are still the same");
}

#[test]
fn sonar_is_asked_again_while_it_may_still_be_starting() {
    let mut s = scene();
    s.desk.sound.ask_sonar = |_, later| world(|w| w.sonar.push(later));
    s.desk.sound.places.values_mut().for_each(|place| place.output.name = "SteelSeries Sonar - Gaming".into());
    let mut asked = |skip: u64, said: Option<Routes>| {
        s.desk.sound.skipped += skip;
        s.ask(Ask::Sonar(said));
        world(|w| std::mem::take(&mut w.sonar))
    };
    let again = [Duration::from_secs(SONAR_AGAIN)];
    assert_eq!(asked(0, None), again);
    assert!(asked(3, None).is_empty(), "that's under way already");
    assert_eq!(asked(8, None), again);
    assert!(asked(SONAR_STARTS, None).is_empty(), "it isn't there, or won't say");
}

#[test]
fn a_program_that_begins_is_there_without_asking_for_the_devices() {
    let music = plays("gaming", "music.exe");
    let mut s = scene();
    let looks = || world(|w| w.looks);
    let before = looks();
    let game = plays("headset", "game.exe");
    s.ask(Ask::Programs);
    assert_eq!(s.names(), ["game.exe", "music.exe"]);
    (music.borrow_mut().volume, game.borrow_mut().state) = (0.2, AudioSessionStateExpired);
    s.ask(Ask::Programs);
    assert_eq!((s.names(), s.volume()), (vec!["music.exe".to_owned()], 20));
    assert_eq!(looks(), before);
    // Windows says so when it's about the devices, and the popup wants to know anyway when it opens.
    world(|w| w.chosen = ["speakers", "speakers", "chat"].map(Into::into));
    s.ask(Ask::Look);
    assert_eq!((s.shown.lock().unwrap().current.as_deref(), looks()), (Some("speakers"), before + 1));
    world(|w| w.chosen = ["headset", "headset", "chat"].map(Into::into));
    s.ask(Ask::Watch(true));
    assert_eq!((s.shown.lock().unwrap().current.as_deref(), looks()), (Some("headset"), before + 2));
}

#[test]
fn devices_that_no_longer_answer_are_asked_for_again() {
    plays("gaming", "game.exe");
    let mut s = scene();
    // Windows' sound was started again, and all that was said is that a program changed.
    world(|w| w.age = 1);
    let before = world(|w| w.looks);
    s.ask(Ask::Programs);
    assert_eq!((s.volume(), s.shown.lock().unwrap().whole.volume), (50, 70));
    assert_eq!(world(|w| w.looks), before + 1);
    // The same while there's nothing at all, and it goes on trying.
    world(|w| w.off = true);
    s.ask(Ask::Look);
    s.ask(Ask::Programs);
    assert!(s.desk.wake.is_some() && world(|w| w.looks) > before + 1);
}

#[test]
fn the_volume_of_everything_goes_to_the_output_that_was_just_chosen() {
    let mut s = scene();
    // Both at once, before anybody looked.
    s.ask.send(Ask::Output("speakers".into())).unwrap();
    s.ask(Ask::WholeVolume(35));
    assert_eq!(s.desk.sound.current().as_deref(), Some("speakers"));
    assert_eq!((s.shown.lock().unwrap().current.as_deref(), mix::percent(world(|w| w.whole))), (Some("speakers"), 35));
    // And a change from elsewhere counts as soon as Windows has said so.
    world(|w| w.chosen = ["headset", "headset", "chat"].map(Into::into));
    s.ask.send(Ask::Look).unwrap();
    s.ask(Ask::WholeVolume(36));
    assert_eq!(s.desk.sound.current().as_deref(), Some("headset"));
}

#[test]
fn calls_go_back_to_where_they_were_also_after_that_was_unplugged() {
    let (mut sound, ..) = sound();
    let chosen = || world(|w| w.chosen.clone());
    sound.look();
    assert!(sound.choose("headset"));
    assert_eq!(chosen(), ["headset"; 3]);
    assert!(sound.choose("gaming"));
    assert_eq!(chosen(), ["gaming", "gaming", "chat"]);
    // Without chat there's only gaming, but that isn't what anybody chose.
    sound.choose("headset");
    world(|w| w.outputs.retain(|id| *id != "chat"));
    sound.look();
    sound.choose("gaming");
    assert_eq!(chosen(), ["gaming"; 3]);
    sound.choose("headset");
    world(|w| w.outputs.push("chat"));
    sound.look();
    sound.choose("gaming");
    assert_eq!(chosen(), ["gaming", "gaming", "chat"]);
    // This time somebody did.
    world(|w| w.chosen[2] = "gaming".into());
    sound.choose("headset");
    sound.choose("gaming");
    assert_eq!(chosen(), ["gaming"; 3]);
}

#[test]
fn where_calls_went_counts_also_when_that_was_read_late() {
    let (mut sound, ..) = sound();
    sound.look();
    assert!(sound.choose("headset"));
    let late = |at: &str, to: &str| Ask::Calls([(at.to_owned(), to.to_owned())].into());
    sound.act(&late("gaming", "chat"));
    // What it knows itself is newer.
    sound.act(&late("gaming", "headset"));
    assert!(sound.choose("gaming"));
    assert_eq!(world(|w| w.chosen.clone()), ["gaming", "gaming", "chat"]);
}

#[test]
fn a_switch_that_fails_halfway_leaves_everything_as_it_was() {
    let (mut sound, ..) = sound();
    sound.look();
    for refuses in [eConsole, eMultimedia] {
        world(|w| w.refuses = Some(refuses));
        assert!(!sound.choose("speakers"));
        assert_eq!(world(|w| w.chosen.clone()), ["gaming", "gaming", "chat"]);
        assert!(sound.calls.is_empty());
    }
    world(|w| (w.refuses, w.lies) = (None, true));
    assert!(!sound.choose("speakers") && sound.calls.is_empty());
    assert!(!sound.choose("not there"));
}

#[test]
fn a_refused_click_with_the_wheel_is_said_when_the_popup_opens() {
    let mut s = scene();
    let refused = |s: &Scene| s.shown.lock().unwrap().refused;
    world(|w| w.refuses = Some(eConsole));
    s.ask(Ask::Output("speakers".into()));
    s.ask(Ask::Watch(true));
    assert!(refused(&s));
    s.ask(Ask::Watch(false));
    assert!(!refused(&s));
}

#[test]
fn a_program_is_found_in_the_name_of_its_session() {
    for (name, path) in [
        (r"{0.0}.{1}|\Device\HarddiskVolume3\Steam\steam.exe%b{0000}|1%b16756", Some(r"\Device\HarddiskVolume3\Steam\steam.exe")),
        (r"{0.0}.{1}|\Device\HarddiskVolume3\100%bass\player.exe%b{0000}|1%b1", Some(r"\Device\HarddiskVolume3\100%bass\player.exe")),
        ("{0.0}.{1}|#%b{85EB06AC}|1%b#", None),
        ("{0.0}.{1}|Some.App_8wekyb3d8bbwe!App%b{0000}|1%b1", None),
        ("", None),
    ] {
        assert_eq!(path_in(name), path, "{name}");
    }
}

#[test]
fn a_program_on_two_outputs_at_once_is_turned_down_on_both() {
    // Discord: a call on one and its dings on the other. What it left behind on a third keeps the volume it has there.
    let (call, dings, old) = (plays("chat", "discord.exe"), plays("gaming", "discord.exe"), plays("speakers", "discord.exe"));
    old.borrow_mut().state = AudioSessionStateInactive;
    let other = plays("gaming", "game.exe");
    let mut s = scene();
    s.ask(Ask::Watch(true));
    s.ask(Ask::Volume("discord.exe".into(), 20));
    let volumes = || [&call, &dings, &old, &other].map(|p| mix::percent(p.borrow().volume));
    assert_eq!(volumes(), [20, 20, 50, 50]);
    // Muted is muted, wherever it's heard next.
    s.ask(Ask::Mute("discord.exe".into(), true));
    let muted = || [&call, &dings, &old, &other].map(|p| p.borrow().muted);
    assert_eq!(muted(), [true, true, true, false]);
    s.ask(Ask::Mute("discord.exe".into(), false));
    assert_eq!(muted(), [false; 4]);
}

#[test]
fn a_game_has_the_name_that_steam_gives_it() {
    let folder = std::env::temp_dir().join(format!("mixer-steam-{}", std::process::id()));
    let apps = folder.join("steamapps");
    std::fs::create_dir_all(&apps).unwrap();
    let write = |id: u32, dir: &str, name: &str| std::fs::write(apps.join(format!("appmanifest_{id}.acf")), format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n")).unwrap();
    write(1, "PUBG", "PUBG: BATTLEGROUNDS");
    write(2, "Black Ops", "Black Ops™ - Multiplayer");
    write(3, "Black Ops", "Black Ops™");
    let game = |rest: &str| program_name(&format!("{}\\steamapps\\common\\{rest}", folder.display()));
    assert_eq!(game(r"pubg\TslGame\Binaries\Win64\TslGame.exe"), "PUBG: BATTLEGROUNDS");
    assert_eq!(game(r"Black Ops\bo.exe"), "Black Ops");
    // Steam doesn't know it, so it's the file.
    assert_eq!(game(r"Other\other.exe"), "other");
    assert_eq!(game("loose.exe"), "loose");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_microphone_is_for_everything_and_leaves_the_output_alone() {
    world(|w| (w.mics, w.mic) = (vec!["desk", "boom"], ["desk", "desk", "boom"].map(Into::into)));
    let mut s = scene();
    assert_eq!(s.shown.lock().unwrap().mic.as_deref(), Some("desk"));
    s.ask(Ask::Input("boom".into()));
    assert_eq!(world(|w| (w.mic.clone(), w.chosen[0].clone())), (["boom"; 3].map(String::from), "gaming".to_owned()));
    assert_eq!(s.shown.lock().unwrap().mic.as_deref(), Some("boom"));
    // Refused halfway, all of it goes back.
    world(|w| w.refuses = Some(eCommunications));
    s.ask(Ask::Input("desk".into()));
    assert_eq!(world(|w| w.mic.clone()), ["boom"; 3]);
    let shown = s.shown.lock().unwrap();
    assert!(shown.refused && shown.mic.as_deref() == Some("boom"));
}

#[test]
fn the_microphone_is_muted_and_turned_down_and_listened_to_once() {
    world(|w| (w.mics, w.mic, w.talk) = (vec!["desk", "boom"], ["desk"; 3].map(Into::into), (0.9, false, 0)));
    let mut s = scene();
    let talk = |s: &Scene| s.shown.lock().unwrap().talk;
    assert_eq!((talk(&s).volume, talk(&s).muted), (90, false));
    s.ask(Ask::TalkMute(true));
    s.ask(Ask::TalkVolume(40));
    assert_eq!((world(|w| w.talk), talk(&s).volume, talk(&s).muted), ((0.4, true, 1), 40, true));
    // Another one, and none at all: the last one isn't listened to any more.
    s.ask(Ask::Input("boom".into()));
    s.ask(Ask::Look);
    assert_eq!(world(|w| w.talk.2), 1);
    world(|w| (w.mics, w.mic) = Default::default());
    s.ask(Ask::Look);
    assert_eq!((world(|w| w.talk.2), talk(&s)), (0, Whole::default()));
    s.ask(Ask::TalkMute(true));
}

#[test]
fn calls_stay_where_they_are_if_they_are_told_to() {
    let mut s = scene();
    s.ask(Ask::Rules(Rules { calls_along: false, ..Default::default() }));
    s.ask(Ask::Output("speakers".into()));
    assert_eq!(world(|w| w.chosen.clone()), ["speakers", "speakers", "chat"]);
    // Nothing was learned from that, so later they still go along.
    s.ask(Ask::Rules(Rules::default()));
    assert!(s.desk.sound.calls.is_empty());
}

#[test]
fn a_quiet_program_goes_when_the_settings_say() {
    let (quiet, _other) = (plays("gaming", "game.exe"), plays("gaming", "music.exe"));
    let mut s = scene();
    quiet.borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Look);
    s.desk.sound.skipped += 90;
    s.ask(Ask::Look);
    let many = |s: &Scene| s.shown.lock().unwrap().apps.len();
    assert_eq!(many(&s), 2);
    s.ask(Ask::Rules(Rules { stays: 60, ..Default::default() }));
    assert_eq!(many(&s), 1);
}

#[test]
fn the_small_sounds_are_whole_and_soft_at_both_ends() {
    use crate::chime::Chime::*;
    for chime in [Swap, Mute, Unmute, Level] {
        let file = chime.wave(0.4);
        let long = u32::from_le_bytes(file[40..44].try_into().unwrap()) as usize;
        assert_eq!((&file[..4], &file[36..40], file.len()), (&b"RIFF"[..], &b"data"[..], 44 + long));
        let dots: Vec<i16> = file[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let peak = dots.iter().map(|d| d.unsigned_abs()).max().unwrap();
        assert!((2000..9000).contains(&peak), "{chime:?} {peak}");
        assert!(dots[0] == 0 && dots.last().unwrap().abs() < 30);
        // Nothing jumps, which would be heard as a click.
        assert!(dots.windows(2).all(|d| (i32::from(d[0]) - i32::from(d[1])).abs() < 1500), "{chime:?}");
    }
    assert!(is_this(&std::env::current_exe().unwrap().to_string_lossy().to_uppercase()));
}

#[test]
fn no_copy_of_mixer_is_in_its_own_list_whatever_it_is_called() {
    // Read once, however often it's looked at. What the real one says about itself is in tests/mix.rs.
    let folder = folder("copies");
    let copy = on_a_device(&folder.join("Something else.exe"));
    // Somebody else's, which says nothing about itself.
    let other = folder.join("Mixer.exe");
    std::fs::write(&other, "not Mixer").unwrap();
    // Even while it makes one of its small sounds.
    plays("gaming", copy);
    plays("gaming", on_a_device(&std::env::current_exe().unwrap()));
    plays("gaming", on_a_device(&other));
    let mut s = scene();
    s.desk.sound.mixers.insert(copy.to_owned(), true);
    s.ask(Ask::Look);
    assert_eq!(s.names(), ["mixer.exe"]);
    std::fs::remove_dir_all(folder).unwrap();
    // Those from before they said where they're from, and others that are called nearly the same.
    let home = "https://github.com/matisseduffield/mixer";
    for (says, ours) in [
        ([home, "Anything", "", "", "", ""], true),
        (["", "Mixer", "Mixer", "Mixer.exe", "", "0.3.2"], true),
        (["", "MixerTest", "MixerTest", "MixerTest.exe", "", "0.3.2"], true),
        (["", "Mixer", "Mixer", "Mixer.exe", "Somebody", "0.3.2"], false),
        (["", "Mixer", "Mixer", "Mixer.exe", "", "6.1.0"], false),
        (["", "Mixer", "Mixes music", "Mixer.exe", "", "0.3.2"], false),
        (["", "MixerBoard", "MixerBoard", "board.exe", "", "0.3.2"], false),
        ([""; 6], false),
    ] {
        assert_eq!(says_mixer(says), ours, "{says:?}");
    }
}

#[test]
fn a_program_that_is_no_longer_there_goes_but_nothing_alive_does() {
    let folder = folder("gone");
    let file = |name: &str| folder.join(name);
    std::fs::write(file("closed.exe"), "").unwrap();
    // One that runs under a new name since an update of it, and is paused.
    let system = std::path::Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join("cmd.exe");
    std::fs::copy(system, file("renamed.exe")).unwrap();
    let mut runs = std::process::Command::new(file("renamed.exe")).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::fs::rename(file("renamed.exe"), file("renamed.old")).unwrap();
    let quiet = |path: &'static str, process: u32| {
        let program = plays("gaming", path);
        (program.borrow_mut().state, program.borrow_mut().process) = (AudioSessionStateInactive, process);
        program
    };
    quiet(on_a_device(&file("closed.exe")), 0);
    quiet(on_a_device(&file("deleted.exe")), 0);
    // Its number belongs to another program by now.
    quiet(on_a_device(&file("deleted long ago.exe")), std::process::id());
    let renamed = quiet(on_a_device(&file("renamed.exe")), runs.id());
    // On a network, or on a disk without a letter.
    quiet(r"\Device\Mup\server\music\far.exe", 0);
    let plays = plays("gaming", on_a_device(&file("plays.exe")));
    let mut s = scene();
    let names = |s: &Scene| {
        let mut names: Vec<String> = s.desk.sound.sessions.values().map(|session| mix::key(&session.stream.path)).collect();
        names.sort();
        names
    };
    assert_eq!(names(&s), ["closed.exe", "far.exe", "plays.exe", "renamed.exe"]);
    // Gone while it was in the list.
    drop(runs.stdin.take());
    runs.wait().unwrap();
    plays.borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Look);
    assert_eq!(names(&s), ["closed.exe", "far.exe"]);
    assert_eq!((renamed.borrow().ears, plays.borrow().ears), (0, 0), "nobody listens to what's gone");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_muted_program_stays_muted_on_the_next_output() {
    let old = plays("gaming", "music.exe");
    let mut s = scene();
    // It follows to another output, where Windows has its own idea of it.
    let follows = |s: &mut Scene, from: &Rc<RefCell<Program>>, to: &'static str, muted: bool| {
        from.borrow_mut().state = AudioSessionStateExpired;
        let new = plays(to, "music.exe");
        new.borrow_mut().muted = muted;
        s.ask(Ask::Look);
        new
    };
    s.ask(Ask::Mute("music.exe".into(), true));
    let new = follows(&mut s, &old, "speakers", false);
    assert!(new.borrow().muted && s.shown.lock().unwrap().apps[0].muted);
    // It was muted on the first one, and that shouldn't come back later.
    s.ask(Ask::Mute("music.exe".into(), false));
    let new = follows(&mut s, &new, "gaming", true);
    assert!(!new.borrow().muted);
    // Whoever does it in Windows' own mixer means it, and then Windows decides about the rest as well.
    s.ask(Ask::Mute("music.exe".into(), true));
    new.borrow_mut().muted = false;
    s.ask(Ask::Look);
    let new = follows(&mut s, &new, "headset", false);
    assert!(!new.borrow().muted);
}

#[test]
fn a_program_that_is_kept_out_does_not_empty_the_list() {
    plays("gaming", "wallpaper.exe");
    let music = plays("gaming", "music.exe");
    music.borrow_mut().state = AudioSessionStateInactive;
    let mut s = scene();
    assert_eq!(s.names(), ["wallpaper.exe"]);
    // It's still told about, as the settings show it, but what could play is there as well.
    s.ask(Ask::Rules(Rules { hidden: ["wallpaper.exe".to_owned()].into(), ..Default::default() }));
    assert_eq!(s.names(), ["wallpaper.exe", "music.exe"]);
    // As long as nothing else plays.
    plays("gaming", "game.exe");
    s.ask(Ask::Look);
    assert_eq!(s.names(), ["game.exe", "wallpaper.exe"]);
}

#[test]
fn a_microphone_that_could_not_be_opened_is_tried_again() {
    world(|w| (w.mics, w.mic, w.deaf) = (vec!["desk"], ["desk"; 3].map(Into::into), true));
    let mut s = scene();
    world(|w| {
        w.deaf = false;
        w.silent.insert("desk".into());
    });
    plays("gaming", "game.exe");
    s.ask(Ask::Programs);
    assert!(s.shown.lock().unwrap().talk.muted);
}

#[test]
fn muted_is_only_said_when_calls_hear_nothing_either() {
    // Windows gives calls a microphone of their own with some headsets.
    world(|w| (w.mics, w.mic) = (vec!["desk", "boom"], ["desk", "desk", "boom"].map(Into::into)));
    let mut s = scene();
    let muted = |s: &Scene| s.shown.lock().unwrap().talk.muted;
    let silent = || world(|w| w.silent.iter().cloned().collect::<Vec<_>>());
    s.ask(Ask::TalkMute(true));
    assert_eq!((silent(), muted(&s)), (vec!["boom".to_owned(), "desk".to_owned()], true));
    // The headset has a button for it.
    world(|w| w.silent.remove("boom"));
    s.ask(Ask::Look);
    assert!(!muted(&s));
    s.ask(Ask::TalkMute(false));
    assert!(silent().is_empty() && !muted(&s));
    // Both are listened to, and once it's one again only that.
    assert_eq!(world(|w| w.talk.2), 2);
    s.ask(Ask::Input("desk".into()));
    assert_eq!(world(|w| w.talk.2), 1);
}

#[test]
fn a_mute_right_after_another_microphone_is_for_that_one() {
    world(|w| (w.mics, w.mic, w.talk) = (vec!["desk", "boom"], ["desk"; 3].map(Into::into), (0.9, false, 0)));
    let mut s = scene();
    // Both were asked for while it was busy, so it only looks after the last.
    s.ask.send(Ask::Input("boom".into())).unwrap();
    s.ask(Ask::TalkMute(true));
    assert_eq!(world(|w| w.silent.iter().cloned().collect::<Vec<_>>()), ["boom"]);
}

#[test]
fn a_program_turned_down_just_before_it_gets_its_own_output_is_that_soft_there() {
    let music = runs("gaming", "music.exe", MUSIC);
    let mut s = scene();
    s.desk.sound.own_policy = || Ok(Owns.into());
    s.ask(owning(true, &[]));
    s.ask(Ask::Watch(true));
    s.ask(Ask::Volume("music.exe".into(), 10));
    s.ask(Ask::Own("music.exe".into(), Some("speakers".into())));
    // It moves, and Windows has it at full volume there.
    music.borrow_mut().state = AudioSessionStateInactive;
    let moved = runs("speakers", "music.exe", MUSIC);
    moved.borrow_mut().volume = 1.0;
    s.ask(Ask::Programs);
    assert_eq!(mix::percent(moved.borrow().volume), 10);
}

#[test]
fn a_program_that_played_a_moment_ago_stays_when_windows_makes_it_a_new_session() {
    let (music, _game) = (plays("gaming", "music.exe"), plays("gaming", "game.exe"));
    let mut s = scene();
    // It plays for an hour and is paused. A minute later another output is chosen, and it goes there without playing on yet.
    s.desk.sound.skipped += 3600;
    music.borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Programs);
    s.desk.sound.skipped += 60;
    music.borrow_mut().state = AudioSessionStateExpired;
    let moved = plays("speakers", "music.exe");
    moved.borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Programs);
    assert_eq!(s.names(), ["game.exe", "music.exe"]);
    // The half hour goes on from when it was paused.
    s.desk.sound.skipped += 30 * 60 - 30;
    s.ask(Ask::Programs);
    assert_eq!(s.names(), ["game.exe"]);
}

#[test]
fn a_program_whose_session_was_made_anew_while_it_played_was_heard_just_now() {
    let (music, _game) = (plays("gaming", "music.exe"), plays("gaming", "game.exe"));
    let mut s = scene();
    s.desk.sound.skipped += 3600;
    music.borrow_mut().state = AudioSessionStateExpired;
    // By the same name, on the same output.
    plays("gaming", "music.exe").borrow_mut().state = AudioSessionStateInactive;
    s.ask(Ask::Programs);
    assert_eq!(s.names(), ["game.exe", "music.exe"]);
}

#[test]
fn any_number_for_how_long_programs_stay_is_survived() {
    let quiet = plays("gaming", "game.exe");
    let mut s = scene();
    quiet.borrow_mut().state = AudioSessionStateInactive;
    let file = folder("stays").join("mixer.json");
    for stays in [u64::MAX, u64::MAX / 2, 1_000_000_000_000_000_000] {
        std::fs::write(&file, format!("{{\"prefs\": {{\"stays\": {stays}}}}}")).unwrap();
        s.ask(Ask::Rules(Rules { stays: crate::keep::Kept::load(&file).prefs.stays, ..Default::default() }));
        assert!(s.desk.wake.is_some());
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn a_busy_start_does_not_use_up_the_tries() {
    let mut s = scene();
    world(|w| w.off = true);
    // Windows' sound isn't there for a few seconds, and says so many times over.
    for _ in 0..12 {
        s.ask(Ask::Look);
    }
    let wait = s.desk.wake.expect("it goes on trying").duration_since(Instant::now());
    assert!(wait <= Duration::from_secs(1), "{wait:?}");
    world(|w| (w.off, w.age) = (false, 1));
    s.desk.wake = Some(Instant::now());
    s.desk.turn();
    assert_eq!((s.shown.lock().unwrap().whole.volume, s.desk.wake), (70, None));
}

/// Windows takes these microphones for everything.
fn takes(mics: &[&'static str], now: &str) {
    world(|w| (w.mics, w.mic) = (mics.to_vec(), [now; 3].map(Into::into)));
}

fn silent() -> Vec<String> {
    world(|w| w.silent.iter().cloned().collect())
}

fn talks(s: &Scene) -> bool {
    !s.shown.lock().unwrap().talk.muted
}

#[test]
fn whoever_is_muted_stays_muted_on_the_next_microphone() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    // The headset's battery is empty, or somebody chose another one in Windows.
    takes(&["boom"], "boom");
    s.ask(Ask::Look);
    assert_eq!((silent(), talks(&s)), (vec!["boom".to_owned(), "desk".to_owned()], false));
    // Heard again, and then the first one is too, as soon as it's back.
    s.ask(Ask::TalkMute(false));
    assert!(talks(&s) && !silent().contains(&"boom".to_owned()));
    takes(&["desk", "boom"], "desk");
    s.ask(Ask::Look);
    assert!(silent().is_empty() && talks(&s), "{:?}", silent());
}

#[test]
fn a_mute_outlasts_a_while_without_any_microphone() {
    takes(&["desk"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    world(|w| (w.mics, w.mic) = Default::default());
    s.ask(Ask::Look);
    takes(&["boom"], "boom");
    s.ask(Ask::Look);
    assert!(!talks(&s));
}

#[test]
fn another_microphone_for_calls_alone_is_muted_too() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    world(|w| w.mic[2] = "boom".into());
    s.ask(Ask::Look);
    assert!(!talks(&s) && silent().len() == 2);
    // It's no longer in use, and still nobody is left muted by accident.
    world(|w| w.mic[2] = "desk".into());
    s.ask(Ask::Look);
    s.ask(Ask::TalkMute(false));
    assert!(silent().is_empty());
}

#[test]
fn a_mute_from_a_button_on_the_microphone_or_from_windows_counts_as_well() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    world(|w| w.silent.insert("desk".into()));
    s.ask(Ask::Programs);
    takes(&["desk", "boom"], "boom");
    s.ask(Ask::Look);
    assert!(!talks(&s));
    // And the other way round.
    world(|w| w.silent.remove("boom"));
    s.ask(Ask::Programs);
    assert!(talks(&s));
    takes(&["desk", "boom"], "desk");
    s.ask(Ask::Look);
    assert!(talks(&s));
}

#[test]
fn a_microphone_that_somebody_else_keeps_muted_is_left_alone() {
    // A webcam's, say, that was switched off in Windows for good.
    world(|w| w.silent.insert("webcam".into()));
    takes(&["desk", "webcam"], "desk");
    let mut s = scene();
    s.ask(Ask::Hushed(None));
    takes(&["webcam"], "webcam");
    s.ask(Ask::Look);
    assert!(!talks(&s));
    // Nobody muted the first one.
    takes(&["desk", "webcam"], "desk");
    s.ask(Ask::Look);
    assert_eq!((talks(&s), silent()), (true, vec!["webcam".to_owned()]));
    // Muted and heard again on the way past, it's as it was.
    s.ask(Ask::TalkMute(true));
    takes(&["desk", "webcam"], "webcam");
    s.ask(Ask::Look);
    takes(&["desk", "webcam"], "desk");
    s.ask(Ask::Look);
    s.ask(Ask::TalkMute(false));
    assert_eq!(silent(), ["webcam"]);
}

#[test]
fn a_microphone_is_muted_before_it_is_chosen() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    world(|w| (w.refuses, w.lies) = (Some(eConsole), false));
    s.ask(Ask::Input("boom".into()));
    // Refused, so it's nobody's business.
    assert_eq!((silent(), talks(&s)), (vec!["desk".to_owned()], false));
    world(|w| w.refuses = None);
    s.ask(Ask::Input("boom".into()));
    assert_eq!((silent().len(), talks(&s)), (2, false));
}

/// What would be written down.
fn left(s: &Scene) -> Hush {
    s.shown.lock().unwrap().hush.clone().unwrap()
}

#[test]
fn a_mute_is_remembered_for_the_next_start() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    assert_eq!(s.shown.lock().unwrap().hush, None, "nothing is written over what wasn't read");
    s.ask(Ask::Hushed(None));
    s.ask(Ask::TalkMute(true));
    let kept = left(&s);
    assert_eq!(kept, Hush { on: true, mics: ["desk".to_owned()].into() });
    // Another one took over while the PC was off. It's found before what was written down is told, or after.
    takes(&["desk", "boom"], "boom");
    let mut s = scene();
    assert!(talks(&s));
    s.ask(Ask::Hushed(Some(kept.clone())));
    assert!(!talks(&s));
    s.ask(Ask::TalkMute(false));
    assert!(silent().is_empty() && left(&s) == Hush::default());
    // Without any microphone at first.
    world(|w| (w.mics, w.mic) = Default::default());
    let mut s = scene();
    s.ask(Ask::Hushed(Some(kept)));
    takes(&["boom"], "boom");
    s.ask(Ask::Look);
    assert!(!talks(&s));
}

#[test]
fn at_the_start_nobody_is_muted_or_heard_against_their_will() {
    let kept = |on: bool, mics: &[&str]| Some(Hush { on, mics: mics.iter().map(|id| (*id).to_owned()).collect() });
    // Somebody unmuted it in Windows while Mixer was closed.
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::Hushed(kept(true, &["desk"])));
    assert!(talks(&s) && !left(&s).on);
    // Muted at the start for whatever reason: that stays, and the next one is as muted as the icon said.
    for last in [None, kept(false, &["desk"])] {
        world(|w| w.silent = ["desk".to_owned()].into());
        takes(&["desk", "boom"], "desk");
        let mut s = scene();
        let new = last.is_none();
        s.ask(Ask::Hushed(last));
        assert!(!talks(&s));
        takes(&["desk", "boom"], "boom");
        s.ask(Ask::Look);
        assert_eq!(talks(&s), !new);
    }
    // Said since, that's newer than what was read late.
    world(|w| w.silent.clear());
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    s.ask(Ask::Hushed(kept(false, &["boom"])));
    assert!(!talks(&s) && left(&s) == kept(true, &["boom", "desk"]).unwrap());
}

#[test]
fn a_microphone_that_does_not_answer_is_not_one_that_was_unmuted() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    world(|w| w.off = true);
    s.ask(Ask::Programs);
    world(|w| (w.off, w.age) = (false, 1));
    takes(&["desk", "boom"], "boom");
    s.ask(Ask::Look);
    assert!(!talks(&s));
}

#[test]
fn the_next_microphone_is_muted_without_waiting_for_the_rest() {
    takes(&["desk", "boom"], "desk");
    let mut s = scene();
    s.ask(Ask::TalkMute(true));
    // Windows is slow to say which outputs there are, and by then it's muted already.
    takes(&["boom"], "boom");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let at = seen.clone();
    world(|w| w.meanwhile = Some(Box::new(move || *at.borrow_mut() = silent())));
    s.ask(Ask::Look);
    assert!(seen.borrow().contains(&"boom".to_owned()));
}
