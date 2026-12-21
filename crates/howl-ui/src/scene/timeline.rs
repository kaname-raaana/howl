//! A channel's chat as the rows it shows: its messages and, between them,
//! the gray lines of who came online, went offline, joined or left voice,
//! or changed channel. Presence lines close together merge into one, so a
//! busy evening never floods the chat.

use std::collections::HashSet;

use howl_client::{Channel, ChannelId, Chat, Message, Presence, Spot, UserId};

use super::{GROUP_MS, Head, clock, day_in, local_in};
use crate::language::Word;
use crate::strings;

/// Presence lines further apart than this start a new line.
pub const PRESENCE_GAP_MS: u64 = 10 * 60 * 1000;

/// The most names a presence line shows for one thing done; past them it
/// says how many did it.
const NAMES_SHOWN: usize = 3;

/// One row of a channel's chat, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "most rows are messages: a box would add an allocation to each and save nothing"
)]
pub enum ChatRow {
    Message(Head, Message),
    Presence(PresenceLine),
}

/// What tells rows apart while a list shows them: a message keeps its id
/// from sending to sent, and a presence line the seq of its first event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Message(i64),
    Presence(u64),
}

impl ChatRow {
    pub fn key(&self) -> RowKey {
        match self {
            ChatRow::Message(_, m) => RowKey::Message(m.id),
            ChatRow::Presence(p) => RowKey::Presence(p.seq),
        }
    }

    /// The day over the row, where a new day starts.
    pub fn day(&self) -> Option<&str> {
        match self {
            ChatRow::Message(head, _) => head.day.as_deref(),
            ChatRow::Presence(p) => p.day.as_deref(),
        }
    }
}

/// Who came and went in one run of presence events: of one channel, on
/// one day, with no message between them and at most `PRESENCE_GAP_MS`
/// between neighbours. Each person shows only the change from the run's
/// start to its end. It is never unread and never a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceLine {
    /// The day over it, where a new day starts.
    pub day: Option<String>,
    /// The seq of its first event.
    pub seq: u64,
    pub mark: PresenceMark,
    /// What it says: the people in one ink, the words in another, a
    /// channel's name in a third.
    pub runs: Vec<PresenceRun>,
    /// The time of its newest event.
    pub at_ms: u64,
    /// Each event, oldest first, with its own time: what a hover or a long
    /// press lists.
    pub events: Vec<PresenceEvent>,
}

impl PresenceLine {
    /// What it says, then its time, as a screen reader hears it.
    pub fn label(&self) -> String {
        strings::spoken(&[&words(&self.runs), &clock(self.at_ms)])
    }
}

/// One event of a presence line: who did what, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub runs: Vec<PresenceRun>,
}

