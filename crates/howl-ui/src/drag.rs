//! A person dragged onto a channel: pressed, then dragging once the
//! pointer passes `theme::DRAG_SLOP`, over a channel that takes them or
//! not, and then dropped or cancelled. A drop lands as `scene::landing`
//! says, so the drag and the menu share one rule.

use howl_client::{ChannelId, Server, UserId};
use nsh_core::geometry::{Point, Points};

use crate::scene::{self, Landing};
use crate::theme;

/// How far the pointer goes from where it went down before a channel
/// takes the drop: half a person's row, so a click that slips over the
/// edge of the row into the next channel moves no one.
const REACH: f32 = theme::ROW_MEMBER / 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MoveDrag {
    #[default]
    Idle,
    /// The pointer went down on `who` at `from`; a click so far.
    Pressed { who: UserId, from: Point<Points> },
    /// `who`, in channel `home` when the drag started, follows the
    /// pointer from `from` to `at`; `over` is where a drop lands, `None`
    /// over no channel or one that does not take them.
    Dragging {
        who: UserId,
        home: ChannelId,
        from: Point<Points>,
        at: Point<Points>,
        over: Option<Landing>,
    },
}

/// The channel `who` is in.
fn channel_of(server: &Server, who: UserId) -> Option<ChannelId> {
    let room = server.room.as_ref()?;
    room.members.iter().find(|m| m.id == who).map(|m| m.channel)
}

fn distance(a: Point<Points>, b: Point<Points>) -> f32 {
    (b.x.0 - a.x.0).hypot(b.y.0 - a.y.0)
}

impl MoveDrag {
    pub fn press(who: UserId, from: Point<Points>) -> Self {
        MoveDrag::Pressed { who, from }
    }

    /// The pointer moved to `at`, over `under` on `server`. A press turns
    /// into a drag past the slop, when `scene::can_drag` allows it.
    pub fn moved(self, at: Point<Points>, under: Option<ChannelId>, server: &Server) -> Self {
        let (who, home, from) = match self {
            MoveDrag::Idle => return self,
            MoveDrag::Pressed { who, from } => {
                let home = channel_of(server, who);
                match home {
                    Some(home)
                        if distance(from, at) >= theme::DRAG_SLOP
                            && scene::can_drag(server, who) =>
                    {
                        (who, home, from)
                    }
                    _ => return self,
                }
            }
            MoveDrag::Dragging {
                who, home, from, ..
            } => (who, home, from),
        };
        let over = (under.filter(|_| distance(from, at) >= REACH))
            .and_then(|c| scene::landing(server, who, c));
        MoveDrag::Dragging {
            who,
            home,
            from,
            at,
            over,
        }
    }

    /// `server` changed: a drag ends once the dragged person is no longer
    /// in the channel they were dragged from, or may not be dragged.
    pub fn checked(self, server: &Server) -> Self {
        match self {
            MoveDrag::Dragging { who, home, .. }
                if channel_of(server, who) != Some(home) || !scene::can_drag(server, who) =>
            {
                MoveDrag::Idle
            }
            _ => self,
        }
    }

    /// The pointer lifted: where the person lands, if anywhere.
    pub fn release(self) -> Option<Landing> {
        match self {
            MoveDrag::Dragging { over, .. } => over,
            _ => None,
        }
    }

    /// Who is being dragged, once the drag started.
    pub fn dragged(self) -> Option<UserId> {
        match self {
            MoveDrag::Dragging { who, .. } => Some(who),
            _ => None,
        }
    }

    /// Where the pointer is while dragging.
    pub fn pointer(self) -> Option<Point<Points>> {
        match self {
            MoveDrag::Dragging { at, .. } => Some(at),
            _ => None,
        }
    }

