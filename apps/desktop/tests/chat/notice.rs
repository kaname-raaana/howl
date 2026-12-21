//! Someone comes into this user's channel or goes. With the chat closed,
//! the room's notice floats under the stage's header. With it open, the
//! chat says so in a quiet presence line, which merges with the lines
//! close before it, lists each event on hover, or on a press when they are
//! too many for a tip, and is never unread, and
//! the strip between the chat and the message field stays empty. A server of wire revision 4 or
//! older writes no presence lines, so its strip keeps the notice, as
//! `howl-ui`'s `the_strip_leaves_comings_and_goings_to_the_chat_that_shows_them`
//! checks.

use std::time::Duration;

use crate::support::Peer;
use crate::support::drive::{join_server, named, nodes, open_chat, place, until};
use howl_client::Action;
use nsh_core::prelude::AccessibilityRole;

/// What a screen reader hears of each presence line: the words, then
/// the time. Everyone here came online, this user first.
fn lines(app: &nsh_testing::Headless) -> Vec<String> {
    (nodes(app).into_iter())
        .filter(|n| n.role == Some(AccessibilityRole::Text) && n.name.contains(" 上线"))
        .map(|n| n.name)
        .collect()
}

/// Whether the row of channel `name` says it has a message not read.
fn marked(app: &nsh_testing::Headless, name: &str) -> bool {
    (nodes(app).into_iter())
        .find(|n| n.role == Some(AccessibilityRole::Button) && n.name == name)
        .and_then(|n| n.value)
        .is_some_and(|v| v.contains("有新消息"))
}

#[test]
fn a_presence_line_tells_in_the_chat_what_the_strip_told() {
    let dirs = tempfile::tempdir().unwrap();
    let (addr, key, mut app) = join_server(dirs.path());
    // In the room, not only dialing: else 阿岚 would be in its first
    // snapshot, which comes with no notice.
    until(&mut app, "the room", |a| {
        nodes(a)
            .iter()
            .any(|n| n.role == Some(AccessibilityRole::Header) && n.name == "大厅")
    });

    // The chat closed: the notice floats under the stage's header.
    let peer = Peer::join(&dirs.path().join("peer"), addr, key, "阿岚", 0, false);
    until(&mut app, "the notice", |a| {
        named(a, "阿岚 进入了频道").is_some()
    });

    // Open, the chat holds the line, and the strip says nothing of it.
    open_chat(&mut app);
    until(&mut app, "the line", |a| {
        lines(a)
            .iter()
            .any(|l| l.contains("、阿岚 上线并加入语音，"))
    });
    assert!(named(&app, "阿岚 进入了频道").is_none(), "no notice");
    assert_eq!(app.screen().count("id:notice").unwrap(), 0);

    // Under settings the chat is out of sight. 阿岚 leaves voice: the same
    // line now says what changed since it began, and 大厅 stays unmarked.
    app.press("id:settings").unwrap();
    app.wait(Duration::from_millis(100)).unwrap();
    peer.client.act(Action::LeaveVoice(key));
    until(&mut app, "the line merged", |a| {
        let shown = lines(a);
        shown.len() == 1 && shown[0].contains("上线并加入语音，阿岚 上线，")
    });
    assert!(!marked(&app, "大厅"), "a presence line is never unread");
    assert!(named(&app, "阿岚 离开了频道").is_none(), "no notice");
    app.press_window_close("settings").unwrap();

    // The pointer resting on the line lists each event with its time.
    let event = |a: &nsh_testing::Headless| a.screen().texts().contains(&"阿岚 离开语音");
    assert!(!event(&app), "only the hover lists it");
    app.hover("id:presence").unwrap();
    until(&mut app, "the events", event);
}

/// A line of more events than a tip holds above or below any row of the
/// smallest window is a key, not a tip: a press opens its events in a list that scrolls within the window, the first
/// and the last among them. Escape closes it.
#[test]
fn a_long_presence_line_opens_its_events_on_a_press() {
    let dirs = tempfile::tempdir().unwrap();
    let (addr, key, mut app) = join_server(dirs.path());
    until(&mut app, "the room", |a| {
        nodes(a)
            .iter()
            .any(|n| n.role == Some(AccessibilityRole::Header) && n.name == "大厅")
    });
    open_chat(&mut app);
    let peer = Peer::join(&dirs.path().join("peer"), addr, key, "阿岚", 0, false);
    until(&mut app, "阿岚 online", |_| {
        peer.sees_in_voice("阿岚").is_some()
    });
    let toggles = 16;
    for _ in 0..toggles {
        let on = peer.sees_in_voice("阿岚") == Some(true);
        peer.client.act(match on {
            true => Action::LeaveVoice(key),
            false => Action::JoinVoice {
                server: key,
                channel: peer.channel,
            },
        });
        until(&mut app, "阿岚's voice changed", |_| {
            peer.sees_in_voice("阿岚") == Some(!on)
        });
    }
    // Her last change, in the chat's own words.
    let last = match peer.sees_in_voice("阿岚") {
        Some(true) => " 阿岚 加入语音",
        _ => " 阿岚 离开语音",
    };
    let key_line = |a: &nsh_testing::Headless| {
        nodes(a)
            .into_iter()
            .find(|n| n.role == Some(AccessibilityRole::Button) && n.name.contains("阿岚 "))
    };
    until(&mut app, "the line a key", |a| key_line(a).is_some());
    let listed = |a: &nsh_testing::Headless| a.screen().count("id:presence-event").unwrap();
    app.press("id:presence").unwrap();
    until(&mut app, "the events", |a| listed(a) > toggles);
    let events: Vec<String> = (nodes(&app).into_iter())
        .filter(|n| n.name.len() > 6 && n.name.as_bytes()[2] == b':')
        .map(|n| n.name)
        .collect();
    assert_eq!(events.len(), listed(&app), "{events:?}");
    assert!(
        events
            .iter()
            .any(|e| e.ends_with(" 林舟 上线并加入语音") || e.ends_with(" 林舟 上线")),
        "the first: {events:?}"
    );
    assert!(
        events.iter().any(|e| e.ends_with(last)),
        "the last: {events:?}"
    );
    let window = place(&app, "id:presence-events");
    assert!(
        window.3 <= howl_ui::theme::WINDOW_MIN_HEIGHT,
        "the list {window:?} scrolls within the window"
    );
    app.press_key("escape").unwrap();
    until(&mut app, "closed", |a| listed(a) == 0);
}
