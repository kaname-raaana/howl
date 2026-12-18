//! A person dragged onto a channel: pressed, then dragging once the
//! pointer passes `theme::DRAG_SLOP`, over a channel that takes them or
//! not, and then dropped or cancelled. A drop lands as `scene::landing`
//! says, so the drag and the menu share one rule.

use howl_client::{ChannelId, Server, UserId};
use nsh_core::geometry::{Point, Points};

use crate::scene::{self, Landing};
use crate::theme;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MoveDrag {
    #[default]
    Idle,
    /// The pointer went down on `who` at `from`; a click so far.
    Pressed { who: UserId, from: Point<Points> },
    /// `who` follows the pointer at `at`; `over` is where a drop lands,
    /// `None` over no channel or one that does not take them.
    Dragging {
        who: UserId,
        at: Point<Points>,
        over: Option<Landing>,
    },
}

impl MoveDrag {
    pub fn press(who: UserId, from: Point<Points>) -> Self {
        MoveDrag::Pressed { who, from }
    }

    /// The pointer moved to `at`, over `under` on `server`.
    pub fn moved(self, at: Point<Points>, under: Option<ChannelId>, server: &Server) -> Self {
        let who = match self {
            MoveDrag::Idle => return self,
            MoveDrag::Pressed { who, from } => {
                let (dx, dy) = (at.x.0 - from.x.0, at.y.0 - from.y.0);
                if dx.hypot(dy) < theme::DRAG_SLOP {
                    return self;
                }
                who
            }
            MoveDrag::Dragging { who, .. } => who,
        };
        let over = under.and_then(|c| scene::landing(server, who, c));
        MoveDrag::Dragging { who, at, over }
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
            MoveDrag::press(fixture::ME, at(0.0, 0.0)).moved(at(0.0, 9.0), Some(ChannelId(2)), &s);
        assert_eq!(drag.release(), Some(Landing::Join(ChannelId(2))));
    }

    #[test]
    fn a_cancelled_drag_drops_nothing() {
        let s = online();
        let bob = member(2, 2).id;
        let mut drag =
            MoveDrag::press(bob, at(0.0, 0.0)).moved(at(0.0, 9.0), Some(ChannelId(1)), &s);
        assert!(drag.release().is_some());
        drag = MoveDrag::Idle;
        assert_eq!(drag.release(), None);
        assert_eq!(drag.dragged(), None);
    }
}
