//! A server's chat as this client holds it, by channel: each channel's last
//! `RETAIN` messages the server numbered, which the store keeps too, and
//! every message of this user's that it has not. The channel open also
//! holds, in memory alone, the older pages the user asked for.

use std::collections::HashMap;

use howl_proto::{
    ChannelId, ChatFile, ExtensionInfo, Hash, Invoke, MAX_MENTIONS, Mention, Picture, SayId,
    Scopes, invoked,
};

use crate::view::{Color, Delivery, Names, UserId, id_suffix};

/// The numbered lines kept for each channel of each server; older ones go.
/// As many as the Chat block carries in about a millisecond.
const RETAIN: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Given by the client, never used twice.
    pub id: i64,
    /// The server's name for the message, once it has it.
    pub seq: Option<u64>,
    /// The author's name for the message, which each try to send it
    /// carries.
    pub say_id: SayId,
    pub author: UserId,
    /// The author's name and color when they sent it.
    pub name: String,
    pub color: Color,
    /// The server's stamp once sent, this device's clock before.
    pub at: u64,
    pub text: String,
    pub mentions: Vec<Mention>,
    pub image: Option<Picture>,
    pub file: Option<ChatFile>,
    pub delivery: Delivery,
    /// An extension's program said it, as `Chat::bot`.
    pub bot: bool,
    /// The bot command it invokes, as `Chat::command`.
    pub command: Option<Invoke>,
    /// News to this run: it came as `ServerMsg::Chat`, or in a `History`
    /// that caught up after the link dropped; not in the first `History` of
    /// a channel, a page, or from disk.
    pub live: bool,
}

impl Line {
    /// The blobs it names, which the server must store before it goes.
    pub fn blobs(&self) -> Vec<Hash> {
        let picture = self.image.iter().flat_map(|p| [p.full, p.thumb]);
        picture.chain(self.file.as_ref().map(|f| f.hash)).collect()
    }
}

/// Someone this user may mention: a person, or a bot.
#[derive(Clone, Copy, Debug)]
pub struct Person<'a> {
    pub id: UserId,
    pub name: &'a str,
    pub bot: bool,
}

/// The mentions of `people` in `text`, as the sender's client sends them.
/// At each `@`, a name and its suffix, such as "Ann#3f2a", name the one
/// person whose id it is, before any longer name that starts so. Else the
/// longest name that follows names everyone who has it, but a bot only
/// when no person has it: a bot never gets a mention meant for a person.
/// An `@` before no name names no one. At most `MAX_MENTIONS`, the first
/// ones.
pub fn mentions(text: &str, people: &[Person]) -> Vec<Mention> {
    let mut names: Vec<&str> = people.iter().map(|p| p.name).collect();
    names.retain(|n| !n.is_empty());
    names.sort_unstable();
    names.dedup();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(i) = text[at..].find('@') {
        let start = at + i;
        let after = &text[start + 1..];
        at = start + 1;
        let suffixed = |p: &&Person| {
            !p.name.is_empty()
                && after.starts_with(p.name)
                && after[p.name.len()..].starts_with(&id_suffix(p.id))
        };
        let picked = (people.iter().filter(suffixed)).max_by_key(|p| (!p.bot, p.name.len()));
        let (ids, len): (Vec<_>, _) = match picked {
            Some(p) => (vec![p.id], p.name.len() + id_suffix(p.id).len()),
            None => {
                let Some(name) = names.iter().find(|n| after.starts_with(**n)) else {
                    continue;
                };
                let holders: Vec<_> = people.iter().filter(|p| p.name == *name).collect();
                let person = holders.iter().any(|p| !p.bot);
                let named = holders.iter().filter(|p| !(person && p.bot));
                (named.map(|p| p.id).collect(), name.len())
            }
        };
        let end = start + 1 + len;
        let (Ok(start16), Ok(end16)) = (u16::try_from(start), u16::try_from(end)) else {
            break;
        };
        for user in ids {
            found.push(Mention {
                user,
                start: start16,
                end: end16,
            });
        }
        at = end;
    }
    found.truncate(MAX_MENTIONS);
    found
}

