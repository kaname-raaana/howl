//! The line at the foot of the watched picture: the last minute of the
//! share, live at its right end, with a thumb where the watch plays. A
//! press or a drag on it picks a place, and the watch goes there once the
//! finger lifts.

use std::time::Duration;

use howl_ui::core::{MAX_REACH, Playback, Transport};
use howl_ui::share::scrub;
use howl_ui::strings;
use howl_ui::task::owned;
use howl_ui::theme::{PHONE, colors};
use nsh_core::prelude::*;
use nsh_core::{AccessibilityActionDef, AccessibilityValue, PointerEvents};

use crate::look::ios;
use crate::state::State;

/// How long the line shows a picked place while the watch has not moved.
/// The watch may already play there, and then it reports no move.
const ANSWER: Duration = Duration::from_secs(1);

/// A place the user picked on the line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    /// From 0 at the line's left end to 1, live.
    at: f64,
    /// How far back the watch could go as the finger went down. A phone
    /// drops the oldest seconds every few seconds, and the thumb must not
    /// move from under a finger then.
    reach: u32,
    /// The finger is down.
    held: bool,
}

impl Target {
    /// Under a finger at `at`, no further back than what was kept.
    fn moved_to(self, at: f64) -> Target {
        let at = at.clamp(scrub::fraction(self.reach), 1.0);
        Target { at, ..self }
    }

    fn seconds(self) -> u32 {
        scrub::seconds(self.at, self.reach)
    }
}

/// Where the watch plays, or the place picked on the line until the watch
/// is there.
#[derive(Clone, Copy)]
pub struct Seek {
    state: State,
    target: Signal<Option<Target>>,
    /// The page's, which owns `target`: the wait for the watch's answer
    /// goes with it.
    owner: Owner,
}

impl Seek {
    pub fn new(state: State) -> Self {
        let target = signal(None::<Target>);
        let playback = computed(move || state.live.watch().map(|w| w.playback));
        effect(move || {
            playback.get();
            if target.get_untracked().is_some_and(|t| !t.held) {
                target.set(None);
            }
        });
        Self {
            state,
            target,
            owner: Owner::current(),
        }
    }

    /// A finger is on the line.
    pub fn held(self) -> bool {
        self.target.get_untracked().is_some_and(|t| t.held)
    }

    /// The seconds behind live to show; 0 is live.
    pub fn seconds(self) -> u32 {
        match self.target.get() {
            Some(target) => target.seconds(),
            None => self.playing(),
        }
    }

    fn playing(self) -> u32 {
        match self.state.live.watch().map(|w| w.playback) {
            Some(Playback::Behind { seconds, .. }) => seconds,
            _ => 0,
        }
    }

    fn reach(self) -> u32 {
        self.state.live.watch().map_or(0, |w| w.reach)
    }

    /// Where the thumb is.
    fn at(self) -> f64 {
        let target = self.target.get();
        target.map_or_else(|| scrub::fraction(self.playing()), |t| t.at)
    }

    /// Where the part that is kept begins. `Playback` rounds its seconds
    /// up and `reach` rounds down, so the thumb may be a second before
    /// what is kept: the part then begins at the thumb.
    fn kept(self) -> f64 {
        let reach = self.target.get().map_or_else(|| self.reach(), |t| t.reach);
        scrub::fraction(reach).min(self.at())
    }

    /// Keeps the picked place on the line until the watch answers.
    fn settle(self, target: Target) {
        let target = Target {
            held: false,
            ..target
        };
        self.target.set(Some(target));
        self.owner.run(|| {
            owned(async move {
                timer(ANSWER).await;
                if self.target.get_untracked() == Some(target) {
                    self.target.set(None);
                }
            })
        });
    }
}

/// A finger on the line.
#[derive(Clone, Copy)]
struct Finger {
    /// Where on the line its drag began: the thumb if it went down there.
    from: f64,
    /// It picked a place: a touch of the thumb alone picks none.
    picked: bool,
}

