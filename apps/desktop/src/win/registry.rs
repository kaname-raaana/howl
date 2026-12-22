//! Values of the current user's registry.

use nsh_platform_windows::windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use nsh_platform_windows::windows::core::HSTRING;

pub fn read_dword(subkey: &str, name: &str) -> Option<u32> {
    let (key, name) = (HSTRING::from(subkey), HSTRING::from(name));
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `val` holds 4 bytes (`size`), matching `RRF_RT_REG_DWORD`.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        )
    };
    code.is_ok().then_some(val)
}

pub fn read_sz(subkey: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(subkey), HSTRING::from(name));
    let mut units = vec![0u16; 1024];
    let mut size = (units.len() * 2) as u32;
    // SAFETY: `units` holds `size` bytes, matching `RRF_RT_REG_SZ`.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(units.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if code.is_err() {
        return None;
    }
    units.truncate(size as usize / 2);
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16(&units[..end]).ok()
}