/// The mention of `id` that `mentions` resolves to `id` alone among
/// `people`: "@" and their name, with their suffix when someone else has
/// the same name, as `Names` compares names, when a longer name starts
/// with theirs and a space, or when the name alone names someone else
/// too. `None` when `id` is not in `people`, or when no text
/// names it alone: a bot whose name spells a person's name and suffix.
pub fn mention_text(id: UserId, people: &[Person]) -> Option<String> {
    let person = people.iter().find(|p| p.id == id)?;
    let alone = |text: &String| {
        // A space ends the name, as the field holds it once picked.
        let found = mentions(&format!("{text} "), people);
        found.len() == 1 && found[0].user == id
    };
    let names = Names::of(people.iter().map(|p| (p.id, p.name)));
    let plain = format!("@{}", person.name);
    let suffixed = plain.clone() + &id_suffix(id);
    // A longer name that starts with this one and a space, as "Ann Lee"
    // after "Ann", would take the plain mention once the user writes on.
    let longer = format!("{} ", person.name);
    let shared = names.suffix(id, person.name).is_some()
        || people
            .iter()
            .any(|p| p.id != id && p.name.starts_with(&longer));
    let plain = (!shared).then_some(plain);
    plain.into_iter().chain([suffixed]).find(alone)
}

/// Whether bot `b` hears its commands now: it is online, and its grant
/// within what it wants holds `CHAT_COMMANDS`.
pub fn hears_commands(b: &ExtensionInfo) -> bool {
    b.online && (b.grant & b.wants).contains(Scopes::CHAT_COMMANDS)
}

/// The command of a bot's that `text` invokes, by the name `invoked`
/// gives: `picked`, the one the user picked, while it has that name; else
/// the one bot that `hears_commands` and declares the name. `None` when no
/// bot or several do, so the user picks one.
pub fn command(text: &str, picked: Option<Invoke>, bots: &[ExtensionInfo]) -> Option<Invoke> {
    let (name, _) = invoked(text)?;
    if let Some(picked) = picked.filter(|p| p.name == name) {
        return Some(picked);
    }
    let hears = |b: &&ExtensionInfo| hears_commands(b) && b.commands.iter().any(|c| c.name == name);
    let mut owners = bots.iter().filter(hears);
    match (owners.next(), owners.next()) {
        (Some(bot), None) => Some(Invoke {
            bot: bot.id,
            name: name.into(),
        }),
        _ => None,
    }
}

#[derive(Default)]
struct Channel {
    /// The window the store keeps. In time order.
    lines: Vec<Line>,
    /// Numbered lines older than every numbered one in `lines`, in memory
    /// alone; only the open channel has any. In time order.
    older: Vec<Line>,
    /// The lines held reach the channel's first message.
    start: bool,
}

impl Channel {
    fn all(&self) -> impl Iterator<Item = &Line> {
        self.older.iter().chain(&self.lines)
    }
}

/// What `Chats::add` did with a line.
pub struct Added {
    /// The line is in the window the store keeps.
    pub kept: bool,
    /// The lines not in that window now, which the store must not keep:
    /// those that left it, and the line itself when it did not stay, as a
    /// failed line of the store's that a page confirms.
    pub gone: Vec<i64>,
}

#[derive(Default)]
pub struct Chats {
    channels: HashMap<ChannelId, Channel>,
    /// The channel whose chat the user sees, which alone keeps older pages.
    open: Option<ChannelId>,
}

/// Puts the line in time order. Lines of one millisecond go in the
/// server's order, as a page comes after the newer lines it precedes.
fn insert(lines: &mut Vec<Line>, line: Line) {
    let order = |l: &Line| (l.at, l.seq.unwrap_or(u64::MAX), l.id);
    let at = lines.partition_point(|l| order(l) <= order(&line));
    lines.insert(at, line);
}

impl Chats {
    /// Oldest first.
    pub fn lines(&self, channel: ChannelId) -> impl Iterator<Item = &Line> {
        self.channels
            .get(&channel)
            .into_iter()
            .flat_map(Channel::all)
    }

    /// Opens `channel`, and drops the older pages of every other one.
    pub fn open(&mut self, channel: Option<ChannelId>) {
        self.open = channel;
        for (id, c) in &mut self.channels {
            if Some(*id) != channel && !c.older.is_empty() {
                c.older.clear();
                c.start = false;
            }
        }
    }

