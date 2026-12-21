//! The Windows build the app runs on, as `RtlGetVersion` reports it:
//! `GetVersionEx` reports what the exe's manifest declares, not the build.

use nsh_platform_windows::windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress,
};
use nsh_platform_windows::windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use nsh_platform_windows::windows::core::{s, w};

/// The first build of Windows 11 22H2. NSH asks the system for a window's
/// backdrop only from this build on (its `SYSTEM_BACKDROP_BUILD`); before
/// it, the window keeps its own opaque background.
const SYSTEM_BACKDROP_BUILD: u32 = 22621;

/// The system draws Mica behind a window that asks for it.
pub fn draws_backdrop() -> bool {
    build().is_some_and(|b| b >= SYSTEM_BACKDROP_BUILD)
}

fn build() -> Option<u32> {
    type RtlGetVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
    // SAFETY: ntdll is loaded in every process; `RtlGetVersion` has the
    // signature above and fills the structure whose size is set.
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(ntdll, s!("RtlGetVersion"))?;
        let get: RtlGetVersion = std::mem::transmute(proc);
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        (get(&mut info) == 0).then_some(info.dwBuildNumber)
    }
}
