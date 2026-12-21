//! The runner end to end on loopback: a real server, the runner, a plugin
//! in Python, and members' sessions.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use howl_bot::dev::{Member, dev};
use howl_bot::runner::{Options, run};
use howl_bot::state::State;
use howl_proto::{
    ClientMsg, Invite, Invoke, Mention, Scopes, ServerKey, ServerMsg, Token, User, UserId,
    VoiceState,
};
use howl_server::testing::{Spawned, spawn};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// The longest any one step may take: far beyond the 1 s restart, and
/// well within the server's 30 s idle timeout.
const STEP: Duration = Duration::from_secs(15);

fn plugin(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

async fn within<T>(what: &str, step: impl Future<Output = T>) -> T {
    timeout(STEP, step)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

struct World {
    /// An admin's invite and members' invites.
    server: Spawned<(Token, Vec<Token>)>,
    dir: tempfile::TempDir,
    bot: UserId,
}

impl World {
    /// A server with `members` invites, and the key in the state the
    /// runner uses granted `scopes` as `name`.
    fn new(name: &'static str, scopes: Scopes, members: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = State::open(&dir.path().join("state"))
            .unwrap()
            .key()
            .unwrap();
        let id = *key.public();
        let server = spawn(
            "127.0.0.1:0".parse().unwrap(),
            howl_proto::Keypair::generate(),
            &["Lobby"],
            &dir.path().join("howl.db"),
            move |s| {
                s.grant_extension(id, name, scopes)?;
                Ok((s.admin_invite(false)?.unwrap(), s.member_invites(members)?))
            },
        );
        let state = State::open(&dir.path().join("state")).unwrap();
        state
            .set_server(&server.addr.to_string(), ServerKey(server.key))
            .unwrap();
        Self {
            server,
            dir,
            bot: UserId(id),
        }
    }

    async fn member(&mut self, name: &str) -> Member {
        let invite = self.server.setup.1.pop().expect("an invite left");
        self.join(name, invite).await
    }

    async fn admin(&mut self, name: &str) -> Member {
        self.join(name, self.server.setup.0).await
    }

    async fn join(&self, name: &str, invite: Token) -> Member {
        let addr = self.server.addr.to_string();
        within(
            "join",
            Member::join(&addr, &self.server.key, name, Some(invite)),
        )
        .await
        .unwrap()
    }

    fn run(&self, plugin_dir: &str, link: Option<Invite>) -> JoinHandle<String> {
        let options = Options {
            plugin: plugin(plugin_dir),
            state: self.dir.path().join("state"),
            link,
            trace: false,
        };
        tokio::spawn(async move {
            match run(options).await {
                Err(why) => why,
            }
        })
    }
}

/// Reads `m`'s messages until `f` picks one.
async fn until<T>(m: &mut Member, what: &str, mut f: impl FnMut(ServerMsg) -> Option<T>) -> T {
    within(what, async {
        loop {
            if let Some(found) = f(m.recv().await.unwrap()) {
                return found;
            }
        }
    })
    .await
}

fn bot_joined(bot: UserId) -> impl FnMut(ServerMsg) -> Option<User> {
    move |msg| match msg {
        ServerMsg::Joined(u) if u.id == bot => Some(u),
        _ => None,
    }
}

/// The text of the bot's next chat message; panics if the bot leaves
/// first.
fn bot_says(bot: UserId) -> impl FnMut(ServerMsg) -> Option<String> {
    move |msg| match msg {
        ServerMsg::Chat { chat, .. } if chat.from == bot => {
            assert!(chat.bot, "the server marks a bot's message");
            Some(chat.text)
        }
        ServerMsg::Left(id) if id == bot => panic!("the bot left"),
        _ => None,
    }
}

fn mention(text: &str, name: &str, user: UserId) -> Vec<Mention> {
    let start = text.find(&format!("@{name}")).unwrap();
    vec![Mention {
        user,
        start: start as u16,
        end: (start + 1 + name.len()) as u16,
    }]
}

const DICE: Scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_MENTIONS.0 | Scopes::CHAT_WRITE.0);

#[tokio::test]
async fn the_dice_answers_a_mention_and_nothing_else() {
    let mut w = World::new("骰子", DICE, 2);
    let mut ann = w.member("阿青").await;
    let mut bob = w.member("小明").await;
    let runner = w.run("examples/dice", None);
    let joined = until(&mut ann, "the bot joins", bot_joined(w.bot)).await;
    assert!(joined.bot);
    ann.say("hello everyone", Vec::new(), None).await.unwrap();
    let ask = "@骰子 roll";
    bob.say(ask, mention(ask, "骰子", w.bot), None)
        .await
        .unwrap();
    // A reply to Ann's message would come first: the plugin reads in order.
    let (text, mentions) = until(&mut ann, "the roll", |msg| match msg {
        ServerMsg::Chat { chat, .. } if chat.from == w.bot => Some((chat.text, chat.mentions)),
        _ => None,
    })
    .await;
    let roll = text.strip_prefix("@小明 🎲 ").expect(&text);
    assert!(("1"..="6").contains(&roll), "{text}");
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].user, bob.id);
    runner.abort();
}

