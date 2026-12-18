//! A web address in the chat, someone else's or this user's, reads as a
//! link and opens in the browser when pressed; the words around it stay
//! plain.

use crate::support::drive::{named, nodes, open_chat, start, until};
use crate::support::{Peer, server};

#[test]
fn a_web_address_in_the_chat_is_a_link_that_opens() {
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let peer = Peer::join(&dirs.path().join("lan"), addr, key, "阿岚", 0, false);
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(crate::support::invite(addr)),
    ));
    open_chat(&mut app);
    until(&mut app, "the room", |a| named(a, "阿岚").is_some());
    peer.say("房间 https://b23.tv/AbC9，快来");
    until(&mut app, "their message", |a| {
        nodes(a)
            .iter()
            .any(|n| n.name.ends_with("：房间 https://b23.tv/AbC9，快来"))
    });
    let style = |what: &str| app.screen().span_style(what).unwrap();
    let (link, plain) = (style("id:link"), style("text:，快来"));
    assert!(link.decoration.underline, "underlined");
    assert!(!plain.decoration.underline, "the rest is plain");
    assert_ne!(link.color, plain.color, "in its own color");
    app.press("text:https://b23.tv/AbC9").unwrap();
    until(&mut app, "the browser", |a| {
        a.screen().opened_urls() == ["https://b23.tv/AbC9"]
    });

    app.type_text("id:message", "看 https://example.com/a")
        .unwrap();
    app.submit("id:message").unwrap();
    until(&mut app, "my message", |a| {
        nodes(a)
            .iter()
            .any(|n| n.name.ends_with("：看 https://example.com/a"))
    });
    let mine = app
        .screen()
        .span_style("text:https://example.com/a")
        .unwrap();
    assert!(mine.decoration.underline, "this user's link too");
}