impl PresenceEvent {
    /// Its time, then what happened, as one line of a menu.
    pub fn line(&self) -> String {
        format!("{} {}", clock(self.at_ms), words(&self.runs))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceRun {
    pub text: String,
    pub ink: PresenceInk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceInk {
    /// The people: bold, a step stronger than the words.
    Name,
    /// What they did: the faintest ink.
    Word,
    /// A channel's name: the people's ink, regular weight.
    Place,
}

/// The icon of a presence line: everyone came, everyone went, or some of
/// each. Gray, never red: no one is told to act on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresenceMark {
    Came,
    Went,
    Both,
}

impl PresenceMark {
    pub fn icon(self) -> &'static str {
        match self {
            PresenceMark::Came => "log-in",
            PresenceMark::Went => "log-out",
            PresenceMark::Both => "arrow-left-right",
        }
    }
}

/// The chat's rows: `chat`'s messages and presence lines in the server's
/// order, a presence line for each run of events, and over each row the
/// day where a new one starts. `channels` name the channels events
/// name. Each day is named once, though a clock that was wrong puts an
/// older day after a newer one.
pub fn chat_rows(chat: &Chat, channels: &[Channel]) -> Vec<ChatRow> {
    chat_rows_in(chat, channels, &jiff::tz::TimeZone::system())
}

/// A row of the chat in the order it shows.
#[derive(Clone, Copy)]
enum Item<'a> {
    Said(&'a Message),
    Came(&'a Presence),
}

fn chat_rows_in(chat: &Chat, channels: &[Channel], zone: &jiff::tz::TimeZone) -> Vec<ChatRow> {
    let date = |ms| local_in(ms, zone.clone()).map(|at| at.date());
    let mut named = HashSet::new();
    let mut rows = Vec::new();
    // The message right above, for its name line.
    let mut above: Option<(&Message, Option<jiff::civil::Date>)> = None;
    let mut run: Vec<&Presence> = Vec::new();
    let flush = |run: &mut Vec<&Presence>, rows: &mut Vec<ChatRow>, named: &mut HashSet<_>| {
        let Some(first) = run.first() else {
            return;
        };
        let d = date(first.at);
        let day = named.insert(d).then(|| day_in(first.at, zone.clone()));
        rows.extend(line(chat.channel, run, channels, day).map(ChatRow::Presence));
        run.clear();
    };
    for item in in_order(&chat.messages, &chat.events) {
        match item {
            Item::Came(e) => {
                let joins = run.last().is_some_and(|last| {
                    date(last.at) == date(e.at) && e.at.abs_diff(last.at) <= PRESENCE_GAP_MS
                });
                if !joins {
                    flush(&mut run, &mut rows, &mut named);
                }
                run.push(e);
                above = None;
            }
            Item::Said(m) => {
                flush(&mut run, &mut rows, &mut named);
                let d = date(m.at_ms);
                let author = match above {
                    Some((p, pd)) if pd == d => {
                        p.author != m.author || m.at_ms.saturating_sub(p.at_ms) >= GROUP_MS
                    }
                    _ => true,
                };
                above = Some((m, d));
                let head = Head {
                    day: named.insert(d).then(|| day_in(m.at_ms, zone.clone())),
                    author,
                };
                rows.push(ChatRow::Message(head, m.clone()));
            }
        }
    }
    flush(&mut run, &mut rows, &mut named);
    rows
}

/// Messages and events in one order: the server's numbers where both have
/// one; a message not yet sent has none, so its time places it.
fn in_order<'a>(messages: &'a [Message], events: &'a [Presence]) -> Vec<Item<'a>> {
    let mut out = Vec::with_capacity(messages.len() + events.len());
    let (mut m, mut e) = (messages.iter().peekable(), events.iter().peekable());
    loop {
        let event_first = match (m.peek(), e.peek()) {
            (Some(said), Some(came)) => match said.seq {
                Some(seq) => came.seq < seq,
                None => came.at <= said.at_ms,
            },
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => return out,
        };
        out.push(match event_first {
            true => Item::Came(e.next().unwrap()),
            false => Item::Said(m.next().unwrap()),
        });
    }
}

/// Where a person is, as `here`'s chat sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Off,
    Here { voice: bool },
    Away(ChannelId),
}

fn place(spot: Option<Spot>, here: ChannelId) -> Place {
    match spot {
        None => Place::Off,
        Some(s) if s.channel == here => Place::Here { voice: s.voice },
        Some(s) => Place::Away(s.channel),
    }
}

/// What a person did, from where they were to where they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Online {
        voice: bool,
    },
    JoinedVoice,
    LeftVoice,
    Offline,
    MovedIn(ChannelId),
    MovedOut(ChannelId),
    /// Came, then went: each side `None` for offline, else the channel.
    CameWent(Option<ChannelId>, Option<ChannelId>),
}

/// The change from `from` to `to`; none when they are the same: a person
/// back where they were, such as one who went offline and came back.
fn change(from: Place, to: Place) -> Option<Change> {
    let elsewhere = |p| match p {
        Place::Away(c) => Some(c),
        _ => None,
    };
    Some(match (from, to) {
        (Place::Off, Place::Here { voice }) => Change::Online { voice },
        (Place::Here { voice: false }, Place::Here { voice: true }) => Change::JoinedVoice,
        (Place::Here { voice: true }, Place::Here { voice: false }) => Change::LeftVoice,
        (Place::Here { .. }, Place::Off) => Change::Offline,
        (Place::Away(c), Place::Here { .. }) => Change::MovedIn(c),
        (Place::Here { .. }, Place::Away(c)) => Change::MovedOut(c),
        (Place::Here { .. }, Place::Here { .. }) => return None,
        // Every event of this chat touches this channel, so a person who
        // starts and ends elsewhere was here between.
        (from, to) => Change::CameWent(elsewhere(from), elsewhere(to)),
    })
}

impl Change {
    fn mark(self) -> PresenceMark {
        match self {
            Change::Online { .. } | Change::JoinedVoice | Change::MovedIn(_) => PresenceMark::Came,
            Change::LeftVoice | Change::Offline | Change::MovedOut(_) => PresenceMark::Went,
            Change::CameWent(..) => PresenceMark::Both,
        }
    }

