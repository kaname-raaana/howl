//! What each member has read: the newest message they read in each
//! channel. The hub owns it, read from the database at the start.

use std::collections::HashMap;

use howl_proto::{ChannelId, ChannelRead, Posted, ServerMsg, UserId};

#[derive(Default)]
pub struct Reads {
    /// By member and channel: the seq of the newest message read. A
    /// channel without one has none read.
    marks: HashMap<UserId, HashMap<ChannelId, u64>>,
}

impl Reads {
    pub fn new(marks: HashMap<UserId, HashMap<ChannelId, u64>>) -> Self {
        Self { marks }
    }

    pub fn mark_of(&self, user: UserId, channel: ChannelId) -> u64 {
        let marks = self.marks.get(&user);
        marks.and_then(|m| m.get(&channel)).copied().unwrap_or(0)
    }

    /// `user` has read `channel` up to `seq`. Whether that is newer than
    /// what they had read, and so must be kept.
    pub fn mark(&mut self, user: UserId, channel: ChannelId, seq: u64) -> bool {
        let mark = self
            .marks
            .entry(user)
            .or_default()
            .entry(channel)
            .or_default();
        if seq <= *mark {
            return false;
        }
        *mark = seq;
        true
    }

    pub fn has_read(&self, user: UserId, posted: &Posted) -> bool {
        posted.chat.seq <= self.mark_of(user, posted.channel)
    }

    /// What a login of `user` at `rev` hears: `channels`, each with the seq
    /// of its newest message and of its newest line, as they read them,
    /// and `mentions`, oldest first, those they have not.
    pub fn unread(
        &self,
        user: UserId,
        channels: &[(ChannelId, u64, u64)],
        mentions: Vec<Posted>,
        rev: u16,
    ) -> Vec<ServerMsg> {
        let channels = (channels.iter())
            .map(|&(channel, last, tail)| ChannelRead {
                channel,
                last,
                read: self.mark_of(user, channel),
                tail,
            })
            .collect();
        ServerMsg::unread(channels, mentions, rev)
    }

    /// Forgets those who are no members and the channels gone.
    pub fn retain(
        &mut self,
        member: impl Fn(&UserId) -> bool,
        channel: impl Fn(ChannelId) -> bool,
    ) {
        self.marks.retain(|u, _| member(u));
        for marks in self.marks.values_mut() {
            marks.retain(|c, _| channel(*c));
        }
    }
}
