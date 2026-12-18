//! Users out of voice and availability, seen from real sessions.

use crate::common::{Session, held, open, released, start};
use howl_proto::{Availability, ClientMsg, Keypair, ServerMsg, User, VoiceState};

const OFF: VoiceState = VoiceState {
    off: true,
    muted: false,
    deafened: false,
};

/// `who` sets `state`, and each of `seen` reads up to `news` of it.
async fn sets(who: &mut Session, state: VoiceState, news: VoiceState, seen: &mut [&mut Session]) {
    who.send(ClientMsg::SetState(state)).await;
    let id = who.id;
    who.until(&ServerMsg::State { id, state }).await;
    for member in seen {
        member.until(&ServerMsg::State { id, state: news }).await;
    }
}

/// The next datagram heard shows that none sent before it was relayed:
/// the relay keeps the order, and so does loopback.
#[tokio::test(start_paused = true)]
async fn a_user_out_of_voice_neither_talks_nor_hears_until_back() {
    held(async {
        let (addr, key, admin) = start().await;
        let mut ann = Session::join(addr, &key, "Ann", admin).await;
        let invite = ann.invite(false).await;
        let mut bob = Session::join(addr, &key, "Bob", invite).await;

        sets(&mut ann, OFF, OFF, &mut [&mut bob]).await;
        ann.voice.say("unheard").await;
        bob.voice.say("not for Ann").await;
        let open = VoiceState::default();
        sets(&mut ann, open, open, &mut [&mut bob]).await;
        bob.voice.say("back").await;
        assert_eq!(ann.voice.hear().await, (bob.voice.id, "back".into()));
        ann.voice.say("heard").await;
        assert_eq!(bob.voice.hear().await, (ann.voice.id, "heard".into()));
    })
    .await;
}

/// A peer of wire revision 2 knows no `off` and no availability: it sees
/// a user out of voice as muted and deafened, in the news and in a later
/// Welcome, and hears nothing of their availability.
#[tokio::test(start_paused = true)]
async fn an_older_peer_sees_a_user_out_of_voice_as_muted_and_deafened() {
    held(async {
        let (addr, key, admin) = start().await;
        let mut ann = Session::join(addr, &key, "Ann", admin).await;
        let invite = ann.invite(false).await;
        let old = |invite| async move {
            let me = Keypair::generate();
            let open = open("Bob", Some(invite));
            (Session::log_in_as(addr, &key, &me, &open, released(2)).await).unwrap()
        };
        let mut bob = old(invite).await;
        let shown = VoiceState {
            off: false,
            muted: true,
            deafened: true,
        };

        sets(&mut ann, OFF, shown, &mut [&mut bob]).await;
        ann.send(ClientMsg::SetAvailability {
            availability: Availability::Busy,
            note: Some("lunch".into()),
        })
        .await;
        let id = ann.id;
        let news = ServerMsg::Availability {
            id,
            availability: Availability::Busy,
            note: Some("lunch".into()),
        };
        ann.until(&news).await;
        bob.send(ClientMsg::Ping).await;
        assert_eq!(bob.next().await, ServerMsg::Pong, "no Availability");

        let invite = ann.invite(false).await;
        let cy = old(invite).await;
        let seen: &User = cy.users.iter().find(|u| u.id == id).unwrap();
        assert_eq!(seen.state, shown);
        assert_eq!(seen.availability, Availability::Online);
        assert_eq!(seen.note, None);
    })
    .await;
}
