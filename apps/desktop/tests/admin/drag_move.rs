//! A person dragged onto another channel in the column moves there: an
//! admin drags anyone from their row or their card, and anyone drags
//! themselves, which joins that channel. The chip follows the pointer
//! while the drag runs; Esc cancels it.

use nsh_core::geometry::{point, px};
use nsh_testing::{DragOptions, Headless};

use crate::support::drive::{named, start, until};
use crate::support::{Peer, members_only_server, members_only_server_with};

/// Whether `who`'s row in the tree hangs under `channel`, before the
/// channel after it, if any.
fn under(app: &Headless, who: &str, channel: &str, next: Option<&str>) -> bool {
    let y = |s: &str| {
        let at = format!("id:tree >> role:button[{s}]");
        let row = app.screen().layout(&at).ok().flatten();
        row.map(|l| l.bounds.origin.y.0)
    };
    let next = next.map_or(Some(f32::MAX), y);
    match (y(who), y(channel), next) {
        (Some(w), Some(c), Some(n)) => c < w && w < n,
        _ => false,
    }
}

/// How far from the middle of `from` the middle of `to` is.
fn between(app: &Headless, from: &str, to: &str) -> nsh_core::geometry::Point<nsh_core::Points> {
    let mid = |s: &str| {
        let b = app.screen().layout(s).unwrap().expect(s).bounds;
        (
            b.origin.x.0 + b.size.width.0 / 2.0,
            b.origin.y.0 + b.size.height.0 / 2.0,
        )
    };
    let ((fx, fy), (tx, ty)) = (mid(from), mid(to));
    point(px(tx - fx), px(ty - fy))
}

const BOB: &str = "id:tree >> role:button[Bob]";

fn channel(name: &str) -> String {
    format!("id:tree >> role:button[{name}]")
}

#[test]
fn an_admin_drags_someone_onto_another_channel() {
    let (addr, key, admin) = members_only_server();
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(admin),
    ));
    until(&mut app, "the admin online", |a| {
        named(a, "林舟（你），管理员").is_some()
    });
    let _bob = Peer::join_with_invite(
        &dirs.path().join("bob"),
        addr,
        key,
        "Bob",
        0,
        false,
        crate::support::drive::copy_invite(&mut app),
    );
    until(&mut app, "Bob in 大厅", |a| {
        under(a, "Bob", "大厅", Some("游戏开黑"))
    });

    // Held over 游戏开黑, the chip shows Bob; Esc cancels and he stays.
    let by = between(&app, BOB, &channel("游戏开黑"));
    app.drag_and_hold(BOB, by, DragOptions::default()).unwrap();
    assert_eq!(app.screen().count("id:drag-chip").unwrap(), 1, "the chip");
    app.press_key("escape").unwrap();
    assert_eq!(app.screen().count("id:drag-chip").unwrap(), 0, "no chip");
    app.drop_held().unwrap();
    assert!(under(&app, "Bob", "大厅", Some("游戏开黑")), "Bob stays");

    // Dropped on 游戏开黑, he moves there.
    let by = between(&app, BOB, &channel("游戏开黑"));
    app.drag(BOB, by, DragOptions::default()).unwrap();
    until(&mut app, "Bob in 游戏开黑", |a| {
        under(a, "Bob", "游戏开黑", Some("自习室"))
    });
    assert_eq!(app.screen().count("id:drag-chip").unwrap(), 0);

    // His card on the stage of 游戏开黑 drags him on to 闲聊.
    app.press(&channel("游戏开黑")).unwrap();
    let card = "id:stage >> role:button[Bob]";
    app.wait_for_within(card, crate::support::drive::WAIT)
        .unwrap();
    let by = between(&app, card, &channel("闲聊"));
    app.drag(card, by, DragOptions::default()).unwrap();
    until(&mut app, "Bob in 闲聊", |a| under(a, "Bob", "闲聊", None));
}

#[test]
fn a_member_drags_only_themselves() {
    let (addr, key, admin, mut invites) = members_only_server_with(1);
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        invites.pop(),
    ));
    let me = "id:tree >> label:林舟（你）";
    app.wait_for_within(me, crate::support::drive::WAIT)
        .unwrap();
    let _bob = Peer::join_with_invite(
        &dirs.path().join("bob"),
        addr,
        key,
        "Bob",
        0,
        false,
        Some(admin),
    );
    until(&mut app, "Bob in 大厅", |a| {
        under(a, "Bob，管理员", "大厅", Some("游戏开黑"))
    });

    // Bob does not move: the drag never starts.
    let bob = "id:tree >> role:button[Bob，管理员]";
    let by = between(&app, bob, &channel("游戏开黑"));
    app.drag_and_hold(bob, by, DragOptions::default()).unwrap();
    assert_eq!(app.screen().count("id:drag-chip").unwrap(), 0, "no chip");
    app.drop_held().unwrap();

    // This user drags themselves onto 自习室: they join it. The server
    // answers in order, so Bob would have moved before.
    let by = between(&app, me, &channel("自习室"));
    app.drag(me, by, DragOptions::default()).unwrap();
    until(&mut app, "this user in 自习室", |a| {
        let y = |s: &str| {
            a.screen()
                .layout(s)
                .ok()
                .flatten()
                .map(|l| l.bounds.origin.y.0)
        };
        y(&channel("自习室"))
            .zip(y(me))
            .zip(y(&channel("闲聊")))
            .is_some_and(|((c, m), n)| c < m && m < n)
    });
    assert!(
        under(&app, "Bob，管理员", "大厅", Some("游戏开黑")),
        "Bob stays"
    );
}