    /// The channel a drop now would land on.
    pub fn target(self) -> Option<ChannelId> {
        match self {
            MoveDrag::Dragging { over, .. } => over.map(Landing::channel),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use howl_client::{ServerKey, Status};
    use nsh_core::geometry::{point, px};

    use super::*;
    use crate::fixture::{self, member};

    fn at(x: f32, y: f32) -> Point<Points> {
        point(px(x), px(y))
    }

    /// An admin 林舟 (this user) in 大厅 and Bob in 游戏.
    fn online() -> Server {
        let mut me = member(1, 1);
        me.admin = true;
        let room = fixture::room(vec![me, member(2, 2)]);
        fixture::server(ServerKey([0; 32]), Status::Online, Some(room))
    }

    #[test]
    fn a_short_move_stays_a_click() {
        let s = online();
        let bob = member(2, 2).id;
        let pressed = MoveDrag::press(bob, at(10.0, 10.0));
        let nudged = pressed.moved(at(12.0, 11.0), Some(ChannelId(1)), &s);
        assert_eq!(nudged, pressed);
        assert_eq!(nudged.release(), None);
        assert_eq!(
            MoveDrag::Idle.moved(at(90.0, 90.0), None, &s),
            MoveDrag::Idle
        );
    }

    #[test]
    fn a_drag_lands_on_the_channel_under_it() {
        let s = online();
        let bob = member(2, 2).id;
        let drag = MoveDrag::press(bob, at(10.0, 10.0)).moved(at(10.0, 15.0), None, &s);
        assert_eq!(drag.dragged(), Some(bob));
        assert_eq!(drag.target(), None, "over no channel");
        let own = drag.moved(at(10.0, 40.0), Some(ChannelId(2)), &s);
        assert_eq!(own.target(), None, "Bob's own channel takes nothing");
        assert_eq!(own.release(), None);
        let over = own.moved(at(10.0, 80.0), Some(ChannelId(1)), &s);
        assert_eq!(over.target(), Some(ChannelId(1)));
        assert_eq!(over.pointer(), Some(at(10.0, 80.0)));
        assert_eq!(over.release(), Some(Landing::Move(bob, ChannelId(1))));
    }

    #[test]
    fn dragging_oneself_joins() {
        let s = online();
        let drag =
            MoveDrag::press(fixture::ME, at(0.0, 0.0)).moved(at(0.0, 20.0), Some(ChannelId(2)), &s);
        assert_eq!(drag.release(), Some(Landing::Join(ChannelId(2))));
    }

    #[test]
    fn a_cancelled_drag_drops_nothing() {
        let s = online();
        let bob = member(2, 2).id;
        let mut drag =
            MoveDrag::press(bob, at(0.0, 0.0)).moved(at(0.0, 20.0), Some(ChannelId(1)), &s);
        assert!(drag.release().is_some());
        drag = MoveDrag::Idle;
        assert_eq!(drag.release(), None);
        assert_eq!(drag.dragged(), None);
    }

    /// A slip just past the slop over the next channel lands nowhere;
    /// half a row on, it does.
    #[test]
    fn a_slip_lands_nowhere() {
        let s = online();
        let bob = member(2, 2).id;
        let slip = MoveDrag::press(bob, at(0.0, 0.0)).moved(at(0.0, 6.0), Some(ChannelId(1)), &s);
        assert_eq!(slip.dragged(), Some(bob));
        assert_eq!(slip.release(), None);
        let on = slip.moved(at(0.0, theme::ROW_MEMBER / 2.0), Some(ChannelId(1)), &s);
        assert_eq!(on.release(), Some(Landing::Move(bob, ChannelId(1))));
    }

    /// Someone this user may not move stays a press however far the
    /// pointer goes.
    #[test]
    fn only_who_may_be_moved_is_dragged() {
        let room = fixture::room(vec![member(1, 1), member(2, 2)]);
        let s = fixture::server(ServerKey([0; 32]), Status::Online, Some(room));
        let bob = member(2, 2).id;
        let pressed = MoveDrag::press(bob, at(0.0, 0.0));
        assert_eq!(
            pressed.moved(at(0.0, 90.0), Some(ChannelId(1)), &s),
            pressed
        );
    }

    /// The drag ends once the dragged person changes channel or leaves,
    /// or the server goes offline; other changes keep it.
    #[test]
    fn a_drag_ends_with_its_person() {
        let s = online();
        let bob = member(2, 2).id;
        let drag = MoveDrag::press(bob, at(0.0, 0.0)).moved(at(0.0, 40.0), Some(ChannelId(1)), &s);
        assert_eq!(drag.checked(&s), drag);

        let mut me = member(1, 1);
        me.admin = true;
        let moved = fixture::room(vec![me.clone(), member(2, 3)]);
        let moved = fixture::server(ServerKey([0; 32]), Status::Online, Some(moved));
        assert_eq!(drag.checked(&moved), MoveDrag::Idle, "Bob changed channel");

        let gone = fixture::room(vec![me]);
        let gone = fixture::server(ServerKey([0; 32]), Status::Online, Some(gone));
        assert_eq!(drag.checked(&gone), MoveDrag::Idle, "Bob left");

        let off = fixture::server(ServerKey([0; 32]), Status::Off, s.room.clone());
        assert_eq!(drag.checked(&off), MoveDrag::Idle, "offline");
    }
}
