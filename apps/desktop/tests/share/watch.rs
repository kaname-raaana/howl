//! Watching from the window: a small tile on the stage names a share in
//! this user's channel, and its 观看 or the 直播 badge shows the share in
//! the large tile above the people, until 停止观看, the share's end or a
//! move to another channel.

use std::time::{Duration, Instant};

use crate::support::drive::{named, open_chat, place, start, until};
use crate::support::video::{FakeVideo, config};
use crate::support::{Peer, server};
use howl_client::{Action, Game, ShareSource};

fn count(app: &nsh_testing::Headless, id: &str) -> usize {
    app.screen().count(&format!("id:{id}")).unwrap()
}

/// A small tile names the share until it is watched. The large tile
/// shows it above the people. A share that ends brings the tiles down and
/// says whose ended, for 3 s, and its next share is not watched until
/// asked. 停止观看 takes the large tile down; a move to another channel
/// ends a watch. Drives `flows::WATCH`.
#[test]
fn a_badge_watches_until_stopped_ended_or_the_channel_changes() {
    crate::support::drives(&[howl_ui::flows::WATCH]);
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let source = ShareSource::Window(7);
    let peer = Peer::sharing(
        &dirs.path().join("xu"),
        addr,
        key,
        "老许",
        0,
        FakeVideo::default(),
        source.clone(),
    );
    let video = FakeVideo::default();
    let mut app = start(config(dirs.path(), addr, key, &video));
    until(&mut app, "老许's badge and tile", |a| {
        named(a, "观看老许的窗口").is_some() && count(a, "live-note") == 1
    });

    app.press("id:live-note >> role:button[观看老许的窗口]")
        .unwrap();
    until(&mut app, "the share live", |a| {
        named(a, "老许的窗口").is_some() && video.decoded() > 0
    });
    assert!(named(&app, "停止观看").is_some());
    assert!(named(&app, "老许的音量").is_none(), "the tile's key alone");
    assert_eq!(
        count(&app, "live-note"),
        0,
        "no small tile for the watched share"
    );
    assert_eq!(count(&app, "people"), 1, "the people stay");
    let (_, tile_y, _, tile_h) = place(&app, "id:share-view");
    let (_, people_y, _, _) = place(&app, "id:people");
    assert!(tile_y + tile_h <= people_y, "the share above the people");

    peer.client.act(Action::StopShare(key));
    until(&mut app, "the stage down", |a| {
        count(a, "share-view") == 0
            && count(a, "live-note") == 0
            && named(a, "老许 已停止共享").is_some()
    });
    let shown = Instant::now();
    until(&mut app, "the notice gone", |a| {
        named(a, "老许 已停止共享").is_none()
    });
    assert!(shown.elapsed() >= Duration::from_millis(2_500), "for 3 s");
    peer.client.act(Action::Share {
        server: key,
        channel: peer.channel,
        source,
    });
    until(&mut app, "老许's badge again", |a| {
        named(a, "观看老许的窗口").is_some()
    });
    assert_eq!(count(&app, "share-view"), 0, "not watched until asked");

    let before = video.decoded();
    app.press("id:tree >> role:button[观看老许的窗口]").unwrap();
    until(&mut app, "new frames", |a| {
        named(a, "老许的窗口").is_some() && video.decoded() > before
    });
    app.press("id:stop-watching").unwrap();
    until(&mut app, "the stage down", |a| {
        count(a, "share-view") == 0 && count(a, "live-note") == 1
    });

    app.press("id:tree >> role:button[观看老许的窗口]").unwrap();
    until(&mut app, "the share", |a| count(a, "share-view") == 1);
    app.press("role:button[游戏开黑]").unwrap();
    until(&mut app, "the watch ended", |a| count(a, "share-view") == 0);
}