/// The dice answers its `/roll` with the rolls and their sum, rolls one
/// die of 6 with no arguments, and answers bad ones with its usage.
#[tokio::test]
async fn the_dice_answers_its_roll_command() {
    let scopes = DICE | Scopes::CHAT_COMMANDS;
    let mut w = World::new("骰子", scopes, 1);
    let mut ann = w.member("阿青").await;
    let runner = w.run("examples/dice", None);
    until(&mut ann, "the bot joins", bot_joined(w.bot)).await;
    let roll = Some(Invoke {
        bot: w.bot,
        name: "roll".into(),
    });
    for (text, answer) in [
        ("/roll 2d20", "2d20："),
        ("/roll", "1d6："),
        ("/roll 21d6", "用法："),
    ] {
        ann.say(text, Vec::new(), roll.clone()).await.unwrap();
        let said = until(&mut ann, "the answer", bot_says(w.bot)).await;
        let rest = said.strip_prefix("@阿青 ").expect(&said);
        assert!(rest.starts_with(answer), "{text}: {said}");
        if text == "/roll 2d20" {
            let (rolls, sum) = rest["2d20：".len()..].split_once(" = ").expect(&said);
            let rolls: Vec<u32> = rolls.split(" + ").map(|r| r.parse().unwrap()).collect();
            assert_eq!(rolls.len(), 2);
            assert!(rolls.iter().all(|r| (1..=20).contains(r)), "{said}");
            assert_eq!(rolls.iter().sum::<u32>(), sum.parse::<u32>().unwrap());
        }
    }
    runner.abort();
}

/// An admin who grants `presence.read` while the bot runs gives the
/// plugin, after `granted`, a new `hello` that holds who is in voice.
#[tokio::test]
async fn a_grant_while_running_brings_a_hello_with_voice() {
    let before = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_WRITE.0);
    let mut w = World::new("hello", before, 0);
    let mut admin = w.admin("阿青").await;
    let runner = w.run("tests/plugins/hello", None);
    assert_eq!(
        until(&mut admin, "a hello", bot_says(w.bot)).await,
        "阿青:?"
    );
    let now = Scopes(before.0 | Scopes::PRESENCE_READ.0);
    let approve = ClientMsg::SetExtension {
        id: w.bot,
        scopes: now,
        enabled: true,
        wants: now,
        name: "hello".into(),
    };
    admin.send(&approve).await.unwrap();
    let said = until(&mut admin, "a new hello", bot_says(w.bot)).await;
    assert_eq!(said, "阿青:on");
    runner.abort();
}

/// The next body POSTed to `hook`, answered with 204.
async fn posted(hook: &TcpListener) -> serde_json::Value {
    within("a POST", async {
        let (mut stream, _) = hook.accept().await.unwrap();
        let mut got = Vec::new();
        let mut buf = [0; 4096];
        let (head, size) = loop {
            let n = stream.read(&mut buf).await.unwrap();
            assert!(n > 0, "the request ended early");
            got.extend_from_slice(&buf[..n]);
            if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8(got[..end].to_vec()).unwrap();
                let size: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .expect("a Content-Length");
                break (end + 4, size);
            }
        };
        while got.len() < head + size {
            let n = stream.read(&mut buf).await.unwrap();
            assert!(n > 0, "the body ended early");
            got.extend_from_slice(&buf[..n]);
        }
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        serde_json::from_slice(&got[head..head + size]).unwrap()
    })
    .await
}

