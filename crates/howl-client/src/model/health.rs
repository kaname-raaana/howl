//! A server's link over the last hour: each ping's round trip, the voice
//! that never came, and the intervals it was down.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use howl_proto::{PING_INTERVAL, VoiceId};
use tokio::time::Instant;

use crate::view::{LINK_HISTORY, LinkSample};

/// The longest jump in a speaker's frame numbers that counts as lost
/// frames. A sender numbers each 20 ms frame, sent or not: its voice gate
/// holds a pause back and, as it opens, sends the last 4 frames held, so a
/// pause leaves a jump of any length. Up to 3 frames only a pause of 400
/// to 440 ms after the gate's 300 ms hangover leaves one, while most
/// losses on a path are that short.
const LOST_RUN: u32 = 3;

#[derive(Default)]
pub(super) struct Health {
    samples: Arc<[LinkSample]>,
    /// While the link is down after it was online: when the next interval
    /// with no round trip ends.
    down_until: Option<Instant>,
    voices: HashMap<VoiceId, Heard>,
    /// Packets heard and frames lost since the last sample.
    heard: u32,
    lost: u32,
}

/// One speaker's frames as they came.
struct Heard {
    newest: u32,
    /// Bit `i`: frame `newest - 1 - i` counted as lost, so one that comes
    /// late counts as heard after all.
    missing: u64,
}

impl Health {
    pub(super) fn samples(&self) -> Arc<[LinkSample]> {
        self.samples.clone()
    }

    /// A session came online: the voices it hears are new.
    pub(super) fn online(&mut self) {
        self.down_until = None;
        self.voices.clear();
    }

    /// A ping came back after `rtt`.
    pub(super) fn pong(&mut self, rtt_ms: u128) {
        let total = self.heard + self.lost;
        let loss = (total > 0).then(|| (self.lost * 1000 / total) as u16);
        (self.heard, self.lost) = (0, 0);
        self.push(LinkSample {
            rtt_ms: Some(rtt_ms.min(u16::MAX.into()) as u16),
            loss_permille: loss,
        });
    }

    /// The online link dropped: the interval it dropped in is down.
    pub(super) fn dropped(&mut self, now: Instant) {
        (self.heard, self.lost) = (0, 0);
        self.push(LinkSample::default());
        self.down_until = Some(now + PING_INTERVAL);
    }

    /// Marks each interval of the drop that ended by `now`, at most the
    /// history's worth after a long sleep; whether one did.
    pub(super) fn tick(&mut self, now: Instant) -> bool {
        let Some(until) = self.down_until.filter(|until| *until <= now) else {
            return false;
        };
        let due = ((now - until).as_millis() / PING_INTERVAL.as_millis()) as u32 + 1;
        for _ in 0..due.min(LINK_HISTORY as u32) {
            self.push(LinkSample::default());
        }
        self.down_until = Some(until + PING_INTERVAL * due);
        true
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.down_until
    }

    /// A voice packet of `voice`'s frame `frame` came.
    pub(super) fn voice(&mut self, voice: VoiceId, frame: u32) {
        let heard = match self.voices.entry(voice) {
            Entry::Vacant(v) => {
                v.insert(Heard {
                    newest: frame,
                    missing: 0,
                });
                self.heard += 1;
                return;
            }
            Entry::Occupied(o) => o.into_mut(),
        };
        let ahead = frame.wrapping_sub(heard.newest) as i32;
        if ahead > 0 {
            let gap = ahead as u32 - 1;
            let kept = heard.missing.checked_shl(ahead as u32).unwrap_or(0);
            heard.missing = match gap <= LOST_RUN {
                true => {
                    self.lost += gap;
                    kept | ((1 << gap) - 1)
                }
                false => kept,
            };
            heard.newest = frame;
            self.heard += 1;
        } else if ahead < 0 {
            let bit = 1u64.checked_shl(ahead.unsigned_abs() - 1).unwrap_or(0);
            if heard.missing & bit != 0 {
                heard.missing &= !bit;
                self.lost = self.lost.saturating_sub(1);
                self.heard += 1;
            }
        }
    }

    fn push(&mut self, sample: LinkSample) {
        let keep = self.samples.len().min(LINK_HISTORY - 1);
        let old = self.samples[self.samples.len() - keep..].iter().copied();
        self.samples = old.chain([sample]).collect();
    }
}