/// In the window as it first opens, the watched share is as high as 16:9
/// of its width asks, with the chat closed and open, and the first row of
/// people still shows under it. A window only wider makes it no higher
/// than leaves that row whole.
#[test]
fn a_watched_share_is_as_high_as_its_width_asks() {
    use howl_ui::theme;
    use nsh_core::prelude::*;
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let _xu = Peer::sharing(
        &dirs.path().join("xu"),
        addr,
        key,
        "老许",
        0,
        FakeVideo::default(),
        ShareSource::Window(7),
    );
    let mut app = start(config(dirs.path(), addr, key, &FakeVideo::default()));
    until(&mut app, "老许's tile", |a| count(a, "live-note") == 1);
    app.press("id:live-note >> role:button[观看老许的窗口]")
        .unwrap();
    until(&mut app, "the share", |a| count(a, "share-view") == 1);
    app.settle();
    let (_, _, w, h) = place(&app, "id:share-view");
    assert_eq!((w, h), (928.0, 522.0), "the chat closed");
    let row = |app: &nsh_testing::Headless| {
        let (_, y, _, h) = place(app, "id:people-viewport");
        let (_, bar, _, _) = place(app, "id:call");
        assert!(h >= theme::MEMBER_CARD_MIN_HEIGHT, "a row of people in {h}");
        assert!(y + h <= bar);
    };
    row(&app);
    open_chat(&mut app);
    app.settle();
    let (_, _, w, h) = place(&app, "id:share-view");
    assert_eq!((w, h), (608.0, 342.0), "the chat open");
    row(&app);
    app.set_viewport(size(px(1800.0), px(800.0))).unwrap();
    app.settle();
    let (_, _, w, h) = place(&app, "id:share-view");
    assert!(h < w * 9.0 / 16.0, "{w} × {h} gives way to the people");
    let (_, _, _, people) = place(&app, "id:people-viewport");
    assert_eq!(people, theme::MEMBER_CARD_MIN_HEIGHT);
}

/// At the smallest window, with the chat open, a watch and the other
/// shares' tiles leave the people's first row above the call bar, and the
/// field and a strip of the chat in view: they give way, never those.
#[test]
fn a_watch_with_other_shares_leaves_the_people_and_the_field_in_a_small_window() {
    use howl_ui::theme;
    use nsh_core::prelude::*;
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let peers: Vec<Peer> = ["甲", "乙", "丙"]
        .iter()
        .map(|name| {
            let dir = dirs.path().join(name);
            let video = FakeVideo::default();
            Peer::sharing(&dir, addr, key, name, 0, video, ShareSource::Window(7))
        })
        .collect();
    let video = FakeVideo::default();
    let mut app = start(config(dirs.path(), addr, key, &video));
    until(&mut app, "three tiles", |a| count(a, "live-note") == 3);
    app.press("id:live-note >> role:button[观看甲的窗口]")
        .unwrap();
    until(&mut app, "the share", |a| named(a, "甲的窗口").is_some());
    open_chat(&mut app);
    let width = theme::SIDEBAR_WIDTH + theme::STAGE_MIN + theme::CHAT_WIDTH + theme::CARD_INSET;
    let height = theme::WINDOW_MIN_HEIGHT;
    app.set_viewport(size(px(width), px(height))).unwrap();
    app.settle();
    let (_, y, _, h) = place(&app, "id:message");
    assert!(h > 0.0 && y + h <= height, "the field at {y} + {h}");
    let (_, _, _, chat) = place(&app, "id:chat");
    assert!(chat > 0.0, "the chat shows {chat}");
    let (_, card_y, _, card_h) = place(&app, "id:member-card >> nth=0");
    let (_, bar_y, _, _) = place(&app, "id:call");
    let (_, top, _, room) = place(&app, "id:people-viewport");
    let (_, share_y, _, share_h) = place(&app, "id:share-view");
    let (_, first, _, _) = place(&app, "id:live-note >> nth=0");
    let (_, second, _, row) = place(&app, "id:live-note >> nth=1");
    assert!(share_y + share_h <= first && second + row <= top);
    assert_eq!(card_y, top);
    assert!(card_h >= theme::MEMBER_CARD_MIN_HEIGHT);
    assert!(
        card_y + card_h <= bar_y,
        "a card at {card_y} + {card_h}, the bar at {bar_y}"
    );
    app.scroll("id:people-viewport", px(height)).unwrap();
    let (_, last_y, _, last_h) = place(&app, "id:member-card >> nth=3");
    assert_eq!(last_y + last_h, top + room);
    app.set_viewport(size(px(1440.), px(940.))).unwrap();
    app.settle();
    let (_, top, _, room) = place(&app, "id:people-viewport");
    let (_, first, _, _) = place(&app, "id:member-card >> nth=0");
    let (_, last, _, height) = place(&app, "id:member-card >> nth=3");
    assert_eq!(first, top);
    assert_eq!(last + height, top + room);
    drop(peers);
}

