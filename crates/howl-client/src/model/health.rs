//! A server's link over the last hour: each ping's round trip, the voice
//! the server sent this device that never came, and each drop.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::view::{LINK_HISTORY, LinkMark};

/// How far behind the newest datagram a late one still counts as heard:
/// over 2 s of one speaker's voice. The server numbers the datagrams it
/// sends each listener, so a number it skipped never went out.
const REORDER: u64 = 128;

#[derive(Default)]
pub(super) struct Health {
    marks: Arc<[LinkMark]>,
    /// The marks made so far, and so the number of the next one.
    made: u64,
    heard: Heard,
}

/// One session's voice datagrams since the last mark: the server numbers
/// them from 0 each session.
#[derive(Default)]
struct Heard {
    /// One past the newest number heard.
    top: u64,
    /// The numbers below `top`, within `REORDER` of it, not heard yet,
    /// each with the number of the mark its loss counts toward, so one
    /// that comes late corrects that mark.
    missing: VecDeque<(u64, u64)>,
    due: u32,
    lost: u32,
}

impl Health {
    pub(super) fn marks(&self) -> Arc<[LinkMark]> {
        self.marks.clone()
    }

    /// A session came online: its datagrams are numbered anew.
    pub(super) fn online(&mut self) {
        self.heard = Heard::default();
    }

    /// A ping came back after `rtt`, at `at_ms`.
    pub(super) fn pong(&mut self, rtt_ms: u128, at_ms: u64) {
        let Heard { due, lost, .. } = self.heard;
        (self.heard.due, self.heard.lost) = (0, 0);
        self.push(LinkMark::Pong {
            at_ms,
            rtt_ms: rtt_ms.min(u16::MAX.into()) as u16,
            due,
            lost,
        });
    }

    /// The online link dropped at `at_ms`. What its last interval heard
    /// goes with the session: no round trip came to mark it.
    pub(super) fn dropped(&mut self, at_ms: u64) {
        self.heard = Heard::default();
        self.push(LinkMark::Dropped { at_ms });
    }

    /// The server's datagram `seq` of this session came, authentic and
    /// not seen before. Whether it corrected a mark already made: rare, as
    /// only a datagram late across a ping does.
    pub(super) fn voice(&mut self, seq: u64) -> bool {
        let h = &mut self.heard;
        if seq >= h.top {
            let skipped = seq - h.top;
            let first = h.top.max(seq.saturating_sub(REORDER));
            h.missing.extend((first..seq).map(|s| (s, self.made)));
            h.due = h
                .due
                .saturating_add(u32::try_from(skipped + 1).unwrap_or(u32::MAX));
            h.lost = h
                .lost
                .saturating_add(u32::try_from(skipped).unwrap_or(u32::MAX));
            h.top = seq + 1;
            while h.missing.front().is_some_and(|(s, _)| h.top - s > REORDER) {
                h.missing.pop_front();
            }
            return false;
        }
        let Some(i) = h.missing.iter().position(|(s, _)| *s == seq) else {
            return false;
        };
        let (_, mark) = h.missing.remove(i).expect("found");
        if mark == self.made {
            h.lost -= 1;
            return false;
        }
        let back = (self.made - mark) as usize;
        let mut marks = self.marks.to_vec();
        let i = marks.len().checked_sub(back);
        let Some(LinkMark::Pong { lost, .. }) = i.and_then(|i| marks.get_mut(i)) else {
            return false;
        };
        *lost -= 1;
        self.marks = marks.into();
        true
    }

    fn push(&mut self, mark: LinkMark) {
        let keep = self.marks.len().min(LINK_HISTORY - 1);
        let old = self.marks[self.marks.len() - keep..].iter().copied();
        self.marks = old.chain([mark]).collect();
        self.made += 1;
    }
}
