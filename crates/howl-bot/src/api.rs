//! The plugin API, version 1: how each event from the server reads as a
//! JSON line to the plugin, and how each line from the plugin reads as an
//! action. Facts go by id: a user is 64 hex digits, a channel a number.
//! Both sides ignore a `t` and a field they do not know.

use howl_proto::{
    ChannelId, Chat, Denied, ExtEvent, Mention, Scopes, ServerInfo, User, UserId, hex, parse_key,
    valid_mentions, valid_say,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// The plugin API this runner speaks.
pub const API: u16 = 1;

/// Each scope by its name in `plugin.json` and in events.
pub const SCOPES: [(&str, Scopes); 4] = [
    ("presence", Scopes::PRESENCE),
    ("chat.mentions", Scopes::CHAT_MENTIONS),
    ("chat.read", Scopes::CHAT_READ),
    ("chat.write", Scopes::CHAT_WRITE),
];

pub fn scope(name: &str) -> Option<Scopes> {
    SCOPES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

pub fn scope_names(scopes: Scopes) -> Vec<&'static str> {
    SCOPES
        .iter()
        .filter(|(_, s)| scopes.contains(*s))
        .map(|(n, _)| *n)
        .collect()
}

fn id(id: &UserId) -> String {
    hex(&id.0)
}

fn user(u: &User) -> Value {
    json!({"id": id(&u.id), "name": u.name, "channel": u.channel.0, "bot": u.bot})
}

fn server(s: &ServerInfo) -> Value {
    let channels: Vec<Value> = s
        .channels
        .iter()
        .map(|c| json!({"id": c.id.0, "name": c.name}))
        .collect();
    json!({"name": s.name, "channels": channels})
}

/// The first line each plugin gets, again after each reconnect: the whole
/// state it may keep.
pub fn hello(me: &UserId, name: &str, grant: Scopes, s: &ServerInfo, users: &[User]) -> Value {
    let users: Vec<Value> = users.iter().map(user).collect();
    json!({
        "t": "hello",
        "api": API,
        "me": {"id": id(me), "name": name},
        "scopes": scope_names(grant),
        "gates": [],
        "server": server(s),
        "users": users,
    })
}

fn chat(channel: ChannelId, c: &Chat, me: &UserId) -> Value {
    let mentions: Vec<Value> = c
        .mentions
        .iter()
        .map(|m| json!({"user": id(&m.user), "start": m.start, "end": m.end}))
        .collect();
    json!({
        "t": "chat",
        "channel": channel.0,
        "seq": c.seq,
        "at": c.at,
        "from": {"id": id(&c.from), "name": c.name, "bot": c.bot},
        "text": c.text,
        "mentions": mentions,
        "mentions_me": c.mentions.iter().any(|m| m.user == *me),
    })
}

/// The line of an event that needs no state of the runner's; `None` for
/// the ones the runner answers itself (`Welcome`, `Online`, `Done`,
/// `Denied`, `Pong`, `Closed`).
pub fn event(event: &ExtEvent, me: &UserId) -> Option<Value> {
    Some(match event {
        ExtEvent::Joined(u) => json!({"t": "joined", "user": user(u)}),
        ExtEvent::Left(u) => json!({"t": "left", "id": id(u)}),
        ExtEvent::Moved { id: u, channel } => {
            json!({"t": "moved", "id": id(u), "channel": channel.0})
        }
        ExtEvent::Renamed { id: u, name } => json!({"t": "renamed", "id": id(u), "name": name}),
        ExtEvent::Server(s) => {
            let mut line = server(s);
            line["t"] = "server".into();
            line
        }
        ExtEvent::Chat { channel, chat: c } => chat(*channel, c, me),
        ExtEvent::Granted(scopes) => json!({"t": "granted", "scopes": scope_names(*scopes)}),
        ExtEvent::Welcome { .. }
        | ExtEvent::Online(_)
        | ExtEvent::Done { .. }
        | ExtEvent::Denied { .. }
        | ExtEvent::Pong
        | ExtEvent::Closed(_) => return None,
    })
}

/// `seq` names the message a `say` stored.
pub fn done(re: u64, seq: Option<u64>) -> Value {
    match seq {
        Some(seq) => json!({"t": "done", "re": re, "seq": seq}),
        None => json!({"t": "done", "re": re}),
    }
}

pub fn denied(re: u64, why: &str) -> Value {
    json!({"t": "denied", "re": re, "why": why})
}

/// `NoScope` reads `no_scope`: the wire name in snake case, so a value a
/// later server adds reads without a change here.
pub fn why(denied: Denied) -> String {
    let mut out = String::new();
    for c in format!("{denied:?}").chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// What a plugin asks for. `re`, when given, comes back in the action's
/// `done` or `denied`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Say {
        re: Option<u64>,
        channel: ChannelId,
        text: String,
        mentions: Vec<Mention>,
    },
    Move {
        re: Option<u64>,
        channel: ChannelId,
    },
}