/// Before it is watched, a share's tile shows its picture at the left in
/// 16:9 of the tile's height, whatever the share's shape, then the sharer
/// with the game under the name, and 观看. A device that gives no picture
/// leaves its place to the name. One read says the share and the game.
/// Drives `flows::SHARE_PICTURE`.
#[test]
fn a_share_shows_its_picture_and_the_game_before_it_is_watched() {
    use howl_ui::theme::{LIVE_TILE_SMALL_HEIGHT as HEIGHT, SPACE_4, SPACE_6};
    use nsh_core::prelude::{px, size};
    crate::support::drives(&[howl_ui::flows::SHARE_PICTURE]);
    let long = "战锤40K：星际战士2，一个比这张卡片还要长得多得多得多的名字";
    for (video, pictured) in [
        (FakeVideo::default().with_still(270, 480), true),
        (FakeVideo::default().without_still(), false),
    ] {
        let (addr, key) = server();
        let dirs = tempfile::tempdir().unwrap();
        let dir = dirs.path().join("xu");
        let xu = Peer::sharing(&dir, addr, key, "老许", 0, video, ShareSource::Window(7));
        let mut app = start(config(dirs.path(), addr, key, &FakeVideo::default()));
        until(&mut app, "the tile", |a| {
            count(a, "live-note") == 1
                && count(a, "share-still") == usize::from(pictured)
                && named(a, "老许 正在共享窗口").is_some()
        });
        app.settle();
        let tile = place(&app, "id:live-note");
        assert_eq!(tile.3, HEIGHT);
        // Where the tag and the name start.
        let gap = if pictured {
            let still = place(&app, "id:share-still");
            assert_eq!((still.0, still.1, still.3), (tile.0, tile.1, HEIGHT));
            assert_eq!(still.2, (HEIGHT * 16.0 / 9.0).round());
            still.2 + SPACE_4
        } else {
            SPACE_6
        };
        assert_eq!(count(&app, "share-game"), 0, "no game");

        xu.client.act(Action::SetShareGame(true));
        xu.client.act(Action::SetPlaying(Game::new(
            2183900,
            "Warhammer 40,000: Space Marine 2",
            Some(long),
        )));
        let label = format!("老许 正在共享窗口，正在玩 {long}");
        until(&mut app, "the game", |a| {
            count(a, "share-game") == 1 && named(a, &label).is_some()
        });
        // As narrow as the stage gets.
        open_chat(&mut app);
        let width = howl_ui::theme::SIDEBAR_WIDTH
            + howl_ui::theme::STAGE_MIN
            + howl_ui::theme::CHAT_WIDTH
            + howl_ui::theme::CARD_INSET;
        let height = howl_ui::theme::WINDOW_MIN_HEIGHT;
        app.set_viewport(size(px(width), px(height))).unwrap();
        app.settle();
        let tile = place(&app, "id:live-note");
        let (people, _, across, _) = place(&app, "id:people-viewport");
        assert!(
            tile.0 >= people && tile.0 + tile.2 <= people + across,
            "{tile:?} on the stage"
        );
        let name = place(&app, "id:live-note >> text:老许");
        let game = place(&app, "id:share-game");
        let watch = place(&app, "id:live-note >> id:watch");
        assert!((game.0 - tile.0 - gap).abs() < 1.0, "{game:?} in {tile:?}");
        assert!(name.1 + name.3 <= game.1, "the game under the name");
        assert!(name.0 + name.2 <= watch.0 && game.0 + game.2 <= watch.0);
        assert!(name.1 >= tile.1 && game.1 + game.3 <= tile.1 + tile.3);
        assert!(watch.0 + watch.2 <= tile.0 + tile.2);
    }
}
