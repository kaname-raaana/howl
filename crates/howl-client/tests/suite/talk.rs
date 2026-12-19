//! The hotkeys through the client's loop: the listener's reports reach
//! the core, and the core's answers reach the media and the listener.

use crate::common::{TestServer, Told, User};
use howl_client::trigger::{Access, Bindings, Hotkey, Key, Report, Trigger};
use howl_client::{Action, Transmit};

const F13: Trigger = Trigger::Key(Key::from_usage(0x68).unwrap());

#[test]
fn the_talk_key_reaches_the_media_through_the_loop() {
    let server = TestServer::start(&["Lobby"]);
    let dir = tempfile::tempdir().unwrap();
    let mut ann = User::start(dir.path(), "Ann", &[&server]);
    ann.until("the voice gate", |u| {
        u.media.device(|d| d.talk == Some(None))
    });
    ann.act(Action::SetTransmit(Transmit::Key));
    ann.until("the key, up", |u| {
        u.media.device(|d| d.talk == Some(Some(false)))
    });
    assert!(ann.media.key(Report::Access(Access::Ready)));
    ann.until("ready", |u| u.talk.access == Some(Access::Ready));
    // A press talks only while the microphone sends somewhere.
    ann.act(Action::Connect(server.key()));
    ann.until("talking to the server", |u| {
        u.settings.as_ref().and_then(|s| s.talking_to) == Some(server.key())
    });
    assert!(ann.media.key(Report::Down(Hotkey::Talk)));
    ann.until("the key, down", |u| {
        u.media.device(|d| d.talk == Some(Some(true)))
    });
    assert!(ann.media.key(Report::Up(Hotkey::Talk)));
    ann.until("the key, up again", |u| {
        u.media.device(|d| d.talk == Some(Some(false)))
    });

    ann.act(Action::CaptureKey(Some(Hotkey::Talk)));
    ann.until("capture asked", |u| u.talk.capturing == Some(Hotkey::Talk));
    let told = ann.media.device(|d| d.told.lock().unwrap().clone());
    let Some(Told::Capture(Some(request))) = told.last().copied() else {
        panic!("no capture: {told:?}");
    };
    let trigger = F13;
    assert!(ann.media.key(Report::Captured { request, trigger }));
    ann.until("F13 bound", |u| {
        u.settings.as_ref().and_then(|s| s.keys.get(Hotkey::Talk)) == Some(F13)
    });
    let mut talk = Bindings::default();
    talk.set(Hotkey::Talk, Some(F13));
    ann.until("the listener bound F13", |u| {
        u.media
            .device(|d| d.told.lock().unwrap().last() == Some(&Told::Bind(talk)))
    });
}

/// In the voice mode, a bound mute key starts the listener, and each
/// press mutes or unmutes as the call bar's button does.
#[test]
fn the_mute_key_mutes_in_the_voice_mode_through_the_loop() {
    let server = TestServer::start(&["Lobby"]);
    let dir = tempfile::tempdir().unwrap();
    let mut ann = User::start(dir.path(), "Ann", &[&server]);
    ann.until("the voice gate", |u| {
        u.media.device(|d| d.talk == Some(None))
    });
    assert!(!ann.media.key(Report::Access(Access::Ready)), "no listener");
    ann.act(Action::SetKey(Hotkey::Mute, Some(F13)));
    let mut mute = Bindings::default();
    mute.set(Hotkey::Mute, Some(F13));
    ann.until("the listener bound F13", |u| {
        u.media
            .device(|d| d.told.lock().unwrap().last() == Some(&Told::Bind(mute)))
    });
    let muted = |u: &User| u.settings.as_ref().map(|s| s.muted);
    assert_eq!(muted(&ann), Some(false));
    assert!(ann.media.key(Report::Down(Hotkey::Mute)));
    ann.until("muted", |u| muted(u) == Some(true));
    assert!(ann.media.key(Report::Up(Hotkey::Mute)));
    assert!(ann.media.key(Report::Down(Hotkey::Mute)));
    ann.until("unmuted", |u| muted(u) == Some(false));
}