/// The line, `PHONE.hit` high for the finger. `touched` hears a finger go
/// down on it or lose it; `send` takes where the watch goes.
pub fn line(
    seek: Seek,
    touched: impl Fn() + Copy + 'static,
    send: impl Fn(Transport) + Copy + 'static,
) -> View {
    let l = &PHONE;
    let width = stored(0.0_f64);
    let finger = stored(None::<Finger>);
    // The line's ends stay as far from the box's as the corner keys'.
    let inset = f64::from(l.tile_inset);
    let length = move || (width.get() - 2.0 * inset).max(1.0);
    // A tap with a second finger hides the keys under the first, which
    // then lifts unheard.
    if seek.held() {
        seek.target.set(None);
    }
    let down = move |e: &ResponderEvent| {
        // At least to where the watch plays: `reach` rounds down.
        let reach = untracked(|| seek.reach().max(seek.playing()));
        let thumb = untracked(|| seek.at());
        let place = (f64::from(e.location.x.0) - inset) / length();
        // A finger on the thumb moves it from where it is, so a touch at
        // live stays live.
        let on_thumb = (place - thumb).abs() * length() <= f64::from(l.hit) / 2.0;
        let from = if on_thumb { thumb } else { place };
        finger.replace(Some(Finger {
            from,
            picked: !on_thumb,
        }));
        let target = Target {
            at: thumb,
            reach,
            held: true,
        };
        seek.target.set(Some(match on_thumb {
            true => target,
            false => target.moved_to(place),
        }));
        touched();
    };
    let drag = move |e: &ResponderEvent| {
        let (Some(mut f), Some(target)) = (finger.get(), seek.target.get_untracked()) else {
            return;
        };
        let to = target.moved_to(f.from + f64::from(e.gesture.delta.x.0) / length());
        if to != target {
            f.picked = true;
            finger.replace(Some(f));
            seek.target.set(Some(to));
        }
    };
    let up = move |_: &ResponderEvent| {
        let picked = finger.replace(None).is_some_and(|f| f.picked);
        match seek.target.get_untracked() {
            Some(target) if picked => {
                seek.settle(target);
                send(Transport::To(target.seconds()));
            }
            _ => {
                seek.target.set(None);
                touched();
            }
        }
    };
    let lost = move |_: &ResponderEvent| {
        finger.replace(None);
        seek.target.set(None);
        touched();
    };
    let ink = || colors().media_text;
    let rail = move || {
        view()
            .absolute()
            .top(px((l.seek_thumb - l.seek_track) / 2.0))
            .h(px(l.seek_track))
            .rounded_full()
    };
    view()
        .h(px(l.hit))
        .test_id("seek")
        .accessible(true)
        .role(AccessibilityRole::Adjustable)
        .label(strings::PLAYBACK_POSITION)
        .accessibility_value(move || {
            let seconds = seek.seconds();
            let text = match seconds {
                0 => strings::AT_LIVE.get().to_owned(),
                _ => strings::behind_live(seconds),
            };
            Some(AccessibilityValue {
                min: Some(0.0),
                max: Some(MAX_REACH as f32),
                now: Some(MAX_REACH.saturating_sub(seconds) as f32),
                text: Some(text.into()),
                ..Default::default()
            })
        })
        .accessibility_actions(
            ["increment", "decrement"]
                .map(|name| AccessibilityActionDef {
                    name: name.into(),
                    label: None,
                })
                .to_vec(),
        )
        .on_accessibility_action(move |name: &str| match name {
            "increment" => send(Transport::Forward),
            "decrement" => send(Transport::Back),
            _ => {}
        })
        .on_layout(move |frame: &Bounds<Points>| {
            width.replace(f64::from(frame.size.width.0));
        })
        // From the first touch, and kept: iOS then holds back the swipe
        // that leaves the page or fullscreen.
        .claim_touches(TouchClaim::on_start())
        .keep_touches(true)
        .on_responder_grant(down)
        .on_responder_move(drag)
        .on_responder_release(up)
        .on_responder_terminate(lost)
        .children((!ios()).then(|| native(crate::EDGE_SWIPES_KEPT).absolute().inset_0()))
        .child(
            view()
                .absolute()
                .left(px(l.tile_inset))
                .right(px(l.tile_inset))
                .bottom(px(l.tile_inset))
                .h(px(l.seek_thumb))
                .pointer_events(PointerEvents::None)
                .child(
                    rail()
                        .left(px(0.0))
                        .right(px(0.0))
                        .bg(ink)
                        .opacity(l.seek_gone),
                )
                .child(
                    rail()
                        .test_id("seek-kept")
                        .style_with(move |s| s.left(relative(seek.kept() as f32)))
                        .right(px(0.0))
                        .bg(ink)
                        .opacity(l.seek_kept),
                )
                .child(
                    rail()
                        .style_with(move |s| {
                            s.left(relative(seek.kept() as f32))
                                .right(relative(1.0 - seek.at() as f32))
                        })
                        .bg(ink),
                )
                .child(
                    view()
                        .absolute()
                        .top(px(0.0))
                        .w(px(l.seek_thumb))
                        .h(px(l.seek_thumb))
                        .ml(px(-l.seek_thumb / 2.0))
                        .style_with(move |s| s.left(relative(seek.at() as f32)))
                        .rounded_full()
                        .bg(ink)
                        .test_id("seek-thumb"),
                ),
        )
}
