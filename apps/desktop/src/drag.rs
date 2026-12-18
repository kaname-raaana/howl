//! A person dragged from their row in the column or their card on the
//! stage onto a channel in the column. howl-ui's `MoveDrag` decides; this
//! feeds it the pointer and the channel under it, measured when the drag
//! starts. A drop sends the move, and the column then follows the server.
//! Esc cancels. The menu stays the keyboard's and screen readers' way.

use howl_ui::core::{ChannelId, Member, UserId};
use howl_ui::drag::MoveDrag;
use howl_ui::live::{Live, core};
use howl_ui::scene::{self, Landing};
use howl_ui::task::outlive;
use howl_ui::theme::{self, box_shadow, colors, shadows};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;

use crate::look;
use crate::parts::{avatar, blank, face_of, name_line};

/// A channel and where its block is.
type Zone = (ChannelId, Bounds<Points>);

#[derive(Clone, Copy)]
pub struct Mover {
    live: Live,
    drag: Signal<MoveDrag>,
    /// Each channel's block, its row and the people under it, under a
    /// serial number so a block mounted again drops only its own entry.
    blocks: Stored<Vec<(u64, ChannelId, ElementRef)>>,
    serial: Stored<u64>,
    /// Where the blocks were when the drag started, in the root view's
    /// coordinates, as the pointer's; `None` while they are measured.
    zones: Stored<Option<Vec<Zone>>>,
    /// Where the pointer lifted before the measures came: the drop waits
    /// for them, so a quick flick still lands.
    held: Stored<Option<Point<Points>>>,
}

impl Mover {
    pub fn new(live: Live) -> Self {
        Mover {
            live,
            drag: signal(MoveDrag::Idle),
            blocks: stored(Vec::new()),
            serial: stored(0),
            zones: stored(Some(Vec::new())),
            held: stored(None),
        }
    }

    /// Who is being dragged.
    pub fn dragged(self) -> Option<UserId> {
        self.drag.with(|d| d.dragged())
    }

    /// The channel a drop now would land on.
    pub fn target(self) -> Option<ChannelId> {
        self.drag.with(|d| d.target())
    }

    /// Makes `block` the drop zone of `channel` while the calling view
    /// lives.
    pub fn zone(self, channel: ChannelId, block: ElementRef) {
        let n = self.serial.with(|s| {
            *s += 1;
            *s
        });
        self.blocks.with(|all| all.push((n, channel, block)));
        cleanup(move || {
            self.blocks.try_with(|all| all.retain(|(k, ..)| *k != n));
        });
    }

    /// Whether the pointer, pressed on `who` and moved as `r` says, now
    /// drags them: past the slop, and some channel would take them.
    fn ask(self, who: UserId, r: &ClaimRequest) {
        let Some(server) = untracked(|| self.live.server()) else {
            return;
        };
        let g = r.event.gesture;
        let next = MoveDrag::press(who, g.origin).moved(g.position, None, &server);
        if next.dragged().is_some() && scene::can_drag(&server, who) {
            self.drag.set(next);
            r.claim();
        }
    }

    /// The drag took the pointer: the channels are measured, in one task
    /// whose answers come with the next commit.
    fn start(self) {
        self.zones.replace(None);
        self.held.replace(None);
        let blocks = self.blocks.get();
        outlive(async move {
            let pending: Vec<_> = (blocks.iter())
                .map(|(_, channel, block)| (*channel, block.measure()))
                .collect();
            let mut zones = Vec::with_capacity(pending.len());
            for (channel, m) in pending {
                if let Some(m) = m.await {
                    let origin = m.page;
                    zones.push((
                        channel,
                        Bounds {
                            origin,
                            size: m.frame.size,
                        },
                    ));
                }
            }
            self.zones.replace(Some(zones));
            if let Some(at) = self.held.replace(None) {
                self.drop_at(at);
            } else if let Some(at) = self.drag.get_untracked().pointer() {
                self.move_to(at);
            }
        });
    }

