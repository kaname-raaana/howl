//! A bot's card: a press on a bot in the channel tree, on its avatar or
//! name in the chat, or on its avatar in the notes opens it, never a
//! volume. It says what the bot does, its commands, what it may do and
//! who added it. A command fills the chat's field and sends nothing; an
//! admin goes on with 管理扩展 to the extension's page. A bot that only
//! chats takes no card on the stage.

use howl_client::Scopes;
use howl_client::harness::{Command, Extension, Wants};
use howl_server::Keypair;
use nsh_testing::Headless;

use crate::support::drive::{Driver, named, start, until};
use crate::support::{Peer, id_of, members_only_server_granting};

const SCOPES: Scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_COMMANDS.0 | Scopes::CHAT_WRITE.0);

/// What the dice example asks for: what it does and `/roll [NdM]`.
fn dice_wants() -> Wants {
    Wants {
        api: 1,
        version: "1.0".into(),
        scopes: SCOPES,
        about: "掷骰子，结果发在频道里".into(),
        commands: vec![Command {
            name: "roll".into(),
            args: "[NdM]".into(),
            about: "掷骰子，默认 1d6".into(),
        }],
    }
}

fn cards(app: &Headless) -> usize {
    app.screen().count("id:bot-card").unwrap()
}

fn field(app: &Headless) -> String {
    let text = app.screen().input_text("id:message").unwrap();
    text.unwrap_or_default().to_owned()
}

/// 林舟 in 大厅 on 杭州, an admin or a member, with Dice there, granted
/// by the server's operator, and Eve, who sees 林舟's id.
fn with_dice(admin: bool) -> (Driver, Extension, Peer, tempfile::TempDir) {
    let keys = Keypair::generate();
    let (addr, key, admin_invite, invites) =
        members_only_server_granting(2, Some((*keys.public(), "Dice", SCOPES)));
    let dirs = tempfile::tempdir().unwrap();
    let invite = if admin { admin_invite } else { invites[0] };
    let mut app = start(crate::support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(invite),
    ));
    until(&mut app, "the room", |a| named(a, "离开语音").is_some());
    let eve = Peer::join_with_invite(
        &dirs.path().join("eve"),
        addr,
        key,
        "Eve",
        1,
        false,
        Some(invites[1]),
    );
    let dice = Extension::open_with(addr, key, keys, None, "Dice", dice_wants());
    until(&mut app, "Dice and Eve in", |a| {
        named(a, "Dice，机器人").is_some() && named(a, "Eve").is_some()
    });
    (app, dice, eve, dirs)
}

/// Drives `flows::BOT_CARD`.
#[test]
fn a_bot_opens_its_card_and_a_command_fills_the_field() {
    crate::support::drives(&[howl_ui::flows::BOT_CARD]);
    let (mut app, dice, eve, _dirs) = with_dice(false);

    // The stage seats 林舟 alone: Dice only chats.
    assert_eq!(app.screen().count("id:member-card").unwrap(), 1);

    // The tree's row opens the card, not a volume.
    app.press("id:tree >> role:button[Dice，机器人]").unwrap();
    until(&mut app, "the card", |a| cards(a) == 1);
    assert!(
        named(&app, "Dice，机器人，在线，掷骰子，结果发在频道里").is_some(),
        "who it is and what it does"
    );
    assert!(named(&app, "填入 /roll [NdM]，掷骰子，默认 1d6").is_some());
    let texts = app.screen().texts();
    for shown in [
        "命令",
        "/roll",
        "[NdM]",
        "权限",
        "接收发给它的命令",
        "发消息",
    ] {
        assert!(texts.contains(&shown), "{shown}: {texts:?}");
    }
    assert!(named(&app, "管理扩展").is_none(), "a member");
    assert_eq!(app.screen().count("id:volume").unwrap(), 0, "no volume");
    app.press_key("escape").unwrap();
    until(&mut app, "closed by Escape", |a| cards(a) == 0);

    // A right click opens it too: a bot has no admin menu.
    app.right_click("id:tree >> role:button[Dice，机器人]")
        .unwrap();
    until(&mut app, "the card again", |a| cards(a) == 1);
    assert!(app.menu().is_none(), "no menu");

    // /roll fills the field and shows the chat; it sends nothing, so the
    // first command Dice hears is the one the user sends.
    app.press("id:bot-command").unwrap();
    until(&mut app, "the chat with /roll in its field", |a| {
        a.screen().count("id:chat-panel").unwrap() == 1 && field(a) == "/roll "
    });
    until(&mut app, "the card closed", |a| cards(a) == 0);
    // The field has the focus, with the caret after the command.
    app.press_keys(&["2", "d", "6"]).unwrap();
    until(&mut app, "the arguments typed", |a| field(a) == "/roll 2d6");
    app.press_key("return").unwrap();
    assert_eq!(dice.command(), Some(("roll".into(), "/roll 2d6".into())));

    // Its avatar in the chat opens the card, with a click or a right
    // click, which shows no message menu.
    dice.say(id_of(0), "掷出 4");
    until(&mut app, "Dice's message", |a| {
        a.screen().count("id:bot-author").unwrap() == 1
    });
    app.press("id:bot-author").unwrap();
    until(&mut app, "the card from the chat", |a| cards(a) == 1);
    app.press_key("escape").unwrap();
    until(&mut app, "closed", |a| cards(a) == 0);
    app.right_click("id:bot-author").unwrap();
    until(&mut app, "the card from a right click", |a| cards(a) == 1);
    assert!(app.menu().is_none(), "no message menu");
    app.press_key("escape").unwrap();
    until(&mut app, "closed", |a| cards(a) == 0);

    // In the notes, its avatar opens the card over them; the row still
    // opens the note.
    let me = eve.user("林舟").unwrap();
    dice.mention(id_of(0), "@林舟 轮到你了", me, "林舟");
    app.press("id:bell").unwrap();
    until(&mut app, "the note", |a| {
        a.screen().count("id:inbox >> id:note-bot").unwrap() == 1
    });
    app.press("id:inbox >> id:note-bot").unwrap();
    until(&mut app, "the card over the notes", |a| {
        cards(a) == 1 && a.screen().count("id:inbox").unwrap() == 1
    });
    app.press("id:bot-card >> id:bot-command").unwrap();
    until(&mut app, "the notes and the card closed", |a| {
        cards(a) == 0 && a.screen().count("id:inbox").unwrap() == 0
    });
    assert_eq!(field(&app), "/roll ");
}

/// Drives `flows::BOT_CARD`.
#[test]
fn an_admin_goes_on_from_a_bots_card_to_its_page() {
    crate::support::drives(&[howl_ui::flows::BOT_CARD]);
    let (mut app, _dice, _eve, _dirs) = with_dice(true);

    app.press("id:tree >> role:button[Dice，机器人]").unwrap();
    until(&mut app, "the card with 管理扩展", |a| {
        named(a, "管理扩展").is_some()
    });
    app.press("id:bot-manage").unwrap();
    until(&mut app, "Dice's page in the server settings", |a| {
        named(a, "移除扩展").is_some() && named(a, "返回").is_some()
    });
    assert_eq!(cards(&app), 0, "the card closed");
}