    /// The words of the change, a channel's name a run of its own.
    fn runs(self, channels: &[Channel]) -> Vec<PresenceRun> {
        let name = |c: ChannelId| {
            (channels.iter().find(|ch| ch.id == c)).map_or_else(
                || strings::OTHER_CHANNEL.get().to_owned(),
                |ch| ch.name.clone(),
            )
        };
        match self {
            Change::Online { voice: false } => said(strings::WENT_ONLINE, &[]),
            Change::Online { voice: true } => said(strings::WENT_ONLINE_IN_VOICE, &[]),
            Change::JoinedVoice => said(strings::JOINED_VOICE, &[]),
            Change::LeftVoice => said(strings::LEFT_VOICE, &[]),
            Change::Offline => said(strings::WENT_OFFLINE, &[]),
            Change::MovedIn(c) => said(strings::MOVED_IN_FROM, &[name(c)]),
            Change::MovedOut(c) => said(strings::MOVED_OUT_TO, &[name(c)]),
            Change::CameWent(from, to) => {
                let came = match from {
                    None => Change::Online { voice: false },
                    Some(c) => Change::MovedIn(c),
                };
                let went = match to {
                    None => Change::Offline,
                    Some(c) => Change::MovedOut(c),
                };
                let parts = [came.runs(channels), went.runs(channels)];
                filled(strings::CAME_THEN_WENT, parts)
            }
        }
    }
}

/// `word` with each `{}` filled by a channel's name, in order.
fn said(word: Word, places: &[String]) -> Vec<PresenceRun> {
    let parts = places.iter().map(|p| vec![piece(p, PresenceInk::Place)]);
    filled(word, parts)
}

/// `word` with each `{}` filled by the runs of `parts`, in order.
fn filled(word: Word, parts: impl IntoIterator<Item = Vec<PresenceRun>>) -> Vec<PresenceRun> {
    let mut out = Vec::new();
    let mut parts = parts.into_iter();
    for (i, piece) in word.get().split("{}").enumerate() {
        if i > 0 {
            out.extend(parts.next().unwrap_or_default());
        }
        push_word(&mut out, piece);
    }
    out
}

fn piece(text: &str, ink: PresenceInk) -> PresenceRun {
    PresenceRun {
        text: text.to_owned(),
        ink,
    }
}

/// Adds words, joined to the words right before them.
fn push_word(out: &mut Vec<PresenceRun>, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if last.ink == PresenceInk::Word => last.text.push_str(text),
        _ => out.push(piece(text, PresenceInk::Word)),
    }
}

