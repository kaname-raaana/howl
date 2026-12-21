//! Only Android shows an ongoing call notification.

use crate::CallNotice;

/// Does nothing: no notification shows the call here, so no system
/// control calls `press_call_control` either.
pub fn set_call_notice(_: CallNotice<'_>) {}
