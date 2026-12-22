//! 全屏 of the watched share: its picture covers the window that holds it,
//! the main one or the share's own, in the system's full screen. It ends
//! by 退出全屏, by the system's own control, and once that window no
//! longer holds the watch.

use howl_ui::theme::colors;
use nsh_core::desktop::WindowMode;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use crate::share;
use crate::state::State;

#[derive(Clone, Default, PartialEq)]
pub enum FullScreen {
    #[default]
    Off,
    /// The picture covers `window`, which goes back to the mode it had
    /// `before`: one in full screen by itself stays there.
    On {
        window: WindowRef,
        before: WindowMode,
    },
    /// The picture is back in its place, and `window` still leaves the
    /// system's full screen, which macOS animates. A mode read now is not
    /// the user's, so 全屏 waits for the end.
    Leaving { window: WindowRef },
}

impl State {
    /// The picture covers the window that holds it.
    pub fn full(&self) -> bool {
        self.full_screen
            .with(|f| matches!(f, FullScreen::On { .. }))
    }

    /// The picture covers the main window.
    pub fn main_full(&self) -> bool {
        self.full() && !self.popped.get()
    }

    /// 全屏 and 退出全屏, for the picture in `window`.
    pub fn toggle_full(&self, window: &WindowRef) {
        match self.full_screen.get_untracked() {
            FullScreen::Off => {
                let before = untracked(|| window.state()).map_or(WindowMode::Normal, |s| s.mode);
                self.full_screen.set(FullScreen::On {
                    window: window.clone(),
                    before,
                });
                window.set_mode(WindowMode::FullScreen);
            }
            FullScreen::On { .. } => self.leave_full(),
            FullScreen::Leaving { .. } => {}
        }
    }

    pub fn leave_full(&self) {
        let FullScreen::On { window, before } = self.full_screen.get_untracked() else {
            return;
        };
        window.set_mode(before);
        let leaves = before != WindowMode::FullScreen && untracked(|| in_full_screen(&window));
        self.full_screen.set(if leaves {
            FullScreen::Leaving { window }
        } else {
            FullScreen::Off
        });
    }
}

fn in_full_screen(window: &WindowRef) -> bool {
    window
        .state()
        .is_some_and(|s| s.mode == WindowMode::FullScreen)
}

/// Ends 全屏 as its window leaves the system's full screen, or as the
/// watch leaves that window: it ends, or pops out or in, or the main
/// window shows another server or none.
pub fn follow(state: State) {
    let entered = stored(false);
    effect(move || {
        let (window, on) = match state.full_screen.get() {
            FullScreen::Off => {
                entered.replace(false);
                return;
            }
            FullScreen::On { window, .. } => (window, true),
            FullScreen::Leaving { window } => (window, false),
        };
        // Its state says so only once the system let it in.
        let now = in_full_screen(&window);
        let was = entered.replace(now);
        if !now && (was || !on) {
            state.full_screen.set(FullScreen::Off);
        }
    });
    let held = computed(move || {
        let here = state.live.server().map(|s| s.key);
        if state.popped.get() {
            (true, state.watch_anywhere().is_some().then_some(None))
        } else {
            (false, state.live.watch().is_some().then_some(here))
        }
    });
    effect(move || {
        held.get();
        state.leave_full();
    });
    // The main window's end is its content's, and the share's window goes
    // with it.
    cleanup(move || state.full_screen.set(FullScreen::Off));
}

/// The main window's page while the picture covers it.
pub fn page(state: State) -> View {
    view()
        .absolute()
        .inset_0()
        .flex_row()
        .bg(move || colors().surface_media)
        .test_id("fullscreen")
        .child(share::full(state).flex_1().min_w(px(0.0)))
        .child(crate::chat::panel(state))
}

/// `v` out of reach while the picture covers the main window: it keeps
/// its place and what it holds, and takes neither presses nor the focus.
pub fn under(state: State, v: View) -> View {
    v.style_with(move |s| if state.main_full() { s.invisible() } else { s })
}
