//! 试音: the user's own voice, as it would go out, on its way to the
//! output.

use crate::FRAME;
use crate::gate::PRE_ROLL;

/// The lead, a frame, a frame more for two clocks that drift apart, and
/// the voice gate's pre-roll, which comes at once with the frame that
/// opens the gate.
const ROOM: usize = (3 + PRE_ROLL) * FRAME;

/// Decoded frames of the user's own voice, which the output plays as they
/// come. A frame comes whole once 20 ms of input are in, but the output
/// takes a period at a time, so it plays behind by `FRAME - gcd(period,
/// FRAME)` samples of silence: with input and output periods alike, the
/// least lead with which no period runs dry. Wherever 20 ms of input end
/// within a period, the samples read past the last frame come to at most
/// that.
pub(crate) struct Loopback {
    ring: [f32; ROOM],
    /// The oldest sample's place in `ring`.
    start: usize,
    len: usize,
    /// Silence still to play before the ring.
    lead: usize,
    /// It has its lead. Off at first and after it ran dry.
    primed: bool,
}

impl Loopback {
    pub(crate) fn new() -> Self {
        Self {
            ring: [0.0; ROOM],
            start: 0,
            len: 0,
            lead: 0,
            primed: false,
        }
    }

    pub(crate) fn clear(&mut self) {
        (self.start, self.len, self.lead, self.primed) = (0, 0, 0, false);
    }

    /// Past `ROOM`, the oldest samples go, so drift never grows the delay.
    pub(crate) fn push(&mut self, frame: &[f32; FRAME]) {
        let over = (self.len + FRAME).saturating_sub(ROOM);
        self.start = (self.start + over) % ROOM;
        self.len -= over;
        for (i, &sample) in frame.iter().enumerate() {
            self.ring[(self.start + self.len + i) % ROOM] = sample;
        }
        self.len += FRAME;
    }

    /// Call before each output period of `period` samples.
    pub(crate) fn begin(&mut self, period: usize) {
        if !self.primed && self.len > 0 {
            self.primed = true;
            self.lead = FRAME - gcd(period, FRAME);
        }
    }

    pub(crate) fn next(&mut self) -> f32 {
        if !self.primed {
            return 0.0;
        }
        if let Some(left) = self.lead.checked_sub(1) {
            self.lead = left;
            return 0.0;
        }
        if self.len == 0 {
            self.primed = false;
            return 0.0;
        }
        let sample = self.ring[self.start];
        self.start = (self.start + 1) % ROOM;
        self.len -= 1;
        sample
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Input and output periods alike, of each length a device gives: once
    /// the sound starts, every sample plays in order, none dropped and no
    /// silence between.
    #[test]
    fn every_sample_plays_in_order_whatever_the_period() {
        for period in [64, 96, 192, 240, 256, 441, 480, 512, 960, 1024, 1920] {
            for phase in [0, 1, 300, 959] {
                let mut lb = Loopback::new();
                let mut filled = phase;
                let mut started = false;
                let mut next = 1.0;
                let mut heard = 1.0;
                for _ in 0..500 {
                    filled += period;
                    while filled >= FRAME {
                        filled -= FRAME;
                        let frame: [f32; FRAME] = std::array::from_fn(|i| next + i as f32);
                        next += FRAME as f32;
                        lb.push(&frame);
                    }
                    lb.begin(period);
                    for _ in 0..period {
                        let s = lb.next();
                        started |= s != 0.0;
                        if started {
                            assert_eq!(s, heard, "period {period}, phase {phase}");
                            heard += 1.0;
                        }
                    }
                }
                assert!(started, "period {period}");
                assert!(lb.len <= 2 * FRAME, "period {period}: {} queued", lb.len);
            }
        }
    }

    /// A full ring drops its oldest samples, and one that ran dry plays
    /// its lead again before the next frame.
    #[test]
    fn drift_drops_the_oldest_and_a_dry_ring_leads_again() {
        let mut lb = Loopback::new();
        for n in 0..=ROOM / FRAME {
            lb.push(&[n as f32 + 1.0; FRAME]);
        }
        lb.begin(FRAME);
        assert_eq!(lb.next(), 2.0, "the first frame went");
        for _ in 1..ROOM {
            lb.next();
        }
        assert_eq!(lb.next(), 0.0, "dry");
        lb.push(&[9.0; FRAME]);
        lb.begin(480);
        let lead = (0..480).take_while(|_| lb.next() == 0.0).count();
        assert_eq!(lead, 480);
    }
}
