//! The call's Live Activity on iOS, in the Dynamic Island and on the lock
//! screen: ios/Call/Bridge.swift drives ActivityKit, and hands each press
//! that the widget extension relays to `on_relay`.
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{CStr, CString, c_char};
use std::ptr;
use std::sync::Once;

use crate::call_activity::{self, Activity, RELAY};
use crate::{CallNotice, press_call_control};

unsafe extern "C" {
    fn howl_activity_listen(name: *const c_char, on: extern "C" fn(*const c_char));
    fn howl_activity_show(
        title: *const c_char,
        channel: *const c_char,
        server: *const c_char,
        since_ms: i64,
        muted: bool,
        mic_label: *const c_char,
        mic_press: *const c_char,
        leave_label: *const c_char,
        leave_press: *const c_char,
    );
    fn howl_activity_end();
}

extern "C" fn on_relay(name: *const c_char) {
    // SAFETY: Bridge.swift passes a NUL-terminated name that lives for
    // this call.
    let name = unsafe { CStr::from_ptr(name) };
    if let Some(control) = name.to_str().ok().and_then(call_activity::relayed) {
        press_call_control(control);
    }
}

fn text(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

/// Shows the call's Live Activity in a call, updates it as the call
/// changes, and ends it with the call.
pub fn set_call_notice(notice: CallNotice<'_>) {
    static LISTEN: Once = Once::new();
    LISTEN.call_once(|| {
        for (_, name) in RELAY {
            let name = text(name);
            // SAFETY: Swift copies the name before it returns.
            unsafe { howl_activity_listen(name.as_ptr(), on_relay) };
        }
    });
    let Some(Activity {
        title,
        channel,
        server,
        since,
        mic,
        leave,
    }) = call_activity::activity(notice)
    else {
        // SAFETY: no arguments; Swift queues the end after earlier calls.
        unsafe { howl_activity_end() };
        return;
    };
    let (title, channel, server) = (text(title), text(channel), text(server));
    let mic_label = mic.map(|m| text(m.key.label));
    let mic_press = mic.map(|m| text(m.key.press));
    let leave_label = leave.map(|l| text(l.label));
    let leave_press = leave.map(|l| text(l.press));
    let ptr = |s: &Option<CString>| s.as_ref().map_or(ptr::null(), |s| s.as_ptr());
    // SAFETY: every pointer is null or a NUL-terminated string that lives
    // until this returns, and Swift copies them before it returns.
    unsafe {
        howl_activity_show(
            title.as_ptr(),
            channel.as_ptr(),
            server.as_ptr(),
            // -1: no timer.
            since.map_or(-1, |ms| ms as i64),
            mic.is_some_and(|m| m.muted),
            ptr(&mic_label),
            ptr(&mic_press),
            ptr(&leave_label),
            ptr(&leave_press),
        );
    }
}
