//! The tick of the session's last input, which `GetLastInputInfo` tells:
//! it changes only with input, so comparing two reads tells input with no
//! clock read beside it.

use nsh_platform_windows::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, LASTINPUTINFO,
};

pub fn input_mark() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a LASTINPUTINFO with its size set, as the call
    // asks, and lives through it.
    unsafe { GetLastInputInfo(&mut info) }
        .as_bool()
        .then_some(info.dwTime)
}
