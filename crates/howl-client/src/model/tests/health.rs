use howl_proto::PING_INTERVAL;

use super::*;
use crate::view::{LINK_HISTORY, LinkSample};

fn rtts(t: &mut T) -> Vec<Option<u16>> {
    t.room(A).link.iter().map(|s| s.rtt_ms).collect()
}

fn pong(t: &mut T, link: u64, ms: u64) {
    t.event(A, link, LinkEvent::Rtt(Duration::from_millis(ms)));
}

/// Each ping that returns adds its round trip, and the link keeps the
/// last hour of them.
#[test]
fn each_ping_adds_its_round_trip_and_an_hour_stays() {
    let mut t = T::new();
    let link = t.online(A, vec![]);
    assert!(t.room(A).link.is_empty());
    pong(&mut t, link, 28);
    pong(&mut t, link, 70_000);
    assert_eq!(rtts(&mut t), [Some(28), Some(u16::MAX)]);
    for ms in 0..LINK_HISTORY as u64 {
        pong(&mut t, link, ms);
    }
    let rtts = rtts(&mut t);
    assert_eq!(rtts.len(), LINK_HISTORY);
    assert_eq!((rtts[0], rtts[LINK_HISTORY - 1]), (Some(0), Some(359)));
}

/// A drop marks its interval and each one it lasts as down, so a short
/// drop still shows as one reconnect; the next session's pings go on in
/// the same history. Leaving the server clears it.
#[test]
fn a_drop_marks_each_interval_it_lasts_and_leaving_clears_the_history() {
    let mut t = T::new();
    let link = t.online(A, vec![]);
    let came = t.room(A).online_ms.expect("online");
    assert!(came.abs_diff(now_ms()) < 60_000);
    pong(&mut t, link, 30);
    t.event(A, link, LinkEvent::Lost(Failure::Dropped));
    assert_eq!(t.room(A).online_ms, None);
    t.pass(PING_INTERVAL - Duration::from_millis(1));
    assert_eq!(rtts(&mut t), [Some(30), None]);
    t.pass(Duration::from_millis(1) + PING_INTERVAL);
    assert_eq!(rtts(&mut t), [Some(30), None, None, None]);
    t.act(Action::Connect(A));
    let link = t.link(A);
    t.event(A, link, welcome(vec!["Lobby".into()], vec![]));
    pong(&mut t, link, 40);
    t.pass(PING_INTERVAL * 3);
    assert_eq!(rtts(&mut t), [Some(30), None, None, None, Some(40)]);
    t.act(Action::Disconnect(A));
    let link = t.online(A, vec![]);
    pong(&mut t, link, 50);
    assert_eq!(rtts(&mut t), [Some(50)]);
}

/// A first connection that fails marks nothing: the link never was up.
#[test]
fn a_first_connection_that_fails_marks_nothing() {
    let mut t = T::new();
    t.act(Action::Connect(A));
    let link = t.link(A);
    t.event(A, link, LinkEvent::Lost(Failure::Unreachable));
    t.pass(PING_INTERVAL * 3);
    let link = t.link(A);
    t.event(A, link, welcome(vec!["Lobby".into()], vec![]));
    pong(&mut t, link, 40);
    assert_eq!(rtts(&mut t), [Some(40)]);
}

/// The loss of a ping's interval: frames of a speaker that never came, of
/// those due. A short jump in the numbers is loss, a long one a pause in
/// their speech, and a frame that comes late was not lost.
#[test]
fn the_loss_counts_the_frames_that_never_came() {
    let mut t = T::new();
    let link = t.online(A, vec![user(2, 1), user(3, 1)]);
    let hear = |t: &mut T, voice: u32, frames: &[u32]| {
        for &frame in frames {
            t.m.voice_in(A, link, VoiceId(voice), frame).unwrap();
        }
    };
    pong(&mut t, link, 20);
    // 2 lost of 20 due.
    hear(&mut t, 2, &[100, 101, 103, 104, 106, 107, 108, 109, 110]);
    hear(
        &mut t,
        3,
        &(u32::MAX - 2..=u32::MAX).chain(0..6).collect::<Vec<_>>(),
    );
    pong(&mut t, link, 20);
    // A pause of 10 frames, 123 late, 126 never, and a copy: 1 of 10.
    hear(
        &mut t,
        2,
        &[121, 122, 124, 125, 123, 127, 128, 129, 130, 130],
    );
    pong(&mut t, link, 20);
    let loss: Vec<_> = t.room(A).link.iter().map(|s| s.loss_permille).collect();
    assert_eq!(loss, [None, Some(100), Some(100)]);
}

/// A voice of no one in the room counts for nothing.
#[test]
fn only_the_voice_of_others_in_the_room_counts() {
    let mut t = T::new();
    let link = t.online(A, vec![user(2, 1)]);
    assert_eq!(t.m.voice_in(A, link, VoiceId(9), 1), None);
    assert_eq!(t.m.voice_in(A, link, VoiceId(9), 5), None);
    pong(&mut t, link, 20);
    assert_eq!(
        *t.room(A).link,
        [LinkSample {
            rtt_ms: Some(20),
            loss_permille: None
        }]
    );
}
