//! Plays something far too soft to hear, for testing: on each output whose name has one of the words it's given.
//! Copy it to `Discord.exe` and Windows takes it for that.
use windows::{Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Media::Audio::*, System::Com::*}, core::Result};

fn main() -> Result<()> {
    let words: Vec<String> = std::env::args().skip(2).collect();
    let seconds: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut playing = Vec::new();
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            if !words.iter().any(|word| name.contains(word)) {
                continue;
            }
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, format, None)?;
            let (size, way): (u32, IAudioRenderClient) = (client.GetBufferSize()?, client.GetService()?);
            client.Start()?;
            println!("playing on {name}");
            playing.push((client, way, size, usize::from((*format).nChannels), (*format).nSamplesPerSec as f32, 0u32));
        }
        for _ in 0..seconds * 50 {
            for (client, way, size, channels, rate, at) in &mut playing {
                let room = *size - client.GetCurrentPadding()?;
                let to = std::slice::from_raw_parts_mut(way.GetBuffer(room)?.cast::<f32>(), room as usize * *channels);
                for frame in to.chunks_exact_mut(*channels) {
                    // 60 dB under the loudest there is.
                    frame.fill(0.0015 * (*at as f32 * 200.0 * std::f32::consts::TAU / *rate).sin());
                    *at += 1;
                }
                way.ReleaseBuffer(room, 0)?;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    Ok(())
}
