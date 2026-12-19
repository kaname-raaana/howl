//! Call cues share the D major pentatonic scale. Different rhythms
//! distinguish actions that share the same pitch direction.

use std::f32::consts::TAU;
use std::time::Duration;

use crate::SAMPLE_RATE;

/// The UI selects the cue. The mixer adds it only to local playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Join,
    Leave,
    Drop,
    Mute,
    Unmute,
    Deafen,
    Undeafen,
}

const D4: f32 = 293.66;
const F_SHARP4: f32 = 369.99;
const A4: f32 = 440.0;
const B4: f32 = 493.88;
const D5: f32 = 587.33;
const E5: f32 = 659.26;

const SAMPLES_PER_MS: usize = SAMPLE_RATE as usize / 1000;
const BEND_MS: f32 = 14.0;

/// Start and length in milliseconds, pitch in Hz and gain.
struct Note(usize, usize, f32, f32);

impl Cue {
    pub const ALL: [Cue; 7] = [
        Cue::Join,
        Cue::Leave,
        Cue::Drop,
        Cue::Mute,
        Cue::Unmute,
        Cue::Deafen,
        Cue::Undeafen,
    ];

    fn notes(self) -> &'static [Note] {
        match self {
            // Overlap the notes so the open fifth rings on both transitions.
            Cue::Join => &[Note(0, 156, A4, 0.067), Note(78, 176, E5, 0.064)],
            Cue::Leave => &[Note(0, 144, E5, 0.068), Note(88, 136, A4, 0.067)],
            // The gap before the low note separates a lost link from a normal exit.
            Cue::Drop => &[
                Note(0, 70, D5, 0.080),
                Note(62, 72, B4, 0.076),
                Note(158, 136, F_SHARP4, 0.082),
            ],
            Cue::Mute => &[Note(0, 82, A4, 0.074)],
            Cue::Unmute => &[Note(0, 96, E5, 0.071)],
            Cue::Deafen => &[Note(0, 68, F_SHARP4, 0.073), Note(46, 104, D4, 0.079)],
            Cue::Undeafen => &[Note(0, 72, D4, 0.075), Note(46, 126, F_SHARP4, 0.074)],
        }
    }

    fn end_ms(self) -> usize {
        self.notes()
            .iter()
            .map(|Note(start, len, ..)| start + len)
            .max()
            .unwrap_or(0)
    }

    pub fn samples(self) -> usize {
        self.end_ms() * SAMPLES_PER_MS
    }

    pub fn duration(self) -> Duration {
        Duration::from_millis(self.end_ms() as u64)
    }

    /// Sample `n` at `SAMPLE_RATE`, or zero past the end.
    pub fn sample(self, n: usize) -> f32 {
        let mut sum = 0.0;
        for &Note(start, length, hz, gain) in self.notes() {
            let at = start * SAMPLES_PER_MS;
            if !(at..at + length * SAMPLES_PER_MS).contains(&n) {
                continue;
            }
            let age = (n - at) as f32 / SAMPLES_PER_MS as f32;
            // A smooth attack and a squared decay meet silence with zero slope.
            let rise = (age / 4.0).min(1.0);
            let ring = (1.0 - age / length as f32).powi(2);
            let envelope = rise * rise * (3.0 - 2.0 * rise) * ring;

            sum += gain * envelope * self.strike(hz, age, ring);
        }
        sum
    }

    fn strike(self, hz: f32, ms: f32, ring: f32) -> f32 {
        let phase = TAU * hz * ms / 1000.0;
        // Integrate the decaying pitch offset so the note settles without a phase jump.
        let bend = |offset_hz: f32| {
            let offset = offset_hz * BEND_MS * (1.0 - (-ms / BEND_MS).exp());
            phase + TAU * offset / 1000.0
        };
        let contact = (1.0 - ms / 30.0).max(0.0).powi(2);
        match self {
            Cue::Join | Cue::Leave => {
                // Start slightly sharp. The lower octave gives the chime a softer body.
                let phase = bend(hz * 0.02);
                phase.sin()
                    + 0.30 * (0.5 * phase).sin()
                    + 0.15 * (1.5 * phase).sin()
                    + 0.23 * ring * (2.01 * phase).sin()
                    + 0.20 * contact * (4.07 * phase).sin()
            }
            Cue::Mute | Cue::Unmute => {
                let from = if self == Cue::Mute { D5 } else { B4 };
                let phase = bend(from - hz);
                phase.sin()
                    + 0.26 * ring * (2.76 * phase).sin()
                    + 0.13 * contact * (4.9 * phase).sin()
            }
            Cue::Deafen | Cue::Undeafen | Cue::Drop => {
                // A strong octave carries the low notes on small speakers.
                phase.sin()
                    + 0.50 * ring * (2.0 * phase).sin()
                    + 0.18 * contact * (3.04 * phase).sin()
            }
        }
    }
}