    fn move_to(self, at: Point<Points>) {
        let drag = self.drag.get_untracked();
        if drag == MoveDrag::Idle {
            return;
        }
        let Some(server) = untracked(|| self.live.server()) else {
            return self.cancel();
        };
        let under = self.zones.with(|zones| {
            (zones.iter().flatten())
                .find(|(_, b)| b.contains(&at))
                .map(|(c, _)| *c)
        });
        let next = drag.moved(at, under, &server);
        if next != drag {
            self.drag.set(next);
        }
    }

    fn drop_at(self, at: Point<Points>) {
        if self.zones.with(|z| z.is_none()) {
            self.held.replace(Some(at));
            return;
        }
        self.move_to(at);
        let landing = self.drag.get_untracked().release();
        self.cancel();
        let Some(server) = untracked(|| self.live.server()) else {
            return;
        };
        match landing {
            Some(Landing::Join(channel)) => {
                core(|c| c.join(&server, channel));
            }
            Some(Landing::Move(user, channel)) => {
                core(|c| c.move_user(server.key, user, channel));
            }
            None => {}
        }
    }

    fn cancel(self) {
        if self.drag.get_untracked() != MoveDrag::Idle {
            self.drag.set(MoveDrag::Idle);
        }
    }
}

/// Makes `v`, the row or card of `who`, drag them; it dims while they
/// are dragged.
pub fn draggable<V: Interactive + Styled>(
    v: V,
    mover: Mover,
    who: impl Fn() -> UserId + Copy + 'static,
) -> V {
    v.claim_touches(TouchClaim::on_move().ask(move |r: &ClaimRequest| mover.ask(untracked(who), r)))
        .keep_touches(true)
        .on_responder_grant(move |_: &ResponderEvent| mover.start())
        .on_responder_move(move |e: &ResponderEvent| mover.move_to(e.page))
        .on_responder_release(move |e: &ResponderEvent| mover.drop_at(e.page))
        .on_responder_reject(move |_: &ResponderEvent| mover.cancel())
        .on_responder_terminate(move |_: &ResponderEvent| mover.cancel())
        .opacity(move || theme::dimmed(mover.dragged() == Some(who())))
}

/// While a drag runs: the dragged person's avatar and name on a chip
/// beside the pointer, and Esc, which cancels it.
pub fn chip(mover: Mover) -> impl IntoElement {
    let dragging = computed(move || mover.dragged().is_some());
    effect(move || {
        if !dragging.get() {
            return;
        }
        let keys = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        on_key_with("escape", keys, move |_| mover.cancel());
    });
    let x = animated_value(0.0);
    let y = animated_value(0.0);
    effect(move || {
        if let Some(at) = mover.drag.with(|d| d.pointer()) {
            x.set(at.x.0);
            y.set(at.y.0);
        }
    });
    let person = move || -> Option<Member> {
        let who = mover.dragged()?;
        mover.live.room()?.members.into_iter().find(|m| m.id == who)
    };
    when(
        move || dragging.get(),
        move || {
            overlay()
                .pointer_events(PointerEvents::None)
                .focusable(false)
                .left(Points::ZERO)
                .top(Points::ZERO)
                .bind_translate_x(&x)
                .bind_translate_y(&y)
                .child(
                    view()
                        .ml(px(theme::SPACE_4))
                        .mt(px(theme::SPACE_4))
                        .h(px(theme::ROW_MEMBER))
                        .px(px(theme::SPACE_4))
                        .flex_row()
                        .items_center()
                        .gap(px(theme::SPACE_4))
                        .rounded(px(look::radius_row()))
                        .bg(move || colors().surface_popover)
                        .border(px(theme::SPACE_HAIRLINE))
                        .border_color(move || colors().line_border)
                        .style_with(move |s| s.shadow(box_shadow(shadows().shadow_e2)))
                        .accessibility_elements_hidden(true)
                        .test_id("drag-chip")
                        .child(avatar(
                            move || person().map_or_else(blank, |m| face_of(&m)),
                            theme::AVATAR_MEMBER,
                            || false,
                        ))
                        .child(name_line(
                            move || person().map(|m| m.name).unwrap_or_default(),
                            move || person().and_then(|m| m.suffix),
                            false,
                            theme::FONT_BODY,
                            move || colors().text_primary,
                            || FontWeight(theme::FONT_BODY.weight),
                        )),
                )
        },
    )
}