fn words(runs: &[PresenceRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// One person of a run: where they started and ended, and their name as
/// of their newest event.
struct Person<'a> {
    user: UserId,
    name: &'a str,
    from: Option<Spot>,
    to: Option<Spot>,
}

/// The line of `run`, oldest first; none when no one of it ends anywhere
/// other than where they began.
fn line(
    here: ChannelId,
    run: &[&Presence],
    channels: &[Channel],
    day: Option<String>,
) -> Option<PresenceLine> {
    let (first, last) = (run.first()?, run.last()?);
    let mut people: Vec<Person> = Vec::new();
    for e in run {
        match people.iter_mut().find(|p| p.user == e.user) {
            Some(p) => {
                p.to = e.to;
                p.name = &e.name;
            }
            None => people.push(Person {
                user: e.user,
                name: &e.name,
                from: e.from,
                to: e.to,
            }),
        }
    }
    // Each change once, with its people, in the order its first person
    // came into the run.
    let mut parts: Vec<(Change, Vec<&str>)> = Vec::new();
    for p in &people {
        let Some(c) = change(place(p.from, here), place(p.to, here)) else {
            continue;
        };
        match parts.iter_mut().find(|(done, _)| *done == c) {
            Some((_, names)) => names.push(p.name),
            None => parts.push((c, vec![p.name])),
        }
    }
    let marks: HashSet<PresenceMark> = parts.iter().map(|(c, _)| c.mark()).collect();
    let mark = match (marks.len(), marks.iter().next()) {
        (1, Some(&only)) => only,
        (0, _) => return None,
        _ => PresenceMark::Both,
    };
    let mut runs = Vec::new();
    for (i, (c, names)) in parts.iter().enumerate() {
        if i > 0 {
            push_word(&mut runs, strings::THEN_ALSO.get());
        }
        let shown = &names[..names.len().min(NAMES_SHOWN)];
        let (who, then) = strings::presence_people(shown, names.len());
        runs.push(piece(&who, PresenceInk::Name));
        push_word(&mut runs, &then);
        for r in c.runs(channels) {
            match r.ink {
                PresenceInk::Word => push_word(&mut runs, &r.text),
                _ => runs.push(r),
            }
        }
    }
    let events = (run.iter())
        .filter_map(|e| {
            let c = change(place(e.from, here), place(e.to, here))?;
            let mut runs = vec![piece(&e.name, PresenceInk::Name)];
            push_word(&mut runs, " ");
            for r in c.runs(channels) {
                match r.ink {
                    PresenceInk::Word => push_word(&mut runs, &r.text),
                    _ => runs.push(r),
                }
            }
            Some(PresenceEvent {
                seq: e.seq,
                at_ms: e.at,
                runs,
            })
        })
        .collect();
    Some(PresenceLine {
        day,
        seq: first.seq,
        mark,
        runs,
        at_ms: run.iter().map(|e| e.at).max().unwrap_or(last.at),
        events,
    })
}

#[cfg(test)]
mod tests {
    use howl_client::{Older, VoiceQuality};

    use super::*;
    use crate::fixture;

    const LOBBY: ChannelId = ChannelId(1);
    const GAME: ChannelId = ChannelId(2);
    const MIN: u64 = 60_000;
    /// 2025-12-21 20:00 UTC.
    const EVENING: u64 = 1_766_347_200_000;

    fn zone() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }

    fn channels() -> Vec<Channel> {
        [(LOBBY, "大厅"), (GAME, "游戏")]
            .map(|(id, name)| Channel {
                id,
                name: name.into(),
                icon: None,
                quality: VoiceQuality::default(),
                unread: false,
            })
            .into()
    }

    const NAMES: [&str; 6] = ["", "阿青", "老陈", "小林", "阿岚", "阿木"];

    fn spot(channel: ChannelId, voice: bool) -> Option<Spot> {
        Some(Spot { channel, voice })
    }

    fn went(seq: u64, who: u8, at: u64, from: Option<Spot>, to: Option<Spot>) -> Presence {
        Presence {
            seq,
            user: UserId([who; 32]),
            name: NAMES[usize::from(who)].into(),
            color: fixture::color(who),
            at,
            from,
            to,
        }
    }

    fn said(seq: u64, at: u64) -> Message {
        Message {
            at_ms: at,
            ..fixture::message(seq as i64, 9)
        }
    }

    fn rows(messages: Vec<Message>, events: Vec<Presence>) -> Vec<ChatRow> {
        let chat = Chat {
            channel: LOBBY,
            messages,
            events,
            older: Older::Start,
        };
        chat_rows_in(&chat, &channels(), &zone())
    }

    /// Each row as text: a presence line's words, `said` for a message.
    fn texts(rows: &[ChatRow]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                ChatRow::Message(..) => "said".into(),
                ChatRow::Presence(p) => words(&p.runs),
            })
            .collect()
    }

    fn lines(events: Vec<Presence>) -> Vec<String> {
        texts(&rows(Vec::new(), events))
    }

    fn only(events: Vec<Presence>) -> PresenceLine {
        match rows(Vec::new(), events).as_slice() {
            [ChatRow::Presence(p)] => p.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn people_who_do_the_same_share_one_phrase() {
        let p = only(vec![
            went(1, 1, EVENING + 2 * MIN, None, spot(LOBBY, false)),
            went(2, 2, EVENING + 3 * MIN, None, spot(LOBBY, false)),
            went(3, 3, EVENING + 5 * MIN, None, spot(LOBBY, false)),
        ]);
        assert_eq!(words(&p.runs), "阿青、老陈、小林 上线");
        assert_eq!(p.runs[0], piece("阿青、老陈、小林", PresenceInk::Name));
        assert_eq!(
            (p.mark, p.at_ms, p.seq),
            (PresenceMark::Came, EVENING + 5 * MIN, 1)
        );
        assert_eq!(p.events.len(), 3);
        assert_eq!(words(&p.events[1].runs), "老陈 上线");
    }

    #[test]
    fn past_three_people_a_line_says_how_many() {
        let events = (1..=5)
            .map(|n| {
                went(
                    u64::from(n),
                    n,
                    EVENING + u64::from(n) * MIN,
                    None,
                    spot(LOBBY, false),
                )
            })
            .collect();
        assert_eq!(lines(events), ["阿青、老陈、小林等 5 人上线"]);
    }

    #[test]
    fn a_person_who_came_and_went_shows_both() {
        let p = only(vec![
            went(1, 4, EVENING + 10 * MIN, None, spot(LOBBY, false)),
            went(2, 4, EVENING + 11 * MIN, spot(LOBBY, false), None),
        ]);
        assert_eq!(
            (words(&p.runs).as_str(), p.mark),
            ("阿岚 上线后下线", PresenceMark::Both)
        );
        let moved = lines(vec![
            went(1, 4, EVENING, spot(GAME, true), spot(LOBBY, true)),
            went(
                2,
                4,
                EVENING + MIN,
                spot(LOBBY, true),
                spot(ChannelId(9), true),
            ),
        ]);
        assert_eq!(moved, ["阿岚 从 游戏 移入后移至 其他频道"]);
    }

    #[test]
    fn online_then_voice_reads_as_one_phrase() {
        let p = only(vec![
            went(1, 1, EVENING - 2 * MIN, None, spot(LOBBY, false)),
            went(2, 1, EVENING - MIN, spot(LOBBY, false), spot(LOBBY, true)),
        ]);
        assert_eq!(words(&p.runs), "阿青 上线并加入语音");
        assert_eq!(
            p.events.iter().map(|e| words(&e.runs)).collect::<Vec<_>>(),
            ["阿青 上线", "阿青 加入语音"]
        );
    }

    /// A change of channel is a line in each channel's chat, each from
    /// its own side.
    #[test]
    fn a_change_of_channel_reads_from_each_side() {
        let out = only(vec![went(
            1,
            2,
            EVENING,
            spot(LOBBY, true),
            spot(GAME, true),
        )]);
        assert_eq!(words(&out.runs), "老陈 移至 游戏");
        assert_eq!(out.runs[2], piece("游戏", PresenceInk::Place));
        assert_eq!(out.mark, PresenceMark::Went);
        let chat = Chat {
            channel: GAME,
            messages: Vec::new(),
            events: vec![went(2, 2, EVENING, spot(LOBBY, true), spot(GAME, true))],
            older: Older::Start,
        };
        let came = chat_rows_in(&chat, &channels(), &zone());
        assert_eq!(texts(&came), ["老陈 从 大厅 移入"]);
    }

    #[test]
    fn different_phrases_join_in_the_order_people_came() {
        let p = only(vec![
            went(1, 1, EVENING, spot(LOBBY, true), spot(LOBBY, false)),
            went(2, 4, EVENING + 2 * MIN, spot(LOBBY, true), spot(GAME, true)),
        ]);
        assert_eq!(words(&p.runs), "阿青 离开语音，阿岚 移至 游戏");
        assert_eq!(p.mark, PresenceMark::Went);
        let mixed = only(vec![
            went(1, 3, EVENING, None, spot(LOBBY, true)),
            went(2, 4, EVENING + MIN, spot(GAME, false), spot(LOBBY, false)),
            went(3, 1, EVENING + 2 * MIN, spot(LOBBY, false), None),
        ]);
        assert_eq!(
            words(&mixed.runs),
            "小林 上线并加入语音，阿岚 从 游戏 移入，阿青 下线"
        );
        assert_eq!(mixed.mark, PresenceMark::Both);
    }

    #[test]
    fn a_new_day_a_message_or_a_long_gap_starts_a_new_line() {
        let midnight = EVENING + 4 * 60 * MIN;
        let rows = rows(
            vec![said(5, midnight + 30 * MIN)],
            vec![
                went(1, 1, midnight - 2 * MIN, spot(LOBBY, false), None),
                went(2, 4, midnight - MIN, spot(LOBBY, false), None),
                went(3, 2, midnight + 3 * MIN, spot(LOBBY, false), None),
                // 11 minutes on: a line of its own.
                went(4, 1, midnight + 14 * MIN, None, spot(LOBBY, true)),
                // After the message.
                went(6, 3, midnight + 31 * MIN, None, spot(LOBBY, true)),
                went(7, 2, midnight + 32 * MIN, None, spot(LOBBY, true)),
            ],
        );
        assert_eq!(
            texts(&rows),
            [
                "阿青、阿岚 下线",
                "老陈 下线",
                "阿青 上线并加入语音",
                "said",
                "小林、老陈 上线并加入语音",
            ]
        );
        let days: Vec<_> = rows.iter().map(|r| r.day().map(str::to_owned)).collect();
        assert_eq!(
            days,
            [
                Some(day_in(midnight - MIN, zone())),
                Some(day_in(midnight + MIN, zone())),
                None,
                None,
                None,
            ]
        );
        let keys: Vec<_> = rows.iter().map(ChatRow::key).collect();
        assert_eq!(keys[..2], [RowKey::Presence(1), RowKey::Presence(3)]);
        assert_eq!(keys[3], RowKey::Message(5));
    }

    /// Going offline and back is no change: the line leaves the person
    /// out, and a line of no one is not shown.
    #[test]
    fn a_person_back_where_they_were_shows_nothing() {
        let rows = lines(vec![
            went(1, 1, EVENING, spot(LOBBY, true), None),
            went(2, 1, EVENING + 2 * MIN, None, spot(LOBBY, true)),
        ]);
        assert!(rows.is_empty(), "{rows:?}");
        let rows = lines(vec![
            went(1, 1, EVENING, spot(LOBBY, true), None),
            went(2, 2, EVENING + MIN, None, spot(LOBBY, false)),
            went(3, 1, EVENING + 2 * MIN, None, spot(LOBBY, true)),
        ]);
        assert_eq!(rows, ["老陈 上线"]);
    }

    /// The server writes an offline line once its grace has passed, with
    /// the time the link dropped: a later seq with an earlier time. A
    /// crash writes none, so one may come online twice.
    #[test]
    fn events_go_by_seq_each_with_its_own_time() {
        let p = only(vec![
            went(1, 2, EVENING + MIN, None, spot(LOBBY, false)),
            went(2, 1, EVENING, spot(LOBBY, false), None),
            went(3, 3, EVENING + 2 * MIN, None, spot(LOBBY, false)),
            went(4, 3, EVENING + 3 * MIN, None, spot(LOBBY, true)),
        ]);
        assert_eq!(words(&p.runs), "老陈 上线，阿青 下线，小林 上线并加入语音");
        let times: Vec<_> = p.events.iter().map(|e| e.at_ms).collect();
        assert_eq!(
            times,
            [EVENING + MIN, EVENING, EVENING + 2 * MIN, EVENING + 3 * MIN]
        );
        assert_eq!(p.at_ms, EVENING + 3 * MIN);
    }

    #[test]
    fn a_message_not_yet_sent_goes_by_its_time() {
        let sending = Message {
            seq: None,
            ..said(9, EVENING + 2 * MIN)
        };
        let rows = rows(
            vec![said(1, EVENING), sending],
            vec![
                went(2, 1, EVENING + MIN, None, spot(LOBBY, false)),
                went(3, 2, EVENING + 3 * MIN, None, spot(LOBBY, false)),
            ],
        );
        assert_eq!(texts(&rows), ["said", "阿青 上线", "said", "老陈 上线"]);
    }

    /// A presence line between two messages of one person puts their name
    /// over the second again.
    #[test]
    fn a_presence_line_ends_a_name_run() {
        let rows = rows(
            vec![said(1, EVENING), said(3, EVENING + MIN)],
            vec![went(2, 1, EVENING, None, spot(LOBBY, false))],
        );
        let authors: Vec<_> = (rows.iter())
            .filter_map(|r| match r {
                ChatRow::Message(h, _) => Some(h.author),
                ChatRow::Presence(_) => None,
            })
            .collect();
        assert_eq!(authors, [true, true]);
    }

    #[test]
    fn a_line_reads_in_english_too() {
        use crate::language::{Lang, speak_alone};
        speak_alone(Lang::En);
        let five = lines(
            (1..=5)
                .map(|n| went(u64::from(n), n, EVENING, None, spot(LOBBY, false)))
                .collect(),
        );
        let two = lines(vec![
            went(1, 1, EVENING, spot(LOBBY, true), spot(LOBBY, false)),
            went(2, 4, EVENING, spot(LOBBY, true), spot(GAME, true)),
            went(3, 2, EVENING, None, spot(LOBBY, false)),
            went(4, 2, EVENING, spot(LOBBY, false), None),
        ]);
        speak_alone(Lang::Zh);
        assert_eq!(five, ["阿青, 老陈, 小林 and 2 others came online"]);
        assert_eq!(
            two,
            ["阿青 left voice; 阿岚 moved to 游戏; 老陈 came online, then went offline"]
        );
    }

    /// A chat of presence lines alone still asks for older messages.
    #[test]
    fn presence_lines_alone_have_older_messages_above() {
        let chat = Chat {
            channel: LOBBY,
            messages: Vec::new(),
            events: vec![went(1, 1, EVENING, None, spot(LOBBY, false))],
            older: Older::More,
        };
        assert_eq!(crate::scene::older(&chat), Some(Older::More));
    }
}
