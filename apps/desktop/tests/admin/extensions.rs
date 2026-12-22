//! The server's extensions: an admin's 扩展 page in the server settings
//! makes a link that registers one, then approves it with a switch for
//! each permission, disables, enables and removes it; a member reads them
//! on 成员, apart from the members, each opening the bot's card.

use howl_client::Scopes;
use howl_client::harness::Extension;
use howl_desktop::Invite;
use howl_server::Keypair;
use nsh_core::Checked;
use nsh_testing::DialogAnswer;

use crate::support::drive::{named, nodes, start, until};
use crate::support::{members_only_server_granting, members_only_server_with};

const ASKS: Scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_MENTIONS.0 | Scopes::CHAT_WRITE.0);

/// The switch of the permission `label`: whether it is on, and whether
/// this user may turn it.
fn switch(app: &nsh_testing::Headless, label: &str) -> Option<(bool, bool)> {
    let node = (nodes(app).into_iter()).find(|n| {
        n.name == label && n.role == Some(nsh_core::prelude::AccessibilityRole::Switch)
    })?;
    Some((node.checked == Some(Checked::True), !node.disabled))
}

/// The buttons of the open extension's page, as they read.
fn buttons(app: &nsh_testing::Headless) -> Vec<String> {
    let all = ["批准", "停用", "启用", "移除扩展"];
    let mut found: Vec<_> = (nodes(app).into_iter())
        .map(|n| n.name)
        .filter(|n| all.contains(&n.as_str()))
        .collect();
    found.sort_by_key(|n| all.iter().position(|a| a == n));
    found
}

/// Drives `flows::ADD_EXTENSION` and `flows::APPROVE_EXTENSION`.
#[test]
fn an_admin_adds_approves_and_removes_an_extension() {
    crate::support::drives(&[
        howl_ui::flows::ADD_EXTENSION,
        howl_ui::flows::APPROVE_EXTENSION,
    ]);
    let (addr, key, admin, _) = members_only_server_with(0);
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("admin"),
        addr,
        key,
        Some(admin),
    ));
    app.answer_dialogs_myself();
    until(&mut app, "the admin online", |a| {
        named(a, "林舟（你），管理员").is_some()
    });

    // 扩展 in the server settings: none yet.
    app.press("id:server").unwrap();
    app.choose_menu_item("服务器设置…").unwrap();
    app.wait_id("id:server-name");
    app.press("role:tab[扩展]").unwrap();
    app.wait_id("text:没有扩展");

    // 添加扩展 makes a link, which 复制 copies, and says it works once
    // within a day where the extension runs.
    app.press("role:button[添加扩展]").unwrap();
    app.wait_id("id:extension-link");
    assert!(app.has_text(howl_ui::strings::EXTENSION_LINK_NOTE.get()));
    app.press("role:button[复制]").unwrap();
    until(&mut app, "the link copied", |a| {
        a.screen().clipboard().and_then(Invite::parse).is_some()
    });
    let link = Invite::parse(app.screen().clipboard().unwrap()).unwrap();
    assert_eq!((link.key, link.addr.clone()), (key, addr.to_string()));

    // Its program registers with the link and waits for an admin: no one
    // sees it in the tree yet.
    let me = Keypair::generate();
    let print = howl_client::fingerprint(me.public());
    let _first = Extension::open(addr, key, me.clone(), link.token, "Dice", ASKS);
    until(&mut app, "Dice waits for an admin", |a| {
        named(a, "Dice，机器人，v1.0 · 待批准 · 在线").is_some()
    });
    assert!(named(&app, "Dice，机器人").is_none(), "not in the tree");

    // Its page starts each switch at what it asks for; a switch waits for
    // 批准, which grants those on.
    app.press("id:extension-row").unwrap();
    app.wait_id("role:button[批准]");
    assert_eq!(buttons(&app), ["批准", "移除扩展"]);
    for scope in ["显示在机器人列表", "读取提到它的消息", "发消息"] {
        assert_eq!(switch(&app, scope), Some((true, true)), "{scope}");
    }
    assert_eq!(switch(&app, "读取所有消息"), None, "not asked for");

    // The key's fingerprint, as its runner prints it, and the whole key
    // to copy.
    assert!(app.has_text(&print), "{print}");
    app.press("role:button[复制完整密钥]").unwrap();
    until(&mut app, "the key copied", |a| {
        a.screen().clipboard() == Some(howl_client::hex(me.public()).as_str())
    });

    // A switch the admin turned stays so as the program asks anew.
    app.press("role:switch[读取提到它的消息]").unwrap();
    until(&mut app, "the switch off", |a| {
        switch(a, "读取提到它的消息") == Some((false, true))
    });
    let read = Scopes(ASKS.0 | Scopes::CHAT_READ.0 | Scopes::PRESENCE_READ.0);
    let _wider = Extension::open(addr, key, me.clone(), None, "Dice", read);
    until(&mut app, "读取所有消息 and presence asked for", |a| {
        switch(a, "读取所有消息") == Some((true, true))
            && switch(a, "读取成员上下线和语音状态") == Some((true, true))
    });
    assert_eq!(switch(&app, "读取提到它的消息"), Some((false, true)));
    app.press("role:switch[读取提到它的消息]").unwrap();
    until(&mut app, "the switch on again", |a| {
        switch(a, "读取提到它的消息") == Some((true, true))
    });
    assert!(named(&app, "Dice，机器人，v1.0 · 待批准 · 在线").is_some());
    app.press("role:button[批准]").unwrap();
    until(&mut app, "Dice approved and in the tree", |a| {
        named(a, "Dice，机器人，v1.0 · 已启用 · 在线").is_some()
            && named(a, "Dice，机器人").is_some()
    });
    assert_eq!(buttons(&app), ["停用", "移除扩展"]);

    // An approved one's switch changes its grant at once. Taking back a
    // scope it asks for is the admin's decision, not a new request.
    app.press("role:switch[发消息]").unwrap();
    until(&mut app, "发消息 taken back", |a| {
        named(a, "Dice，机器人，v1.0 · 已启用 · 在线").is_some()
            && switch(a, "发消息") == Some((false, true))
    });
    assert!(!app.has_text("新请求"));
    assert_eq!(buttons(&app), ["停用", "移除扩展"]);
    app.press("role:switch[发消息]").unwrap();
    until(&mut app, "发消息 granted again", |a| {
        switch(a, "发消息") == Some((true, true))
    });
    assert!(named(&app, "Dice，机器人，v1.0 · 已启用 · 在线").is_some());

    // 停用 keeps its grant and ends its link; 启用 lets it in again.
    app.press("role:button[停用]").unwrap();
    until(&mut app, "Dice disabled and gone from the tree", |a| {
        named(a, "Dice，机器人，v1.0 · 已停用 · 离线").is_some()
            && named(a, "Dice，机器人").is_none()
    });
    assert_eq!(buttons(&app), ["启用", "移除扩展"]);
    app.press("role:button[启用]").unwrap();
    until(&mut app, "Dice enabled", |a| {
        named(a, "Dice，机器人，v1.0 · 已启用 · 离线").is_some()
    });

    // A new name waits for an admin, and its page shows it.
    let dice = Extension::open(addr, key, me, None, "Dice 2", read);
    until(&mut app, "Dice asks for a new name", |a| {
        named(a, "Dice，机器人，v1.0 · 请求改名 · 在线").is_some()
    });
    app.wait_id("text:Dice 2");

    // 移除扩展 asks first; then the list has none, and 返回 is gone with
    // its page.
    app.press("role:button[移除扩展]").unwrap();
    until(&mut app, "the question", |a| a.pending_dialog().is_some());
    let ask = app.pending_dialog().unwrap();
    assert_eq!(ask.title.as_deref(), Some("移除扩展“Dice”？"));
    let answers: Vec<_> = (ask.buttons.iter()).map(|b| b.text.clone()).collect();
    assert_eq!(answers, ["取消", "移除扩展"]);
    app.answer_dialog(DialogAnswer::Press("移除扩展".into()))
        .unwrap();
    app.wait_id("text:没有扩展");
    assert!(named(&app, "返回").is_none());
    drop(dice);
}

