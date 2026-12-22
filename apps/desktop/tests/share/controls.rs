//! The controls over a watched picture: when they show, and the keys
//! they answer to.

use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::support::drive::{Driver, engine, named, open_chat, point_at_picture, until};
use crate::support::video::{FakeVideo, config};
use crate::support::{Peer, server};
use howl_client::{ServerKey, ShareSource};
use nsh_core::desktop::WindowMode;
use nsh_core::platform::Os;
use nsh_core::time::Clock;
use nsh_testing::Headless;

fn count(app: &Headless, id: &str) -> usize {
    app.screen().count(&format!("id:{id}")).unwrap()
}

/// Whether the user sees the controls and their pointer reaches them.
fn shown(app: &Headless) -> bool {
    let style = app.screen().view_style("id:watch-controls").unwrap();
    style.is_some_and(|s| s.opacity > 0.0)
}

/// The app watching 老许's window, on a clock the test moves.
fn watching(dir: &Path, video: &FakeVideo) -> (Driver, Peer, ServerKey) {
    let (addr, key) = server();
    let xu = Peer::sharing(
        &dir.join("xu"),
        addr,
        key,
        "老许",
        0,
        FakeVideo::default(),
        ShareSource::Window(7),
    );
    let mut engine = engine(Os::MacOs, config(dir, addr, key, video));
    engine.clock = Clock::manual(SystemTime::now());
    let mut app = Driver::launch(engine);
    until(&mut app, "老许's badge", |a| {
        named(a, "观看老许的窗口").is_some()
    });
    app.press("id:tree >> role:button[观看老许的窗口]").unwrap();
    until(&mut app, "the picture", |a| count(a, "share-view") == 1);
    app.pause_clock().unwrap();
    (app, xu, key)
}

fn run(app: &mut Headless, ms: u64) {
    app.run_for(Duration::from_millis(ms)).unwrap();
}

/// The controls go 3 s after the pointer last moved over the picture and
/// at once as it leaves. While it rests on the bar they stay. Out of
/// sight they are there for the keyboard and a screen reader, and a press
/// where a key was is the picture's.
#[test]
fn the_controls_hide_once_the_pointer_rests_or_leaves() {
    let dirs = tempfile::tempdir().unwrap();
    let (mut app, _xu, _) = watching(dirs.path(), &FakeVideo::default());
    app.hover("id:player").unwrap();
    run(&mut app, 2_900);
    assert!(shown(&app));
    app.hover("id:player").unwrap();
    run(&mut app, 2_900);
    assert!(shown(&app), "a move starts the wait anew");
    run(&mut app, 400);
    assert!(!shown(&app));
    assert!(named(&app, "停止观看").is_some(), "a screen reader has it");
    app.press("id:stop-watching").unwrap();
    assert_eq!(count(&app, "share-view"), 1, "the picture took the press");
    assert!(shown(&app), "and showed the controls, as a finger asks");

    app.hover("id:watch-bar").unwrap();
    run(&mut app, 10_000);
    assert!(shown(&app), "the pointer is on the bar");
    app.hover("id:mic").unwrap();
    run(&mut app, 400);
    assert!(!shown(&app), "it left the picture");
}

/// Tab reaches the keys out of sight and shows them for as long as it is
/// on one.
#[test]
fn the_keyboard_on_a_control_keeps_them_all() {
    let dirs = tempfile::tempdir().unwrap();
    let (mut app, _xu, _) = watching(dirs.path(), &FakeVideo::default());
    run(&mut app, 4_000);
    assert!(!shown(&app));
    let focused = |a: &Headless| {
        a.screen()
            .count("id:watch-controls >> focused")
            .unwrap_or(0)
    };
    let _ = focused;
    let mut on = false;
    for _ in 0..80 {
        app.press_key("tab").unwrap();
        if shown(&app) {
            on = true;
            break;
        }
    }
    assert!(on, "Tab came to a control");
    run(&mut app, 10_000);
    assert!(shown(&app));
    app.press("id:mic").unwrap();
    run(&mut app, 4_000);
    assert!(!shown(&app), "the focus left them");
}

/// 更多 keeps the bar under it while it is open.
#[test]
fn an_open_menu_keeps_the_controls() {
    let dirs = tempfile::tempdir().unwrap();
    let (mut app, _xu, _) = watching(dirs.path(), &FakeVideo::default());
    point_at_picture(&mut app);
    app.press("id:more").unwrap();
    app.hover("id:mic").unwrap();
    run(&mut app, 10_000);
    assert!(shown(&app));
    app.choose_menu_item("统计信息").unwrap();
    run(&mut app, 4_000);
    assert!(!shown(&app));
    assert_eq!(count(&app, "stats"), 1, "the plate is no control");
}

/// M mutes the share and brings the bar, and neither it nor F does
/// anything while the user writes in the chat.
#[test]
fn m_mutes_the_share_but_not_from_a_field() {
    let dirs = tempfile::tempdir().unwrap();
    let (mut app, _xu, _) = watching(dirs.path(), &FakeVideo::default());
    run(&mut app, 4_000);
    app.press_key("m").unwrap();
    until(&mut app, "muted", |a| named(a, "取消静音").is_some());
    assert!(shown(&app), "it says what the key did");
    app.press_key("m").unwrap();
    until(&mut app, "heard", |a| named(a, "静音").is_some());
    app.resume_clock().unwrap();
    open_chat(&mut app);
    app.type_text("id:message", "a").unwrap();
    app.press_key("m").unwrap();
    app.press_key("f").unwrap();
    app.settle();
    assert_eq!(app.screen().input_text("id:message").unwrap(), Some("amf"));
    assert!(named(&app, "静音").is_some());
    let main = app.window_state("main").unwrap().unwrap();
    assert_eq!(main.mode, WindowMode::Normal);
}
