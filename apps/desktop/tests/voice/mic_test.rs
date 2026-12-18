//! 试音 beside 激活阈值's meter: off in a call and on the loudspeaker,
//! each with its reason under the meter; out of a call, on headphones, a
//! press plays the microphone back until a second press or the page
//! closes.

use std::sync::{Arc, Mutex};

use crate::support::drive::{named, start_with, until};
use crate::support::server;
use howl_client::Choice;
use howl_ui::core::{AudioDevice, AudioEvent, DeviceName, Media, MicLevel};

#[derive(Default)]
struct Heard {
    metering: bool,
    loopback: bool,
    /// What the output the next open runs on is.
    loudspeaker: bool,
    events: Vec<AudioEvent>,
}

/// A microphone at -20 dBFS on an output the test names, and what the
/// core asked of it.
#[derive(Clone, Default)]
struct Mic(Arc<Mutex<Heard>>);

impl Mic {
    fn loopback(&self) -> bool {
        self.0.lock().unwrap().loopback
    }

    fn metering(&self) -> bool {
        self.0.lock().unwrap().metering
    }

    /// The output runs as the loudspeaker, or as headphones.
    fn output(&self, loudspeaker: bool) {
        let mut heard = self.0.lock().unwrap();
        heard.loudspeaker = loudspeaker;
        heard.events.push(running(loudspeaker));
    }
}

fn running(loudspeaker: bool) -> AudioEvent {
    let device = |uid: &str, loudspeaker| AudioDevice {
        uid: uid.into(),
        name: DeviceName::Given(uid.into()),
        default: true,
        loudspeaker,
    };
    AudioEvent::Switched {
        input: device("mic", false),
        output: device("out", loudspeaker),
    }
}

impl Media for Mic {
    fn set_metering(&mut self, on: bool) {
        self.0.lock().unwrap().metering = on;
    }

    fn set_loopback(&mut self, on: bool) {
        self.0.lock().unwrap().loopback = on;
    }

    fn level(&mut self) -> MicLevel {
        MicLevel {
            db: -20,
            open: true,
        }
    }

    fn choose(&mut self, _: &Choice) {
        let mut heard = self.0.lock().unwrap();
        let event = running(heard.loudspeaker);
        heard.events.push(event);
    }

    fn events(&mut self, report: &mut dyn FnMut(AudioEvent)) {
        let pending = std::mem::take(&mut self.0.lock().unwrap().events);
        pending.into_iter().for_each(report);
    }
}

fn off(app: &nsh_testing::Headless, why: &str) -> bool {
    named(app, "试音").is_some_and(|n| n.disabled) && named(app, why).is_some()
}

/// Drives `flows::MIC_TEST`.
#[test]
fn the_mic_test_plays_out_of_a_call_on_headphones_until_it_ends() {
    crate::support::drives(&[howl_ui::flows::MIC_TEST]);
    let (addr, key) = server();
    let dirs = tempfile::tempdir().unwrap();
    let mic = Mic::default();
    mic.0.lock().unwrap().loudspeaker = true;
    let mut app = start_with(
        crate::support::config(
            dirs.path().join("me"),
            addr,
            key,
            Some(crate::support::invite(addr)),
        ),
        mic.clone(),
    );
    until(&mut app, "the room", |a| named(a, "离开").is_some());
    app.press("id:settings").unwrap();
    app.wait_id("role:tab[语音]");
    until(&mut app, "off in a call", |a| off(a, "通话中无法试音"));
    app.press_window_close("settings").unwrap();

    app.press("role:button[离开]").unwrap();
    app.wait_id("role:button[加入]");
    app.press("id:settings").unwrap();
    app.wait_id("role:tab[语音]");
    until(&mut app, "off on the loudspeaker", |a| {
        mic.metering() && off(a, "请戴上耳机再试音")
    });
    mic.output(false);
    until(&mut app, "on with headphones", |a| {
        named(a, "试音").is_some_and(|n| !n.disabled) && named(a, "请戴上耳机再试音").is_none()
    });
    app.press("role:button[试音]").unwrap();
    until(&mut app, "the test runs", |a| {
        mic.loopback() && named(a, "停止试音").is_some()
    });
    app.press("role:button[停止试音]").unwrap();
    until(&mut app, "a press ends it", |a| {
        !mic.loopback() && named(a, "试音").is_some()
    });
    app.press("role:button[试音]").unwrap();
    until(&mut app, "the test runs again", |_| mic.loopback());
    // Headphones out: the loudspeaker ends it.
    mic.output(true);
    until(&mut app, "the loudspeaker ends it", |a| {
        !mic.loopback() && off(a, "请戴上耳机再试音")
    });
    mic.output(false);
    until(&mut app, "on again", |a| {
        named(a, "试音").is_some_and(|n| !n.disabled)
    });
    app.press("role:button[试音]").unwrap();
    until(&mut app, "the test runs once more", |_| mic.loopback());
    app.press_window_close("settings").unwrap();
    until(&mut app, "the closed page ends it", |_| {
        !mic.loopback() && !mic.metering()
    });
}
