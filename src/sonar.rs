//! Where SteelSeries Sonar sends what it's given. Its outputs aren't real: "Gaming" ends up in a headset, but only Sonar knows in
//! which. It says so to anybody on this PC, at an address of its own. Nothing is changed there, and nothing leaves the PC.

use serde_json::Value;
use std::collections::BTreeMap;
use windows::Win32::Networking::WinHttp::*;
use windows_core::PCWSTR;

/// Sonar's name for each of its own ("Gaming", "Microphone") and the real one that it belongs to.
pub type Routes = BTreeMap<String, String>;

const ROLES: [(&str, &str); 5] = [("game", "Gaming"), ("chat", "Chat"), ("media", "Media"), ("aux", "Aux"), ("mic", "Microphone")];

/// `None` if it isn't running or says something else than expected.
pub fn ask() -> Option<Routes> {
    let folder = std::env::var_os("ProgramData")?;
    let all: Value = serde_json::from_slice(&std::fs::read(std::path::Path::new(&folder).join("SteelSeries/GG/coreProps.json")).ok()?).ok()?;
    let apps: Value = serde_json::from_str(&get(&format!("https://{}", all["ggEncryptedAddress"].as_str()?), "/subApps")?).ok()?;
    let sonar = apps["subApps"]["sonar"]["metadata"]["webServerAddress"].as_str()?.trim_end_matches('/').to_owned();
    // While streaming it keeps two sets, and there's no single answer.
    if get(&sonar, "/mode/")?.trim().trim_matches('"') != "classic" {
        return None;
    }
    routes(&get(&sonar, "/classicRedirections")?)
}

pub fn routes(text: &str) -> Option<Routes> {
    let all: Vec<Value> = serde_json::from_str(text).ok()?;
    let one = |line: &Value| {
        let (_, role) = ROLES.iter().find(|(id, _)| line["id"].as_str() == Some(id))?;
        Some((role.to_string(), line["deviceId"].as_str().filter(|id| !id.is_empty())?.to_owned()))
    };
    Some(all.iter().filter_map(one).collect())
}

/// Whether it's a port on this PC, and which one.
pub fn here(address: &str) -> Option<(bool, u16)> {
    let (kind, rest) = address.split_once("://")?;
    let port = rest.strip_prefix("127.0.0.1:")?.parse().ok()?;
    matches!(kind, "http" | "https").then_some((kind == "https", port))
}

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn get(address: &str, path: &str) -> Option<String> {
    let (safe, port) = here(address)?;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let some = |handle: *mut core::ffi::c_void| (!handle.is_null()).then_some(Handle(handle));
    let (host, path, verb) = (wide("127.0.0.1"), wide(path), wide("GET"));
    unsafe {
        let session = some(WinHttpOpen(PCWSTR::null(), WINHTTP_ACCESS_TYPE_NO_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 1000, 1000, 1000, 1000).ok()?;
        // Once Sonar has closed, another program may have its port, and could send this on to anywhere.
        WinHttpSetOption(Some(session.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes())).ok()?;
        let line = some(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0))?;
        let request = some(WinHttpOpenRequest(line.0, PCWSTR(verb.as_ptr()), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        if safe {
            // It signed that itself, and nobody vouches for a program on this same PC. Nothing secret is said either way.
            let fine = SECURITY_FLAG_IGNORE_UNKNOWN_CA | SECURITY_FLAG_IGNORE_CERT_CN_INVALID | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE;
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_SECURITY_FLAGS, Some(&fine.to_ne_bytes())).ok()?;
        }
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut all = Vec::new();
        loop {
            let (mut part, mut long) = ([0u8; 4096], 0);
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut long).ok()?;
            if long == 0 {
                return String::from_utf8(all).ok();
            }
            all.extend(&part[..long as usize]);
            if all.len() > 1 << 20 {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    #[test]
    fn nobody_can_send_it_somewhere_else() {
        let (here, elsewhere) = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").unwrap()).into();
        let (at, to) = (here.local_addr().unwrap().port(), elsewhere.local_addr().unwrap().port());
        // Another program has Sonar's port by now, and says to ask at another address.
        std::thread::spawn(move || {
            let (mut line, _) = here.accept().unwrap();
            let _ = line.read(&mut [0; 4096]);
            let _ = write!(line, "HTTP/1.1 302 Found\r\nLocation: http://localhost:{to}/away\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let (tell, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut line, _) = elsewhere.accept().unwrap();
            let _ = tell.send(());
            let _ = write!(line, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno");
        });
        let said = get(&format!("http://127.0.0.1:{at}"), "/subApps");
        assert!(asked.recv_timeout(Duration::from_millis(500)).is_err(), "it went there, and heard {said:?}");
    }
}