    pub fn is_open(&self, channel: ChannelId) -> bool {
        self.open == Some(channel)
    }

    /// Puts the line in time order. Only the newest `RETAIN` numbered lines
    /// stay in the window, by seq, as the server's clock may step back; a
    /// line not numbered yet stays there too: one sending until its echo
    /// finds it, one failed until the user resends or discards it. A line
    /// that leaves the window goes to the older pages of the open channel
    /// when it is one, or would leave a gap between them and the window.
    pub fn add(&mut self, channel: ChannelId, line: Line) -> Added {
        let open = self.open == Some(channel);
        let c = self.channels.entry(channel).or_default();
        let id = line.id;
        insert(&mut c.lines, line);
        let mut added = Added {
            kept: true,
            gone: Vec::new(),
        };
        while c.lines.iter().filter(|l| l.seq.is_some()).count() > RETAIN {
            let oldest = (c.lines.iter().enumerate())
                .filter_map(|(i, l)| Some((l.seq?, i)))
                .min();
            let out = c.lines.remove(oldest.unwrap().1);
            added.kept &= out.id != id;
            added.gone.push(out.id);
            if open && (out.id == id || !c.older.is_empty()) {
                insert(&mut c.older, out);
            } else {
                c.start = false;
            }
        }
        added
    }

    /// The oldest seq the channel holds.
    pub fn oldest(&self, channel: ChannelId) -> Option<u64> {
        self.lines(channel).filter_map(|l| l.seq).min()
    }

    /// The newest seq the channel holds.
    pub fn newest(&self, channel: ChannelId) -> Option<u64> {
        self.lines(channel).filter_map(|l| l.seq).max()
    }

    pub fn start(&self, channel: ChannelId) -> bool {
        self.channels.get(&channel).is_some_and(|c| c.start)
    }

    /// The lines held reach the channel's first message.
    pub fn reached_start(&mut self, channel: ChannelId) {
        self.channels.entry(channel).or_default().start = true;
    }

    /// Drops the numbered lines older than `seq`, and returns the ids of
    /// those in the window: lines that may not adjoin the newer ones.
    pub fn cut(&mut self, channel: ChannelId, seq: u64) -> Vec<i64> {
        let Some(c) = self.channels.get_mut(&channel) else {
            return Vec::new();
        };
        let before = |l: &Line| l.seq.is_some_and(|s| s < seq);
        c.older.clear();
        c.start = false;
        let gone = c.lines.iter().filter(|l| before(l)).map(|l| l.id).collect();
        c.lines.retain(|l| !before(l));
        gone
    }

    /// The line of the server's message `seq`, in whichever channel.
    pub fn numbered(&self, seq: u64) -> Option<&Line> {
        self.all().map(|(_, l)| l).find(|l| l.seq == Some(seq))
    }

    /// This user's line `say_id` that the server has not numbered yet:
    /// every other user's line comes numbered.
    pub fn unsent(&self, say_id: SayId) -> Option<&Line> {
        (self.all().map(|(_, l)| l)).find(|l| l.seq.is_none() && l.say_id == say_id)
    }

    /// Takes the line out of whichever channel holds it.
    pub fn take(&mut self, id: i64) -> Option<(ChannelId, Line)> {
        self.channels.iter_mut().find_map(|(channel, c)| {
            let lines = [&mut c.older, &mut c.lines].into_iter();
            let line = lines
                .into_iter()
                .find_map(|lines| Some(lines.remove(lines.iter().position(|l| l.id == id)?)))?;
            Some((*channel, line))
        })
    }

    /// Every line of every channel, with its channel.
    pub fn all(&self) -> impl Iterator<Item = (ChannelId, &Line)> {
        (self.channels.iter()).flat_map(|(id, c)| c.all().map(move |l| (*id, l)))
    }

    /// Drops each channel `keep` refuses, and returns the ids of its lines
    /// in the window.
    pub fn retain(&mut self, keep: impl Fn(ChannelId) -> bool) -> Vec<i64> {
        let mut gone = Vec::new();
        self.channels.retain(|channel, c| {
            let kept = keep(*channel);
            if !kept {
                gone.extend(c.lines.iter().map(|l| l.id));
            }
            kept
        });
        gone
    }

