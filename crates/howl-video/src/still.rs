//! The picture of one keyframe, which a share shows those who do not
//! watch it yet.

use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "android")]
use crate::mediacodec::still as decode;
use crate::{Frame, Still};
#[cfg(not(target_os = "android"))]
use decoder::decode;

#[cfg(not(target_os = "android"))]
mod decoder;

/// How long a decoder may take to start, decode one frame and end.
const DEADLINE: Duration = Duration::from_secs(2);

/// The picture of `frame`, a keyframe, at its own size. A decoder of its
/// own decodes it, apart from those of the watch and the preview, and ends
/// with it. It blocks for as long as that takes, 2 s at most. `None` for a frame that is no keyframe or does not decode.
pub fn still_of(frame: &Frame) -> Option<Still> {
    if !frame.keyframe {
        return None;
    }
    // The system's calls take no deadline, so they run on a thread of their
    // own: one that hangs past it lets go of its decoder once it goes on.
    let (done, picture) = sync_channel(1);
    let (frame, until) = (frame.clone(), Instant::now() + DEADLINE);
    let work = move || {
        let _ = done.send(decode(&frame, until));
    };
    (thread::Builder::new().name("howl-still".into()))
        .spawn(work)
        .ok()?;
    picture.recv_timeout(DEADLINE).ok()?
}
