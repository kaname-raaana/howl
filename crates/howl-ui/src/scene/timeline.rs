//! A channel's chat as the rows it shows: its messages and, between them,
//! the gray lines of who came online, went offline, joined or left voice,
//! or changed channel. Presence lines close together merge into one, so a
//! busy evening never floods the chat.

use std::collections::HashSet;

use howl_client::{Channel, ChannelId, Chat, Message, Presence, Spot, UserId};

use super::{GROUP_MS, Head, clock, day_in, local_in};
use crate::language::Word;
use crate::strings;

/// Presence events further apart than this start a new line, and so does
/// one this long after the first event of a line: a line never spans more.
pub const PRESENCE_GAP_MS: u64 = 10 * 60 * 1000;

/// The most names a presence line shows for one thing done; past them it
/// says how many did it.
const NAMES_SHOWN: usize = 3;

/// The most things done a presence line names; past them it says how many
/// more people it leaves out, so a line stays short. Its events list them
/// all.
const PARTS_SHOWN: usize = 2;

/// The most lines a presence line's words take; past them they end in an
/// ellipsis.
pub const PRESENCE_LINES: u32 = 2;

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
/// one day, with no message between them, at most `PRESENCE_GAP_MS`
/// between neighbours and from the first. Each person shows only the
/// change from the run's start to its end, or, back where they started,
/// what they did first and last. It is never unread and never a
/// notification.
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
    /// The time of its last event by seq.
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

    /// The seq of its last event: a line that takes a new event keeps its
    /// key and changes this.
    pub fn last_seq(&self) -> u64 {
        self.events.last().map_or(self.seq, |e| e.seq)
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
    /// Its time, then what happened, as one line of a list.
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
/// day where it differs from the row above's. `channels` name the
/// channels events name.
pub fn chat_rows(chat: &Chat, channels: &[Channel]) -> Vec<ChatRow> {
    chat_rows_in(chat, channels, &jiff::tz::TimeZone::system())
}

/// A row of the chat in the order it shows.
#[derive(Clone, Copy)]
enum Item<'a> {
    Said(&'a Message),
    Came(&'a Presence),
}

impl Item<'_> {
    fn at(self) -> u64 {
        match self {
            Item::Said(m) => m.at_ms,
            Item::Came(e) => e.at,
        }
    }
}

/// The rows as they are made, with what the next one reads of the rows
/// shown above it.
struct Rows<'a> {
    zone: &'a jiff::tz::TimeZone,
    rows: Vec<ChatRow>,
    /// The local day of the row right above, for the day line.
    day: Option<Option<jiff::civil::Date>>,
    /// The message right above, for its name line.
    above: Option<&'a Message>,
}

impl<'a> Rows<'a> {
    fn date(&self, at_ms: u64) -> Option<jiff::civil::Date> {
        local_in(at_ms, self.zone.clone()).map(|at| at.date())
    }

    /// The day line over a row at `at_ms`, where its day is not the row
    /// above's.
    fn day_over(&mut self, at_ms: u64) -> Option<String> {
        let d = self.date(at_ms);
        (self.day.replace(d) != Some(d)).then(|| day_in(at_ms, self.zone.clone()))
    }

    fn said(&mut self, m: &'a Message) {
        let author = self.above.is_none_or(|p| {
            p.author != m.author
                || self.date(p.at_ms) != self.date(m.at_ms)
                || m.at_ms.saturating_sub(p.at_ms) >= GROUP_MS
        });
        let day = self.day_over(m.at_ms);
        self.above = Some(m);
        (self.rows).push(ChatRow::Message(Head { day, author }, m.clone()));
    }

    /// The line of `run`, if it says anything; it then ends a run of names.
    fn came(&mut self, here: ChannelId, run: &[&Presence], channels: &[Channel]) {
        let Some(first) = run.first() else {
            return;
        };
        let Some(mut line) = line(here, run, channels) else {
            return;
        };
        line.day = self.day_over(first.at);
        self.above = None;
        self.rows.push(ChatRow::Presence(line));
    }
}

