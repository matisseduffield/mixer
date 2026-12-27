//! Lists what Sonar plays into, the outputs, the microphones and the programs on each, and changes nothing.
use windows::{core::*, Win32::{Devices::FunctionDiscovery::*, Media::Audio::*, Media::Audio::Endpoints::*, System::Com::*}};
fn main() -> Result<()> { unsafe {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let since = std::time::Instant::now();
    println!("SONAR {:#?} in {:?}", mixer::sonar::ask(), since.elapsed());
    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
  for (what, flow) in [("OUTPUTS", eRender), ("MICROPHONES", eCapture)] {
    println!("\n{what}");
    for (n, role) in [("console", eConsole), ("multimedia", eMultimedia), ("communications", eCommunications)] {
        println!("{n}: {}", e.GetDefaultAudioEndpoint(flow, role)?.GetId()?.to_string()?);
    }
    let all = e.EnumAudioEndpoints(flow, DEVICE_STATE(0xF))?;
    for i in 0..all.GetCount()? {
        let d = all.Item(i)?; let p = d.OpenPropertyStore(STGM_READ)?;
        let state = d.GetState()?;
        println!("\n{:?} form {} | {} | {} | {}", state, p.GetValue(&PKEY_AudioEndpoint_FormFactor).unwrap_or_default(), p.GetValue(&PKEY_Device_FriendlyName).unwrap_or_default(), p.GetValue(&PKEY_Device_DeviceDesc).unwrap_or_default(), d.GetId()?.to_string()?);
        if state != DEVICE_STATE_ACTIVE { continue }
        let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
        println!("  volume {} muted {}", v.GetMasterVolumeLevelScalar()?, v.GetMute()?.as_bool());
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        let s = m.GetSessionEnumerator()?;
        for i in 0..s.GetCount()? {
            let c: IAudioSessionControl2 = s.GetSession(i)?.cast()?; let v: ISimpleAudioVolume = c.cast()?; let peak: IAudioMeterInformation = c.cast()?;
            println!("  pid {} state {:?} vol {} mute {} peak {} name {:?} icon {:?} sys {} id {}", c.GetProcessId().unwrap_or(0), c.GetState()?, v.GetMasterVolume()?, v.GetMute()?.as_bool(), peak.GetPeakValue()?, c.GetDisplayName()?.to_string(), c.GetIconPath()?.to_string(), c.IsSystemSoundsSession().0, c.GetSessionInstanceIdentifier()?.to_string()?);
        }
    }
  }
    Ok(())
} }