/// Drives `flows::APPROVE_EXTENSION` and `flows::BOT_CARD`.
#[test]
fn a_member_reads_the_extensions_apart_from_the_members() {
    crate::support::drives(&[howl_ui::flows::APPROVE_EXTENSION, howl_ui::flows::BOT_CARD]);
    let dice = Keypair::generate();
    let granted = (*dice.public(), "Dice", Scopes::PRESENCE);
    let (addr, key, _, invites) = members_only_server_granting(1, Some(granted));
    let dirs = tempfile::tempdir().unwrap();
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(invites[0]),
    ));
    // 离开 shows while the link still comes up; this user's own row shows
    // once the server welcomed them, when the server menu is a member's.
    until(&mut app, "the room", |a| named(a, "林舟（你）").is_some());
    assert!(named(&app, "林舟（你），管理员").is_none(), "a member");

    // 成员 lists the extensions apart, with no 扩展 page and no 添加扩展.
    app.press("id:server").unwrap();
    app.choose_menu_item("成员").unwrap();
    app.wait_id("role:tab[成员]");
    until(&mut app, "Dice under the members", |a| {
        named(a, "Dice，机器人，离线").is_some()
    });
    let texts = app.screen().texts();
    let at = |t: &str| texts.iter().position(|s| *s == t).unwrap();
    assert!(at("林舟（你）") < at("扩展"), "the members first");
    assert!(at("扩展") < at("Dice"), "the extensions apart");
    assert!(named(&app, "添加扩展").is_none());
    assert_eq!(app.count("role:tab"), 1, "成员 alone");

    // Its row says whether it is online, as it says nothing of what it
    // does, and opens its card over the window, with no switch and no
    // 管理扩展.
    assert!(app.screen().texts().contains(&"离线"));
    app.press("id:extension-row").unwrap();
    until(&mut app, "its card", |a| {
        a.screen().count("id:bot-card").unwrap() == 1
    });
    assert!(named(&app, "Dice，机器人，离线").is_some());
    assert_eq!(switch(&app, "显示在机器人列表"), None);
    assert!(named(&app, "管理扩展").is_none());
    app.press_key("escape").unwrap();
    until(&mut app, "the card closed", |a| {
        a.screen().count("id:bot-card").unwrap() == 0
    });
    app.wait_id("id:extension-row");
}