fn chat_rows_in(chat: &Chat, channels: &[Channel], zone: &jiff::tz::TimeZone) -> Vec<ChatRow> {
    let mut out = Rows {
        zone,
        rows: Vec::new(),
        day: None,
        above: None,
    };
    let mut run: Vec<&Presence> = Vec::new();
    for item in in_order(&chat.messages, &chat.events) {
        match item {
            Item::Came(e) => {
                let joins = run.first().zip(run.last()).is_some_and(|(first, last)| {
                    out.date(last.at) == out.date(e.at)
                        && e.at.abs_diff(last.at) <= PRESENCE_GAP_MS
                        && e.at.abs_diff(first.at) <= PRESENCE_GAP_MS
                });
                if !joins {
                    out.came(chat.channel, &run, channels);
                    run.clear();
                }
                run.push(e);
            }
            Item::Said(m) => {
                out.came(chat.channel, &run, channels);
                run.clear();
                out.said(m);
            }
        }
    }
    out.came(chat.channel, &run, channels);
    out.rows
}

/// Messages and events in one order: the server's numbers where they have
/// one, whatever their times say. A message not yet sent has none, so its
/// time places it among them, and the numbered ones keep their order.
fn in_order<'a>(messages: &'a [Message], events: &'a [Presence]) -> Vec<Item<'a>> {
    let mut numbered: Vec<(u64, Item)> = (messages.iter())
        .filter_map(|m| Some((m.seq?, Item::Said(m))))
        .chain(events.iter().map(|e| (e.seq, Item::Came(e))))
        .collect();
    numbered.sort_by_key(|(seq, _)| *seq);
    let mut local = (messages.iter())
        .filter(|m| m.seq.is_none())
        .map(Item::Said)
        .peekable();
    let mut out = Vec::with_capacity(messages.len() + events.len());
    for (_, item) in numbered {
        while let Some(m) = local.next_if(|m| m.at() < item.at()) {
            out.push(m);
        }
        out.push(item);
    }
    out.extend(local);
    out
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

/// One thing a person did, from where they were to where they went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Online { voice: bool },
    JoinedVoice,
    LeftVoice,
    Offline,
    MovedIn(ChannelId),
    MovedOut(ChannelId),
}

/// The step from `from` to `to`, when one touches this channel.
fn step(from: Place, to: Place) -> Option<Step> {
    Some(match (from, to) {
        (Place::Off, Place::Here { voice }) => Step::Online { voice },
        (Place::Here { voice: false }, Place::Here { voice: true }) => Step::JoinedVoice,
        (Place::Here { voice: true }, Place::Here { voice: false }) => Step::LeftVoice,
        (Place::Here { .. }, Place::Off) => Step::Offline,
        (Place::Away(c), Place::Here { .. }) => Step::MovedIn(c),
        (Place::Here { .. }, Place::Away(c)) => Step::MovedOut(c),
        _ => return None,
    })
}

impl Step {
    fn mark(self) -> PresenceMark {
        match self {
            Step::Online { .. } | Step::JoinedVoice | Step::MovedIn(_) => PresenceMark::Came,
            Step::LeftVoice | Step::Offline | Step::MovedOut(_) => PresenceMark::Went,
        }
    }

    /// Its words, a channel's name a run of its own.
    fn runs(self, channels: &[Channel]) -> Vec<PresenceRun> {
        let name = |c: ChannelId| {
            (channels.iter().find(|ch| ch.id == c)).map_or_else(
                || strings::OTHER_CHANNEL.get().to_owned(),
                |ch| ch.name.clone(),
            )
        };
        match self {
            Step::Online { voice: false } => said(strings::WENT_ONLINE, &[]),
            Step::Online { voice: true } => said(strings::WENT_ONLINE_IN_VOICE, &[]),
            Step::JoinedVoice => said(strings::JOINED_VOICE, &[]),
            Step::LeftVoice => said(strings::LEFT_VOICE, &[]),
            Step::Offline => said(strings::WENT_OFFLINE, &[]),
            Step::MovedIn(c) => said(strings::MOVED_IN_FROM, &[name(c)]),
            Step::MovedOut(c) => said(strings::MOVED_OUT_TO, &[name(c)]),
        }
    }
}