/// The presence-webhook example POSTs what the server reports: a member
/// who leaves voice, and one who comes online.
#[tokio::test]
async fn the_presence_webhook_posts_voice_and_online_changes() {
    let hook = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let scopes = Scopes(Scopes::PRESENCE.0 | Scopes::PRESENCE_READ.0);
    let mut w = World::new("动态播报", scopes, 2);
    // A copy of the example with a config that names `hook`. It also asks
    // for `presence`, so that the bot's join shows it is connected.
    let dir = w.dir.path().join("presence-webhook");
    std::fs::create_dir(&dir).unwrap();
    std::fs::copy(
        plugin("examples/presence-webhook/forward.py"),
        dir.join("forward.py"),
    )
    .unwrap();
    let manifest =
        std::fs::read_to_string(plugin("examples/presence-webhook/plugin.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(manifest["scopes"], serde_json::json!(["presence.read"]));
    manifest["scopes"] = serde_json::json!(["presence", "presence.read"]);
    std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    let config = serde_json::json!({
        "url": format!("http://{}/hook", hook.local_addr().unwrap()),
        "merge_seconds": 0,
    });
    std::fs::write(dir.join("config.json"), config.to_string()).unwrap();

    let mut ann = w.member("阿青").await;
    let runner = w.run(dir.to_str().unwrap(), None);
    until(&mut ann, "the bot joins", bot_joined(w.bot)).await;
    let off = VoiceState {
        off: true,
        ..VoiceState::default()
    };
    ann.send(&ClientMsg::SetState(off)).await.unwrap();
    let body = posted(&hook).await;
    assert_eq!(body["text"], "阿青 离开语音 · Lobby", "{body}");
    let event = &body["events"][0];
    assert_eq!(event["event"], "voice_off", "{body}");
    assert_eq!(event["user"]["id"], ann.id.to_string(), "{body}");
    assert!(event["at"].as_u64().unwrap() > 0, "{body}");
    let bob = w.member("小明").await;
    let body = posted(&hook).await;
    assert_eq!(body["text"], "小明 上线并加入语音 · Lobby", "{body}");
    assert_eq!(
        body["events"][0]["user"]["id"],
        bob.id.to_string(),
        "{body}"
    );
    runner.abort();
}

#[tokio::test]
async fn a_link_registers_the_bot_a_later_run_needs_none_and_removal_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let server = spawn(
        "127.0.0.1:0".parse().unwrap(),
        howl_proto::Keypair::generate(),
        &["Lobby"],
        &dir.path().join("howl.db"),
        |s| Ok((s.admin_invite(false)?.unwrap(), s.extension_link()?)),
    );
    let (admin_invite, extension_link) = server.setup;
    let addr = server.addr.to_string();
    let mut admin = Member::join(&addr, &server.key, "管理员", Some(admin_invite))
        .await
        .unwrap();
    let link = Invite {
        addr: addr.clone(),
        key: ServerKey(server.key),
        token: Some(extension_link),
        channel: None,
    };
    let options = |link| Options {
        plugin: plugin("examples/dice"),
        state: dir.path().join("state"),
        link,
        trace: false,
    };
    let first = tokio::spawn(run(options(Some(link))));
    let bot = until(&mut admin, "the bot registers", |msg| match msg {
        ServerMsg::Extensions(list) => list
            .into_iter()
            .find(|e| e.name == "骰子" && e.online && e.by.is_none())
            .map(|e| e.id),
        _ => None,
    })
    .await;
    let approve = ClientMsg::SetExtension {
        id: bot,
        scopes: DICE,
        enabled: true,
        wants: DICE,
        name: "骰子".into(),
    };
    admin.send(&approve).await.unwrap();
    until(&mut admin, "the bot shows", bot_joined(bot)).await;
    first.abort();
    until(&mut admin, "the bot leaves", |msg| {
        matches!(msg, ServerMsg::Left(id) if id == bot).then_some(())
    })
    .await;
    let second = tokio::spawn(run(options(None)));
    until(&mut admin, "the bot logs in by key", bot_joined(bot)).await;
    let ask = "@骰子 roll";
    admin
        .say(ask, mention(ask, "骰子", bot), None)
        .await
        .unwrap();
    let text = until(&mut admin, "the roll", bot_says(bot)).await;
    assert!(text.starts_with("@管理员 🎲 "), "{text}");
    admin.send(&ClientMsg::RemoveExtension(bot)).await.unwrap();
    let Err(why) = within("the runner ends", second).await.unwrap();
    assert!(why.contains("removed"), "{why}");
}

#[tokio::test]
async fn a_plugin_that_crashes_restarts_and_the_bot_stays_online() {
    let mut w = World::new("crash", DICE, 1);
    let mut ann = w.member("阿青").await;
    let runner = w.run("tests/plugins/crash", None);
    assert_eq!(until(&mut ann, "up", bot_says(w.bot)).await, "up");
    let ask = "@crash now";
    ann.say(ask, mention(ask, "crash", w.bot), None)
        .await
        .unwrap();
    assert_eq!(until(&mut ann, "up again", bot_says(w.bot)).await, "up");
    runner.abort();
}

#[tokio::test]
async fn a_plugin_that_stops_reading_is_killed_and_restarted() {
    let scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_READ.0 | Scopes::CHAT_WRITE.0);
    let talkers = 10;
    let mut w = World::new("hang", scopes, talkers + 1);
    let mut ann = w.member("阿青").await;
    let runner = w.run("tests/plugins/hang", None);
    assert_eq!(until(&mut ann, "up", bot_says(w.bot)).await, "up");
    // Long messages from many members, as fast as the server takes them,
    // fill the plugin's pipe and then the runner's queue.
    let (stop, stopped) = watch::channel(false);
    let mut talking = Vec::new();
    for n in 0..talkers {
        let mut m = w.member(&format!("talker {n}")).await;
        let stopped = stopped.clone();
        talking.push(tokio::spawn(async move {
            let text = "x".repeat(howl_proto::MAX_CHAT_CHARS);
            while !*stopped.borrow() {
                m.say(&text, Vec::new(), None).await.unwrap();
                // Reads up to its own message, so that neither side's
                // socket fills and the server never drops this session as
                // too slow.
                loop {
                    match m.recv().await.unwrap() {
                        ServerMsg::Chat { chat, .. } if chat.from == m.id => break,
                        _ => {}
                    }
                }
            }
        }));
    }
    assert_eq!(until(&mut ann, "up again", bot_says(w.bot)).await, "up");
    stop.send(true).unwrap();
    for t in talking {
        within("a talker stops", t).await.unwrap();
    }
    runner.abort();
}