impl Action {
    pub fn re(&self) -> Option<u64> {
        match self {
            Self::Say { re, .. } | Self::Move { re, .. } => *re,
        }
    }
}

/// One line from a plugin, read.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Act(Action),
    /// A `t` this API does not have.
    Unknown,
    /// Not an action the server would take. The runner answers `re`, when
    /// it can read one, with `denied` and `why` `invalid`, so no line can
    /// make the server close the link.
    Invalid {
        re: Option<u64>,
        why: String,
    },
}

#[derive(Deserialize)]
struct Say {
    re: Option<u64>,
    channel: u32,
    text: String,
    #[serde(default)]
    mentions: Vec<SayMention>,
}

#[derive(Deserialize)]
struct SayMention {
    user: String,
    start: u16,
    end: u16,
}

#[derive(Deserialize)]
struct Move {
    re: Option<u64>,
    channel: u32,
}

pub fn action(line: &str) -> Line {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Line::Invalid {
                re: None,
                why: format!("not JSON: {e}"),
            };
        }
    };
    let re = value.get("re").and_then(Value::as_u64);
    let invalid = |why: String| Line::Invalid { re, why };
    let Some(t) = value.get("t").and_then(Value::as_str) else {
        return invalid("no \"t\"".into());
    };
    match t {
        "say" => {
            let say: Say = match serde_json::from_value(value) {
                Ok(s) => s,
                Err(e) => return invalid(format!("say: {e}")),
            };
            let mut mentions = Vec::with_capacity(say.mentions.len());
            for m in say.mentions {
                let Some(user) = parse_key(&m.user) else {
                    return invalid(format!("say: mention of {:?}, not 64 hex digits", m.user));
                };
                mentions.push(Mention {
                    user: UserId(user),
                    start: m.start,
                    end: m.end,
                });
            }
            if !valid_say(&say.text, false, None) {
                return invalid(
                    "say: the text is empty, too long, or has control characters".into(),
                );
            }
            if !valid_mentions(&say.text, &mentions) {
                return invalid("say: a mention does not span an @ and a name of the text".into());
            }
            Line::Act(Action::Say {
                re: say.re,
                channel: ChannelId(say.channel),
                text: say.text,
                mentions,
            })
        }
        "move" => match serde_json::from_value::<Move>(value) {
            Ok(m) => Line::Act(Action::Move {
                re: m.re,
                channel: ChannelId(m.channel),
            }),
            Err(e) => invalid(format!("move: {e}")),
        },
        _ => Line::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use howl_proto::{ChannelInfo, Color, SayId, VoiceId, VoiceState};

    use super::*;

    fn uid(b: u8) -> UserId {
        UserId([b; 32])
    }

    fn a_user(b: u8, name: &str, bot: bool) -> User {
        User {
            id: uid(b),
            name: name.into(),
            voice: VoiceId(0),
            channel: ChannelId(1),
            state: VoiceState::default(),
            avatar: None,
            admin: false,
            color: Color::of(&[b; 32]),
            silenced: false,
            bot,
        }
    }

    fn info() -> ServerInfo {
        ServerInfo {
            name: Some("自习室".into()),
            icon: None,
            channels: vec![ChannelInfo::new(ChannelId(1), "Lobby")],
            relay_bitrate: 0,
            relay_ceiling: 0,
            open: false,
            max_file: None,
        }
    }

    fn ann_says(text: &str, mentions: Vec<Mention>) -> ExtEvent {
        ExtEvent::Chat {
            channel: ChannelId(1),
            chat: Chat {
                seq: 7,
                from: uid(2),
                say_id: SayId([0; 6]),
                name: "阿青".into(),
                color: Color::of(&[2; 32]),
                at: 1_766_000_000_123,
                text: text.into(),
                mentions,
                image: None,
                file: None,
                bot: false,
            },
        }
    }

    #[test]
    fn hello_holds_the_whole_state() {
        let users = [a_user(1, "骰子", true), a_user(2, "阿青", false)];
        let grant = Scopes::PRESENCE | Scopes::CHAT_WRITE;
        let line = hello(&uid(1), "骰子", grant, &info(), &users);
        assert_eq!(
            line,
            json!({
                "t": "hello", "api": 1,
                "me": {"id": "01".repeat(32), "name": "骰子"},
                "scopes": ["presence", "chat.write"], "gates": [],
                "server": {"name": "自习室", "channels": [{"id": 1, "name": "Lobby"}]},
                "users": [
                    {"id": "01".repeat(32), "name": "骰子", "channel": 1, "bot": true},
                    {"id": "02".repeat(32), "name": "阿青", "channel": 1, "bot": false},
                ],
            })
        );
    }

    #[test]
    fn each_event_reads_as_one_line() {
        let me = uid(1);
        let mention = Mention {
            user: me,
            start: 0,
            end: 7,
        };
        let cases = [
            (
                ann_says("@骰子 来一个", vec![mention]),
                json!({
                    "t": "chat", "channel": 1, "seq": 7, "at": 1_766_000_000_123u64,
                    "from": {"id": "02".repeat(32), "name": "阿青", "bot": false},
                    "text": "@骰子 来一个",
                    "mentions": [{"user": "01".repeat(32), "start": 0, "end": 7}],
                    "mentions_me": true,
                }),
            ),
            (
                ExtEvent::Joined(a_user(2, "阿青", false)),
                json!({"t": "joined", "user": {"id": "02".repeat(32), "name": "阿青", "channel": 1, "bot": false}}),
            ),
            (
                ExtEvent::Left(uid(2)),
                json!({"t": "left", "id": "02".repeat(32)}),
            ),
            (
                ExtEvent::Moved {
                    id: uid(2),
                    channel: ChannelId(3),
                },
                json!({"t": "moved", "id": "02".repeat(32), "channel": 3}),
            ),
            (
                ExtEvent::Renamed {
                    id: uid(2),
                    name: "青".into(),
                },
                json!({"t": "renamed", "id": "02".repeat(32), "name": "青"}),
            ),
            (
                ExtEvent::Server(info()),
                json!({"t": "server", "name": "自习室", "channels": [{"id": 1, "name": "Lobby"}]}),
            ),
            (
                ExtEvent::Granted(Scopes::CHAT_MENTIONS | Scopes::CHAT_READ),
                json!({"t": "granted", "scopes": ["chat.mentions", "chat.read"]}),
            ),
        ];
        for (event, line) in cases {
            assert_eq!(super::event(&event, &me), Some(line));
        }
        let other = ann_says("hi", Vec::new());
        assert_eq!(super::event(&other, &me).unwrap()["mentions_me"], false);
        for answered in [
            ExtEvent::Pong,
            ExtEvent::Done { re: 1, seq: None },
            ExtEvent::Online(Vec::new()),
        ] {
            assert_eq!(super::event(&answered, &me), None);
        }
    }

    #[test]
    fn answers_carry_the_plugins_re() {
        assert_eq!(done(4, Some(9)), json!({"t": "done", "re": 4, "seq": 9}));
        assert_eq!(done(4, None), json!({"t": "done", "re": 4}));
        assert_eq!(
            denied(5, &why(Denied::NoScope)),
            json!({"t": "denied", "re": 5, "why": "no_scope"})
        );
        assert_eq!(why(Denied::NoChannel), "no_channel");
        assert_eq!(why(Denied::NotAdmin), "not_admin");
    }

    #[test]
    fn each_action_line_reads() {
        let me = "01".repeat(32);
        let say = format!(
            r#"{{"t":"say","re":1,"channel":2,"text":"@阿青 🎲 4","mentions":[{{"user":"{me}","start":0,"end":7}}],"extra":true}}"#
        );
        assert_eq!(
            action(&say),
            Line::Act(Action::Say {
                re: Some(1),
                channel: ChannelId(2),
                text: "@阿青 🎲 4".into(),
                mentions: vec![Mention {
                    user: uid(1),
                    start: 0,
                    end: 7
                }],
            })
        );
        assert_eq!(
            action(r#"{"t":"say","channel":1,"text":"hi"}"#),
            Line::Act(Action::Say {
                re: None,
                channel: ChannelId(1),
                text: "hi".into(),
                mentions: Vec::new(),
            })
        );
        assert_eq!(
            action(r#"{"t":"move","re":3,"channel":4}"#),
            Line::Act(Action::Move {
                re: Some(3),
                channel: ChannelId(4)
            })
        );
    }

    #[test]
    fn an_unknown_t_is_ignored() {
        assert_eq!(action(r#"{"t":"verdict","id":1}"#), Line::Unknown);
    }

    #[test]
    fn a_bad_line_is_skipped_with_its_re() {
        let bad = |line: &str| match action(line) {
            Line::Invalid { re, .. } => re,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(bad("{not json"), None);
        assert_eq!(bad("[1]"), None);
        assert_eq!(bad(r#"{"re":1}"#), Some(1));
        assert_eq!(bad(r#"{"t":"say","re":2,"channel":1}"#), Some(2));
        assert_eq!(bad(r#"{"t":"say","re":3,"channel":1,"text":" "}"#), Some(3));
        let long = "a".repeat(howl_proto::MAX_CHAT_CHARS + 1);
        assert_eq!(
            bad(&format!(
                r#"{{"t":"say","re":4,"channel":1,"text":"{long}"}}"#
            )),
            Some(4)
        );
        // A mention that spans no `@`: the server would close the link.
        let off = format!(
            r#"{{"t":"say","re":5,"channel":1,"text":"hi @x","mentions":[{{"user":"{}","start":0,"end":2}}]}}"#,
            "01".repeat(32)
        );
        assert_eq!(bad(&off), Some(5));
        let short = r#"{"t":"say","re":6,"channel":1,"text":"@x","mentions":[{"user":"01","start":0,"end":2}]}"#;
        assert_eq!(bad(short), Some(6));
        assert_eq!(bad(r#"{"t":"move","re":7,"channel":-1}"#), Some(7));
    }
}