/// What a person did over a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// From where they started straight to where they ended.
    One(Step),
    /// One who came and went, or went and came back to where they started:
    /// the first thing they did here, then the last.
    Then(Step, Step),
}

impl Change {
    /// What `p` did over the run, as `here`'s chat sees it.
    fn of(p: &Person, here: ChannelId) -> Option<Change> {
        let (from, to) = (place(p.from, here), place(p.to, here));
        if let Some(one) = step(from, to) {
            return Some(Change::One(one));
        }
        // Coming back reads as coming, whatever the voice: it is where
        // they were.
        let plain = |s: Step| match s {
            Step::Online { .. } => Step::Online { voice: false },
            s => s,
        };
        if let (Place::Here { .. }, Place::Here { .. }) = (from, to) {
            let first = step(from, place(p.first_to, here))?;
            let last = step(place(p.last_from, here), to)?;
            return Some(Change::Then(first, plain(last)));
        }
        // Every event of this chat touches this channel, so a person who
        // starts and ends elsewhere was here between.
        let came = match from {
            Place::Away(c) => Step::MovedIn(c),
            _ => Step::Online { voice: false },
        };
        let went = match to {
            Place::Away(c) => Step::MovedOut(c),
            _ => Step::Offline,
        };
        Some(Change::Then(came, went))
    }

    fn mark(self) -> PresenceMark {
        match self {
            Change::One(s) => s.mark(),
            Change::Then(..) => PresenceMark::Both,
        }
    }

