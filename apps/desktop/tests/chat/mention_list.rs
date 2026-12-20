//! `@` in the message field lists who is online over the composer, by
//! group, and a pick writes the mention that reaches the one picked.

use howl_client::Scopes;
use howl_client::harness::Extension;
use howl_server::Keypair;
use nsh_core::prelude::AccessibilityRole;
use nsh_testing::Headless;

use crate::support::drive::{message_row, named, open_chat, start, until};
use crate::support::{Peer, members_only_server_granting};

/// The heads and the rows of the list, in its order, each row with
/// whether it is highlighted.
fn listed(app: &Headless) -> Vec<(String, bool)> {
    let root = app
        .screen()
        .accessibility(Some("id:mentions"))
        .ok()
        .flatten();
    let mut stack: Vec<_> = root.into_iter().collect();
    let mut out = Vec::new();
    while let Some(n) = stack.pop() {
        let item = matches!(
            n.role,
            Some(AccessibilityRole::Header | AccessibilityRole::Button)
        );
        if item {
            out.push((n.name.clone(), n.selected));
        }
        stack.extend(n.children.into_iter().rev());
    }
    out
}

/// The list's names alone.
fn names(app: &Headless) -> Vec<String> {
    listed(app).into_iter().map(|(n, _)| n).collect()
}

/// The highlighted row.
fn on(app: &Headless) -> Option<String> {
    listed(app).into_iter().find(|(_, on)| *on).map(|(n, _)| n)
}

/// How many lists show: one or none.
fn shown(app: &Headless) -> usize {
    app.screen().count("id:mentions").unwrap()
}

fn field(app: &Headless) -> String {
    let text = app.screen().input_text("id:message").unwrap();
    text.unwrap_or_default().to_owned()
}

/// Drives `flows::MENTION_LIST`.
#[test]
fn at_lists_who_is_online_and_a_pick_mentions_them() {
    crate::support::drives(&[howl_ui::flows::MENTION_LIST]);
    let keys = Keypair::generate();
    let scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_WRITE.0);
    let (addr, key, admin, invites) =
        members_only_server_granting(2, Some((*keys.public(), "Dice", scopes)));
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(admin),
    ));
    let join = |name: &str, channel, invite| {
        let dir = dirs.path().join(name);
        Peer::join_with_invite(&dir, addr, key, name, channel, false, Some(invite))
    };
    let lan = join("阿岚", 0, invites[0]);
    let _chen = join("老陈", 1, invites[1]);
    let _dice = Extension::open(addr, key, keys, None, "Dice", scopes);
    open_chat(&mut app);
    until(&mut app, "everyone in", |a| {
        named(a, "老陈").is_some() && named(a, "Dice，机器人").is_some()
    });

    app.type_text("id:message", "@").unwrap();
    until(&mut app, "the list", |a| shown(a) == 1);
    assert_eq!(
        names(&app),
        [
            "这个频道",
            "阿岚",
            "其他在线",
            "老陈",
            "机器人",
            "Dice，机器人"
        ],
        "by group, never this user"
    );
    assert_eq!(on(&app).as_deref(), Some("阿岚"), "the first row");
    app.press_key("down").unwrap();
    until(&mut app, "Down moves it", |a| {
        on(a).as_deref() == Some("老陈")
    });
    app.press_key("up").unwrap();
    app.press_key("up").unwrap();
    until(&mut app, "Up goes round to the end", |a| {
        on(a).as_deref() == Some("Dice，机器人")
    });

    // Pinyin finds 阿岚. Escape closes the list until the query changes.
    app.type_text("id:message", "a").unwrap();
    until(&mut app, "阿岚 alone", |a| {
        names(a) == ["这个频道", "阿岚"]
    });
    app.press_key("escape").unwrap();
    until(&mut app, "closed by Escape", |a| shown(a) == 0);
    assert_eq!(field(&app), "@a", "the field keeps its text");
    app.type_text("id:message", "l").unwrap();
    until(&mut app, "open again", |a| names(a) == ["这个频道", "阿岚"]);
    // Back to the query Escape closed: a new query all the same.
    app.press_key("backspace").unwrap();
    until(&mut app, "the closed query open", |a| {
        field(a) == "@a" && names(a) == ["这个频道", "阿岚"]
    });
    app.type_text("id:message", "l").unwrap();

    // Return picks the highlighted row and sends nothing.
    app.press_key("enter").unwrap();
    until(&mut app, "the mention written", |a| field(a) == "@阿岚 ");
    assert_eq!(shown(&app), 0, "the list goes");
    assert!(message_row(&app, "@阿岚").is_none(), "nothing sent");
    app.type_text("id:message", "八点见").unwrap();
    app.press_key("enter").unwrap();
    until(&mut app, "the message sent", |a| {
        message_row(a, "@阿岚 八点见").is_some()
    });
    until(&mut app, "阿岚 mentioned", |_| {
        lan.mentioned().iter().any(|t| t == "@阿岚 八点见")
    });

    // A click picks a bot.
    app.type_text("id:message", "@D").unwrap();
    until(&mut app, "Dice alone", |a| {
        names(a) == ["机器人", "Dice，机器人"]
    });
    app.press("id:mentions >> role:button[Dice，机器人]")
        .unwrap();
    until(&mut app, "the bot's mention", |a| field(a) == "@Dice ");
    assert_eq!(shown(&app), 0, "the list goes");
}
