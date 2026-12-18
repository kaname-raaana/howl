//! Enter right after a click on another channel, before the server moved
//! this user: the view shows the channel the move goes to, the message
//! goes there, as a message goes to the channel shown, and the other
//! channel keeps its draft. A pipe holds the move, so the server has not
//! answered it when Enter comes.

use crate::support::drive::{message_row, named, nodes, open_chat, sends, start, until};
use crate::support::{Pipe, server};
use nsh_core::prelude::AccessibilityRole;
use nsh_testing::Headless;

#[test]
fn a_message_sent_while_moving_goes_to_the_channel_shown() {
    let (addr, key) = server();
    let pipe = Pipe::to(addr);
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        pipe.addr,
        key,
        Some(crate::support::invite(addr)),
    ));
    open_chat(&mut app);
    let in_channel = |a: &Headless, channel: &str| {
        named(a, "离开语音").is_some()
            && a.screen().texts().contains(&channel)
            && nodes(a).iter().any(|n| {
                n.role == Some(AccessibilityRole::Button) && n.name == channel && n.selected
            })
    };
    let draft = |a: &Headless| {
        a.screen()
            .input_text("id:message")
            .unwrap()
            .map(str::to_owned)
    };
    // Listed in any state, and delivered: the server confirmed it.
    let said = |a: &Headless| message_row(a, "给大厅的话").is_some();
    let delivered =
        |a: &Headless| message_row(a, "给大厅的话").is_some_and(|r| r.ends_with("：给大厅的话"));
    until(&mut app, "大厅", |a| in_channel(a, "大厅"));
    app.type_text("id:message", "给大厅的话").unwrap();

    // The view and its chat go with the move on its way. A message goes
    // to the channel shown, though the server still holds the user in
    // 大厅: the core takes it for 游戏开黑 at once.
    pipe.hold();
    app.press("role:button[游戏开黑]").unwrap();
    until(&mut app, "游戏开黑 on its way", |a| {
        in_channel(a, "游戏开黑") && draft(a).as_deref() == Some("")
    });
    app.type_text("id:message", "给开黑的话").unwrap();
    app.submit("id:message").unwrap();
    until(&mut app, "the core took it", |a| {
        message_row(a, "给开黑的话").is_some() && draft(a).as_deref() == Some("")
    });
    assert!(in_channel(&app, "游戏开黑"), "the move is still on its way");
    assert!(!said(&app), "大厅's draft stays a draft");

    // The link drops and comes back; 大厅 still holds its draft.
    pipe.cut(false);
    until(&mut app, "the link down", |a| !sends(a));
    until(&mut app, "the room again", |a| {
        sends(a) && (in_channel(a, "大厅") || in_channel(a, "游戏开黑"))
    });
    if !in_channel(&app, "大厅") {
        app.press("role:button[大厅]").unwrap();
    }
    until(&mut app, "大厅's draft", |a| {
        in_channel(a, "大厅") && draft(a).as_deref() == Some("给大厅的话")
    });
    assert!(!said(&app), "never said");
    app.submit("id:message").unwrap();
    until(&mut app, "said in 大厅", delivered);
    until(&mut app, "the draft gone once the core kept it", |a| {
        draft(a).as_deref() == Some("")
    });
    // The message for 游戏开黑 stays in its chat: the cut link never
    // confirmed it, so it offers 重新发送.
    app.press("role:button[游戏开黑]").unwrap();
    until(&mut app, "游戏开黑's message", |a| {
        message_row(a, "给开黑的话").is_some() && named(a, "重新发送").is_some()
    });
}
