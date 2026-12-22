//! 正在玩, from Steam's files on this device to what another member sees:
//! nothing while the user does not share it, the game once they do, and
//! none as it ends or they stop.

mod support;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use howl_desktop::Steam;
use howl_ui::core::Game;
use howl_ui::live::core;
use howl_ui::task;
use nsh_core::element::Root;
use nsh_core::platform::Os;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use support::drive::{Driver, engine, until};
use support::steam::{DOTA, v41};
use support::{Peer, server};

/// What the test turned the setting to, until the app's thread, where
/// the core lives, took it.
static SHARE: Mutex<Option<bool>> = Mutex::new(None);

/// The app, turning the setting as `SHARE` says.
#[component]
fn Shares() -> impl IntoElement {
    task::owned(async {
        loop {
            if let Some(on) = SHARE.lock().unwrap().take() {
                core(|c| c.set_share_game(on)).expect("the core runs");
            }
            timer(Duration::from_millis(20)).await;
        }
    });
    howl_desktop::app()
}

static STEAM: Mutex<Option<Steam>> = Mutex::new(None);
static READS: AtomicUsize = AtomicUsize::new(0);

fn runs(app: u32, dir: PathBuf) {
    *STEAM.lock().unwrap() = Some(Steam {
        alive: true,
        running_app: app,
        app_flag: app != 0,
        dir,
    });
}

#[test]
fn a_game_shows_to_others_only_while_shared() {
    assert!(!howl_desktop::reads_games());
    howl_desktop::use_steam(|| {
        READS.fetch_add(1, Ordering::SeqCst);
        STEAM.lock().unwrap().clone().unwrap()
    });
    assert!(howl_desktop::reads_games());
    let dirs = tempfile::tempdir().unwrap();
    let steam = dirs.path().join("steam");
    std::fs::create_dir_all(steam.join("appcache")).unwrap();
    std::fs::write(steam.join("appcache/appinfo.vdf"), v41(&[DOTA])).unwrap();
    runs(570, steam.clone());

    let (addr, key) = server();
    let peer = Peer::join(&dirs.path().join("peer"), addr, key, "小周", 0, false);
    let config = support::config(
        dirs.path().join("me"),
        addr,
        key,
        Some(support::invite(addr)),
    );
    let mut engine = engine(Os::Windows, config);
    engine.app = EngineConfig::new(Root::of::<Shares>()).app;
    let mut app = Driver::launch(engine);
    until(&mut app, "online", |_| peer.sees_name("林舟"));
    assert_eq!(READS.load(Ordering::SeqCst), 0, "not shared, not read");

    let dota = Game::new(570, "Dota 2", Some("刀塔 2"));
    *SHARE.lock().unwrap() = Some(true);
    until(&mut app, "the game", |_| peer.sees_playing("林舟") == dota);
    runs(0, steam.clone());
    until(&mut app, "the game's end", |_| {
        peer.sees_playing("林舟").is_none()
    });
    runs(570, steam);
    until(&mut app, "the game again", |_| {
        peer.sees_playing("林舟") == dota
    });
    *SHARE.lock().unwrap() = Some(false);
    until(&mut app, "no game", |_| peer.sees_playing("林舟").is_none());
}