    pub fn find(&self, id: i64) -> Option<(ChannelId, &Line)> {
        self.all().find(|(_, l)| l.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(user: u8, start: u16, end: u16) -> Mention {
        Mention {
            user: UserId([user; 32]),
            start,
            end,
        }
    }

    #[test]
    fn a_mention_is_the_longest_name_after_an_at() {
        let people = [person(1, "林舟"), person(2, "阿岚"), person(3, "阿岚岚")];
        assert_eq!(mentions("@林舟 八点", &people), [at(1, 0, 7)]);
        assert_eq!(
            mentions("问@阿岚岚和@阿岚", &people),
            [at(3, 3, 13), at(2, 16, 23)]
        );
        assert_eq!(mentions("a@b @ @@", &people), []);
        assert_eq!(mentions("@林舟", &[]), [], "no one to name");
        let many = "@林舟 ".repeat(MAX_MENTIONS + 1);
        assert_eq!(mentions(&many, &people).len(), MAX_MENTIONS);
    }

    /// A name two people share names both, unless the text gives the
    /// suffix that tells one from the other.
    #[test]
    fn a_shared_name_names_each_holder_or_the_one_its_suffix_names() {
        let other = UserId([0x2a; 32]);
        let people = [person(0x3f, "Ann"), person(0x2a, "Ann")];
        let both = mentions("hi @Ann", &people);
        assert_eq!(both.len(), 2);
        assert!(both.iter().all(|m| (m.start, m.end) == (3, 7)));
        let one = format!("hi @Ann{} ok", id_suffix(other));
        assert_eq!(
            mentions(&one, &people),
            [Mention {
                user: other,
                start: 3,
                end: 12
            }]
        );
        assert!(howl_proto::valid_mentions(&one, &mentions(&one, &people)));
        assert!(howl_proto::valid_mentions("hi @Ann", &both));
    }

    /// A bot never gets a mention meant for a person: a name with a
    /// person's suffix names that person first, even when a bot's longer
    /// name spells it out, and a name a person and a bot share names the
    /// person alone.
    #[test]
    fn a_bot_gets_no_mention_meant_for_a_person() {
        let ann = person(0x3f, "Ann");
        let suffixed = format!("Ann{}", id_suffix(ann.id));
        let posing = Person {
            bot: true,
            ..person(9, &suffixed)
        };
        let twin = Person {
            bot: true,
            ..person(8, "Ann")
        };
        let people = [ann, posing, twin];
        let text = format!("hi @{suffixed}");
        assert_eq!(
            mentions(&text, &people),
            [Mention {
                user: ann.id,
                start: 3,
                end: 12
            }]
        );
        let users = |text: &str| mentions(text, &people).into_iter().map(|m| m.user);
        assert!(users("hi @Ann").eq([ann.id]), "the person alone");
        let dice = Person {
            bot: true,
            ..person(7, "Dice")
        };
        assert!(
            mentions("@Dice", &[ann, dice])
                .iter()
                .all(|m| m.user == dice.id)
        );
    }

    /// The text that mentions one person names them alone: their name
    /// while no one else has it, else with their suffix too, as the
    /// members show it; a person and a bot of one name each get their
    /// suffix. A bot posing as a person's suffixed name has none.
    #[test]
    fn a_mention_text_names_its_person_alone() {
        let ann = person(0x3f, "Ann");
        let anne = person(0x10, "Anne");
        let twin = person(0x2a, "Ann");
        let bot = Person {
            bot: true,
            ..person(8, "Ann")
        };
        let suffixed = format!("Ann{}", id_suffix(ann.id));
        let posing = Person {
            bot: true,
            ..person(9, &suffixed)
        };
        let text = |id: u8, people: &[Person]| mention_text(UserId([id; 32]), people);
        assert_eq!(text(0x3f, &[ann, anne]).as_deref(), Some("@Ann"));
        assert_eq!(text(0x10, &[ann, anne]).as_deref(), Some("@Anne"));
        assert_eq!(text(0x3f, &[ann, twin]).as_deref(), Some("@Ann#3f3f"));
        assert_eq!(text(0x3f, &[ann, bot]).as_deref(), Some("@Ann#3f3f"));
        assert_eq!(text(8, &[ann, bot]).as_deref(), Some("@Ann#0808"));
        let composed = person(4, "Jos\u{e9}");
        let decomposed = person(5, "Jose\u{301}");
        let both = [composed, decomposed];
        assert_eq!(
            text(4, &both).as_deref(),
            Some("@Jos\u{e9}#0404"),
            "as shown"
        );
        assert_eq!(text(9, &[ann, posing]), None);
        let lee = person(0x11, "Ann Lee");
        assert_eq!(
            text(0x3f, &[ann, lee]).as_deref(),
            Some("@Ann#3f3f"),
            "a longer name goes on with a space"
        );
        let written = "@Ann#3f3f Lee, here";
        assert_eq!(mentions(written, &[ann, lee])[0].user, ann.id);
        assert_eq!(text(0x11, &[ann, lee]).as_deref(), Some("@Ann Lee"));
        assert_eq!(text(7, &[ann]), None, "not among the people");
    }

    fn person(n: u8, name: &str) -> Person<'_> {
        Person {
            id: UserId([n; 32]),
            name,
            bot: false,
        }
    }

    fn bot(n: u8, grant: Scopes, online: bool, commands: &[&str]) -> ExtensionInfo {
        let commands = (commands.iter())
            .map(|c| howl_proto::Command {
                name: (*c).into(),
                args: String::new(),
                about: String::new(),
            })
            .collect();
        ExtensionInfo {
            id: UserId([n; 32]),
            name: format!("bot{n}"),
            avatar: None,
            version: "1".into(),
            wants: Scopes::ALL,
            grant,
            decided: Scopes::ALL,
            enabled: true,
            online,
            by: None,
            at: 0,
            new_name: None,
            about: String::new(),
            commands,
        }
    }

    /// A typed command goes to its one bot online that may hear it: none
    /// or two such bots leave the choice to the user.
    #[test]
    fn a_command_resolves_to_its_one_bot() {
        let hears = Scopes::CHAT_COMMANDS;
        let dice = bot(1, hears, true, &["roll", "flip"]);
        let to =
            |text: &str, bots: &[ExtensionInfo]| command(text, None, bots).map(|i| (i.bot, i.name));
        let roll = Some((dice.id, "roll".to_owned()));
        assert_eq!(to("/roll 2d20", std::slice::from_ref(&dice)), roll);
        assert_eq!(to("/roll", std::slice::from_ref(&dice)), roll);
        assert_eq!(
            to("/flip\nnow", std::slice::from_ref(&dice)),
            Some((dice.id, "flip".into()))
        );
        for text in ["roll", "/rolls", "/roll2d20", " /roll", "/", "hi /roll"] {
            assert_eq!(to(text, std::slice::from_ref(&dice)), None, "{text}");
        }
        let unheard = bot(2, Scopes::CHAT_WRITE, true, &["roll"]);
        let offline = bot(3, hears, false, &["roll"]);
        assert_eq!(to("/roll", &[dice.clone(), unheard, offline]), roll);
        let wants_less = ExtensionInfo {
            wants: Scopes::CHAT_WRITE,
            ..bot(4, hears, true, &["roll"])
        };
        assert_eq!(to("/roll", &[dice.clone(), wants_less]), roll);
        assert_eq!(to("/roll", &[]), None);
        let twin = bot(5, hears, true, &["roll"]);
        assert_eq!(
            to("/roll", &[dice.clone(), twin.clone()]),
            None,
            "two bots: the user picks"
        );
        let picked = Invoke {
            bot: twin.id,
            name: "roll".into(),
        };
        let both = [dice.clone(), twin];
        let with = |text| command(text, Some(picked.clone()), &both);
        assert_eq!(with("/roll 2d20"), Some(picked.clone()), "the one picked");
        assert_eq!(with("/rolls"), None, "the text names another");
        assert_eq!(
            with("/flip").map(|i| i.bot),
            Some(dice.id),
            "the typed name"
        );
        assert_eq!(
            to("/flip", &[dice, bot(6, hears, true, &["roll"])]),
            Some((UserId([1; 32]), "flip".into()))
        );
    }
}