#[tokio::test]
async fn a_plugin_that_closes_its_stdin_is_restarted() {
    let scopes = Scopes(Scopes::PRESENCE.0 | Scopes::CHAT_READ.0 | Scopes::CHAT_WRITE.0);
    let mut w = World::new("closed", scopes, 1);
    let mut ann = w.member("阿青").await;
    let runner = w.run("tests/plugins/closed", None);
    assert_eq!(until(&mut ann, "up", bot_says(w.bot)).await, "up");
    // The runner fails to write this to the plugin, which still runs.
    ann.say("anyone there?", Vec::new(), None).await.unwrap();
    assert_eq!(until(&mut ann, "up again", bot_says(w.bot)).await, "up");
    runner.abort();
}

#[tokio::test]
async fn a_flood_loses_no_line_and_others_are_still_served() {
    let mut w = World::new("flood", DICE, 2);
    let mut ann = w.member("阿青").await;
    let mut bob = w.member("小明").await;
    let runner = w.run("tests/plugins/flood", None);
    until(&mut bob, "the bot joins", bot_joined(w.bot)).await;
    let ask = "@flood go";
    ann.say(ask, mention(ask, "flood", w.bot), None)
        .await
        .unwrap();
    assert_eq!(until(&mut bob, "flood 0", bot_says(w.bot)).await, "flood 0");
    ann.say("still here", Vec::new(), None).await.unwrap();
    let mut heard_ann = false;
    let mut next = 1;
    while next < 30 {
        let msg = within("the flood", bob.recv()).await.unwrap();
        match msg {
            ServerMsg::Chat { chat, .. } if chat.from == w.bot => {
                assert_eq!(chat.text, format!("flood {next}"), "in order, none lost");
                next += 1;
            }
            ServerMsg::Chat { chat, .. } if chat.from == ann.id => {
                assert_eq!(chat.text, "still here");
                heard_ann = true;
            }
            _ => {}
        }
    }
    assert!(heard_ann, "Ann's message came through during the flood");
    runner.abort();
}

#[tokio::test]
async fn dev_mode_runs_the_plugin_on_a_server_of_its_own() {
    let (mut typed, input) = tokio::io::duplex(1 << 10);
    let (output, shown) = tokio::io::duplex(1 << 16);
    let running = tokio::spawn(dev(plugin("examples/dice"), false, input, output));
    let mut shown = BufReader::new(shown).lines();
    let mut next = async || within("a line", shown.next_line()).await.unwrap().unwrap();
    assert_eq!(next().await, "* 骰子 joined");
    typed.write_all("@骰子 roll\n".as_bytes()).await.unwrap();
    let said = next().await;
    assert!(said.starts_with("骰子: @dev 🎲 "), "{said}");
    typed.write_all("/roll 3d6\n".as_bytes()).await.unwrap();
    let said = next().await;
    assert!(said.starts_with("骰子: @dev 3d6："), "{said}");
    drop(typed);
    within("dev ends with its input", running)
        .await
        .unwrap()
        .unwrap();
}
