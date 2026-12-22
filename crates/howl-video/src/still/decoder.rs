//! A still through the decoder that a watch uses.

use std::sync::mpsc::sync_channel;
use std::time::Instant;

use crate::{Decoder, Frame, Still};

/// The picture of `frame`. The system's calls take no deadline.
pub fn decode(frame: &Frame, _: Instant) -> Option<Still> {
    let (tx, pictures) = sync_channel(1);
    let mut decoder = Decoder::for_still(move |decoded| {
        let _ = tx.try_send(decoded.ok());
    });
    decoder.decode(frame);
    // The decoder ends once its frame is out.
    drop(decoder);
    pictures.try_recv().ok()??.read()
}
