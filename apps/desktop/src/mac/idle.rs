//! The time of the session's last input. macOS tells only the seconds
//! since it, which grow while no one uses the device, so the mark is that
//! time on a clock of the app's own: the read's time less those seconds,
//! in whole seconds since the first read. It changes only with input.

use std::sync::OnceLock;
use std::time::Instant;

use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

/// `kCGAnyInputEventType` (`CGEventTypes.h`): any key, pointer or other
/// input event. The crate names no constant for it.
const ANY_INPUT: CGEventType = CGEventType(!0);

static EPOCH: OnceLock<Instant> = OnceLock::new();

pub fn input_mark() -> Option<u32> {
    let epoch = *EPOCH.get_or_init(Instant::now);
    let idle = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        ANY_INPUT,
    );
    mark(epoch.elapsed().as_secs_f64(), idle)
}

/// The mark of input `idle` seconds before `now`, both in seconds.
/// Input before the epoch gives a negative time; it wraps, as the mark
/// needs only to equal itself.
fn mark(now: f64, idle: f64) -> Option<u32> {
    (idle.is_finite() && idle >= 0.0).then(|| (now - idle).floor() as i64 as u32)
}

#[cfg(test)]
mod tests {
    /// Reads with no input between them give one mark; input gives a new
    /// one, also when the input came before the first read.
    #[test]
    fn the_mark_changes_only_with_input() {
        // No `use`: the appkit test loads this file without its tests.
        let mark = super::mark;
        assert_eq!(mark(10.2, 4.0), mark(40.2, 34.0), "no input");
        assert_ne!(mark(40.2, 34.0), mark(70.2, 2.0), "input");
        assert_eq!(mark(0.1, 300.5), mark(30.1, 330.5), "before the epoch");
        assert_eq!(mark(5.0, f64::NAN), None);
        assert_eq!(mark(5.0, -1.0), None);
    }
}
