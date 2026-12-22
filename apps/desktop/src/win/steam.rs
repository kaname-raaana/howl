//! What Steam says of itself on Windows: its process, by the id it writes
//! as it starts, and the app it runs, both under the user's own key.

use howl_desktop::Steam;
use nsh_platform_windows::windows::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
use nsh_platform_windows::windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use nsh_platform_windows::windows::core::PWSTR;

use super::registry::{read_dword, read_sz};

const STEAM: &str = r"Software\Valve\Steam";
const PROGRAM: &str = "steam.exe";

pub fn read() -> Steam {
    let dword = |key: &str, name| read_dword(&format!(r"{STEAM}{key}"), name).unwrap_or(0);
    let running_app = dword("", "RunningAppID");
    Steam {
        alive: is_steam(dword(r"\ActiveProcess", "pid")),
        running_app,
        app_flag: dword(&format!(r"\Apps\{running_app}"), "Running") == 1,
        dir: read_sz(STEAM, "SteamPath").unwrap_or_default().into(),
    }
}

/// Whether the process `pid` lives and is Steam's: after a crash, another
/// program may have the id.
fn is_steam(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: a plain call; the handle it gives is closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let steam = lives(process) && program(process).is_some_and(|p| is_program(&p));
    // SAFETY: `process` is open, and nothing uses it after.
    let _ = unsafe { CloseHandle(process) };
    steam
}

/// A process that ended keeps its id while anyone holds a handle of it.
fn lives(process: HANDLE) -> bool {
    let mut code = 0;
    // SAFETY: `process` is open for queries, and `code` lives through the
    // call.
    unsafe { GetExitCodeProcess(process, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32
}

/// The path of the program that `process` runs.
fn program(process: HANDLE) -> Option<String> {
    // The longest path Windows gives.
    let mut units = vec![0u16; 1 << 15];
    let mut len = units.len() as u32;
    // SAFETY: `process` is open for queries, and `units` holds `len` units.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(units.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    String::from_utf16(units.get(..len as usize)?).ok()
}

fn is_program(path: &str) -> bool {
    (path.rsplit('\\').next()).is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM))
}
