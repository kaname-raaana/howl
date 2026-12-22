//! The Steam game a person plays: after their name in the tree, in the
//! room the name leaves, and whole in the row's hover. It moves neither
//! the 直播 tag nor the mark, and a name is cut only once no game shows.

use crate::support::drive::{ink_of_text, nodes, packed, palette, place, start, until};
use crate::support::{Peer, server, video::FakeVideo};
use howl_client::{Action, Availability, Game, ShareSource};
use howl_ui::theme::SPACE_3;
use nsh_testing::Headless;

fn play(peer: &Peer, game: Option<Game>) {
    peer.client.act(Action::SetShareGame(true));
    peer.client.act(Action::SetPlaying(game));
}

/// How many games the tree shows.
fn games(app: &Headless) -> usize {
    app.screen().count("id:tree >> id:game").unwrap()
}

/// Whether the tree shows `game` alone.
fn shows(app: &Headless, game: &str) -> bool {
    let named = app.screen().count(&format!("id:tree >> text:{game}"));
    games(app) == 1 && named.unwrap() == 1
}

/// What assistive technology says that names `game`: each node's name or
/// value.
fn said(app: &Headless, game: &str) -> Vec<String> {
    (nodes(app).into_iter())
        .flat_map(|n| [Some(n.name), n.value])
        .flatten()
        .filter(|s| s.contains(game))
        .collect()
}

/// Drives `flows::NOW_PLAYING`.
#[test]
fn a_game_shows_after_the_name_and_whole_on_hover() {
    crate::support::drives(&[howl_ui::flows::NOW_PLAYING]);
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let lan = Peer::join(&dirs.path().join("lan"), addr, key, "阿岚", 0, false);
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(crate::support::invite(addr)),
    ));
    until(&mut app, "the room", |a| {
        said(a, "阿岚").contains(&"阿岚".to_owned())
    });
    assert_eq!(games(&app), 0, "no one plays");

    // Chinese shows the Chinese name; one read, on the row, says it.
    play(
        &lan,
        Game::new(2358720, "Black Myth: Wukong", Some("黑神话：悟空")),
    );
    until(&mut app, "the game", |a| shows(a, "黑神话：悟空"));
    assert_eq!(said(&app, "黑神话"), ["在线 · 正在玩 黑神话：悟空"]);
    assert_eq!(
        ink_of_text(&app, "id:tree >> text:黑神话：悟空"),
        packed(palette().text_tertiary)
    );

    // The hover says the status, and under it the game whole.
    lan.client.act(Action::SetAvailability(Availability::Busy));
    lan.client.act(Action::SetNote(Some("开会".into())));
    play(
        &lan,
        Game::new(2183900, "Warhammer 40,000: Space Marine 2", None),
    );
    until(&mut app, "a game with no Chinese name", |a| {
        said(a, "Warhammer") == ["请勿打扰 · 开会 · 正在玩 Warhammer 40,000: Space Marine 2"]
    });
    app.hover("id:tree >> role:button[阿岚]").unwrap();
    until(&mut app, "the hover", |a| {
        let texts = a.screen().texts();
        texts.contains(&"请勿打扰 · 开会")
            && texts.contains(&"正在玩 Warhammer 40,000: Space Marine 2")
    });

    // The game ends: the row says the status alone.
    play(&lan, None);
    until(&mut app, "no game", |a| {
        games(a) == 0 && said(a, "开会") == ["请勿打扰 · 开会"]
    });
}

/// A game takes only the room its row has left: beside a short name it is
/// cut before the 直播 tag, and beside a name as long as the row it is
/// gone.
#[test]
fn a_game_gives_way_to_the_name_and_the_marks() {
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let zhou = Peer::sharing(
        &dirs.path().join("zhou"),
        addr,
        key,
        "小周",
        0,
        FakeVideo::default(),
        ShareSource::Window(7),
    );
    zhou.client.act(Action::SetMuted(true));
    let long = "一个名字特别特别特别特别特别长的朋友他的名字真的很长";
    let friend = Peer::join(&dirs.path().join("long"), addr, key, long, 0, false);
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(crate::support::invite(addr)),
    ));
    let name = |who: &str| format!("id:tree >> text:{who}");
    let (live, mark) = ("id:tree >> id:live", "id:tree >> id:mic-off");
    let long_name = name(long);
    until(&mut app, "both in the tree", |a| {
        [live, mark, &long_name]
            .iter()
            .all(|s| a.screen().layout(s).unwrap().is_some())
    });
    let still = [name("小周"), live.into(), mark.into()];
    let places = |a: &Headless| still.clone().map(|s| place(a, &s));
    let before = places(&app);
    let (_, _, whole, _) = place(&app, &long_name);

    play(
        &zhou,
        Game::new(2183900, "Warhammer 40,000: Space Marine 2", None),
    );
    until(&mut app, "小周's game", |a| games(a) == 1);
    assert_eq!(places(&app), before, "the name, 直播 and the mark stay");
    let (x, _, width, _) = place(&app, "id:tree >> id:game");
    let ((name_x, _, name_width, _), (live_x, ..)) = (before[0], before[1]);
    assert!(x >= name_x + name_width, "after the name");
    assert!(width > 0.0 && x + width <= live_x, "before 直播");

    play(&zhou, None);
    until(&mut app, "no game", |a| games(a) == 0);
    play(&friend, Game::new(730, "Counter-Strike 2", None));
    until(&mut app, "the friend's game", |a| {
        said(a, "Counter-Strike 2") == ["在线 · 正在玩 Counter-Strike 2"]
    });
    let (_, _, cut, _) = place(&app, &long_name);
    assert!(cut >= whole - SPACE_3, "the name keeps its room");
    assert_eq!(games(&app), 0, "no room for the game");
}