    fn runs(self, channels: &[Channel]) -> Vec<PresenceRun> {
        match self {
            Change::One(s) => s.runs(channels),
            Change::Then(a, b) => filled(strings::FIRST_THEN, [a.runs(channels), b.runs(channels)]),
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
            push_runs(&mut out, parts.next().unwrap_or_default());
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

/// Adds runs, their words joined to the words right before them.
fn push_runs(out: &mut Vec<PresenceRun>, runs: Vec<PresenceRun>) {
    for r in runs {
        match r.ink {
            PresenceInk::Word => push_word(out, &r.text),
            _ => out.push(r),
        }
    }
}

fn words(runs: &[PresenceRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// One person of a run: where they started, where their first event took
/// them, where their last one took them from, where they ended, and their
/// name as of their newest event.
struct Person<'a> {
    user: UserId,
    name: &'a str,
    from: Option<Spot>,
    first_to: Option<Spot>,
    last_from: Option<Spot>,
    to: Option<Spot>,
}

/// The line of `run`, oldest first, with no day over it. Every event
/// touches `here`, so each person did something here and the line says
/// something; none only for events that do not.
fn line(here: ChannelId, run: &[&Presence], channels: &[Channel]) -> Option<PresenceLine> {
    let (first, last) = (run.first()?, run.last()?);
    let mut people: Vec<Person> = Vec::new();
    for e in run {
        match people.iter_mut().find(|p| p.user == e.user) {
            Some(p) => {
                p.last_from = e.from;
                p.to = e.to;
                p.name = &e.name;
            }
            None => people.push(Person {
                user: e.user,
                name: &e.name,
                from: e.from,
                first_to: e.to,
                last_from: e.from,
                to: e.to,
            }),
        }
    }
    // Each change once, with its people, in the order its first person
    // came into the run.
    let mut parts: Vec<(Change, Vec<&str>)> = Vec::new();
    for p in &people {
        let Some(c) = Change::of(p, here) else {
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
    for (i, (c, names)) in parts.iter().take(PARTS_SHOWN).enumerate() {
        if i > 0 {
            push_word(&mut runs, strings::THEN_ALSO.get());
        }
        let shown = &names[..names.len().min(NAMES_SHOWN)];
        let (who, then) = strings::presence_people(shown, names.len());
        runs.push(piece(&who, PresenceInk::Name));
        push_word(&mut runs, &then);
        push_runs(&mut runs, c.runs(channels));
    }
    // Each person is in one part.
    let more: usize = parts.iter().skip(PARTS_SHOWN).map(|(_, n)| n.len()).sum();
    if more > 0 {
        push_word(&mut runs, strings::THEN_ALSO.get());
        push_word(&mut runs, &strings::presence_more(more));
    }
    let events = (run.iter())
        .filter_map(|e| {
            let s = step(place(e.from, here), place(e.to, here))?;
            let mut runs = vec![piece(&e.name, PresenceInk::Name)];
            push_word(&mut runs, " ");
            push_runs(&mut runs, s.runs(channels));
            Some(PresenceEvent {
                seq: e.seq,
                at_ms: e.at,
                runs,
            })
        })
        .collect();
    Some(PresenceLine {
        day: None,
        seq: first.seq,
        mark,
        runs,
        at_ms: last.at,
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
            "小林 上线并加入语音，阿岚 从 游戏 移入，另有 1 人"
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

    /// One back where they started shows what they did first and last:
    /// every run of events shows a line.
    #[test]
    fn a_person_back_where_they_were_shows_both_ends() {
        let back = |events| match rows(Vec::new(), events).as_slice() {
            [ChatRow::Presence(p)] => (words(&p.runs), p.mark),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            back(vec![
                went(1, 1, EVENING, spot(LOBBY, true), None),
                went(2, 1, EVENING + 2 * MIN, None, spot(LOBBY, true)),
            ]),
            ("阿青 下线后上线".into(), PresenceMark::Both)
        );
        assert_eq!(
            back(vec![
                went(1, 1, EVENING, spot(LOBBY, false), spot(LOBBY, true)),
                went(2, 1, EVENING + MIN, spot(LOBBY, true), spot(LOBBY, false)),
            ])
            .0,
            "阿青 加入语音后离开语音"
        );
        assert_eq!(
            back(vec![
                went(1, 4, EVENING, spot(LOBBY, true), spot(GAME, true)),
                went(2, 4, EVENING + MIN, spot(GAME, true), spot(LOBBY, true)),
            ])
            .0,
            "阿岚 移至 游戏后从 游戏 移入"
        );
        assert_eq!(
            lines(vec![
                went(1, 1, EVENING, spot(LOBBY, true), None),
                went(2, 2, EVENING + MIN, None, spot(LOBBY, false)),
                went(3, 1, EVENING + 2 * MIN, None, spot(LOBBY, true)),
            ]),
            ["阿青 下线后上线，老陈 上线"]
        );
    }

    /// A day's first line is a person back where they started: it still
    /// carries the day, so the messages under it read as that day's.
    #[test]
    fn the_first_line_of_a_day_carries_it() {
        let today = EVENING + 6 * 60 * MIN;
        let rows = rows(
            vec![said(1, EVENING), said(4, today + 2 * MIN)],
            vec![
                went(2, 1, today, spot(LOBBY, false), spot(LOBBY, true)),
                went(3, 1, today + 10_000, spot(LOBBY, true), spot(LOBBY, false)),
            ],
        );
        assert_eq!(texts(&rows), ["said", "阿青 加入语音后离开语音", "said"]);
        let days: Vec<_> = rows.iter().map(|r| r.day().map(str::to_owned)).collect();
        assert_eq!(
            days,
            [
                Some(day_in(EVENING, zone())),
                Some(day_in(today, zone())),
                None
            ]
        );
    }

    /// A line of the day before, written after a line of the new day,
    /// takes its own day again: each row's day is the row above's or a
    /// new day line.
    #[test]
    fn a_row_of_an_earlier_day_names_its_day_again() {
        let midnight = EVENING + 4 * 60 * MIN;
        let rows = rows(
            vec![said(1, midnight - 10 * MIN)],
            vec![
                went(2, 2, midnight + MIN, None, spot(LOBBY, false)),
                // Its grace passed after the line above was written.
                went(3, 1, midnight - MIN, spot(LOBBY, false), None),
            ],
        );
        assert_eq!(texts(&rows), ["said", "老陈 上线", "阿青 下线"]);
        let days: Vec<_> = rows.iter().map(|r| r.day().map(str::to_owned)).collect();
        assert_eq!(
            days,
            [
                Some(day_in(midnight - MIN, zone())),
                Some(day_in(midnight + MIN, zone())),
                Some(day_in(midnight - MIN, zone())),
            ]
        );
    }

    /// The server's numbers order every row, whatever the times say: a
    /// clock set back puts a later message at an earlier time.
    #[test]
    fn numbered_rows_go_by_seq_whatever_their_times() {
        let s = 1000;
        let rows = rows(
            // As the client holds them: by time.
            vec![said(4, EVENING), said(2, EVENING + MIN)],
            vec![
                went(1, 1, EVENING + MIN, None, spot(LOBBY, false)),
                went(3, 2, EVENING + MIN + s, None, spot(LOBBY, false)),
            ],
        );
        let keys: Vec<_> = rows.iter().map(ChatRow::key).collect();
        assert_eq!(
            keys,
            [
                RowKey::Presence(1),
                RowKey::Message(2),
                RowKey::Presence(3),
                RowKey::Message(4),
            ]
        );
    }

    /// A run ends ten minutes after its first event, though each event is
    /// close to the one before: a voice channel's evening is many lines.
    #[test]
    fn a_line_spans_at_most_the_gap_from_its_first_event() {
        let rows = lines(vec![
            went(1, 1, EVENING, None, spot(LOBBY, true)),
            went(2, 2, EVENING + 6 * MIN, None, spot(LOBBY, true)),
            went(3, 3, EVENING + 11 * MIN, None, spot(LOBBY, true)),
            went(4, 4, EVENING + 16 * MIN, None, spot(LOBBY, true)),
        ]);
        assert_eq!(
            rows,
            ["阿青、老陈 上线并加入语音", "小林、阿岚 上线并加入语音"]
        );
    }

    /// Past two things done, a line says how many more people it leaves
    /// out; its events still list them all.
    #[test]
    fn a_line_names_two_things_done_and_counts_the_rest() {
        let p = only(vec![
            went(1, 1, EVENING, None, spot(LOBBY, false)),
            went(2, 2, EVENING, None, spot(LOBBY, true)),
            went(3, 3, EVENING, None, spot(LOBBY, true)),
            went(4, 4, EVENING, spot(LOBBY, true), spot(GAME, true)),
            went(5, 5, EVENING, spot(LOBBY, false), None),
        ]);
        assert_eq!(
            words(&p.runs),
            "阿青 上线，老陈、小林 上线并加入语音，另有 2 人"
        );
        assert_eq!(p.mark, PresenceMark::Both);
        assert_eq!(p.events.len(), 5);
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
            went(2, 2, EVENING, None, spot(LOBBY, false)),
            went(3, 2, EVENING, spot(LOBBY, false), None),
        ]);
        let three = lines(vec![
            went(1, 1, EVENING, spot(LOBBY, true), spot(LOBBY, false)),
            went(2, 4, EVENING, spot(LOBBY, true), spot(GAME, true)),
            went(3, 2, EVENING, None, spot(LOBBY, false)),
        ]);
        speak_alone(Lang::Zh);
        assert_eq!(five, ["阿青, 老陈, 小林 and 2 others came online"]);
        assert_eq!(
            two,
            ["阿青 left voice; 老陈 came online, then went offline"]
        );
        assert_eq!(three, ["阿青 left voice; 阿岚 moved to 游戏; and 1 more"]);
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
