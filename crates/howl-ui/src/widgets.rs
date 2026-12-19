//! Shared `nsh-core` view helpers and accessibility builders used by both apps.

use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::scene;
use crate::theme::colors;

fn checked_val(v: bool) -> Checked {
    if v { Checked::True } else { Checked::False }
}

pub fn a11y_checked(checked: bool) -> AccessibilityState {
    AccessibilityState {
        checked: Some(checked_val(checked)),
        ..AccessibilityState::default()
    }
}

pub fn a11y_selected(selected: bool) -> AccessibilityState {
    AccessibilityState {
        selected,
        ..AccessibilityState::default()
    }
}

pub fn a11y_disabled(disabled: bool) -> AccessibilityState {
    AccessibilityState {
        disabled,
        ..AccessibilityState::default()
    }
}

pub fn a11y_pressed(pressed: bool) -> AccessibilityState {
    AccessibilityState {
        pressed: Some(checked_val(pressed)),
        ..AccessibilityState::default()
    }
}

pub fn a11y_expanded(expanded: bool) -> AccessibilityState {
    AccessibilityState {
        expanded: Some(expanded),
        ..AccessibilityState::default()
    }
}

/// Renders a message's runs: each `@` mention in `weight` on its own fill,
/// rounded by `radius` and padded by `pad_x`; each link underlined in the
/// accent text color, opening its URL in the browser when pressed.
pub fn text_spans(
    runs: impl Fn() -> Vec<scene::TextRun> + Copy + 'static,
    weight: FontWeight,
    radius: f32,
    pad_x: f32,
) -> Text {
    text("").child(dynamic(move || {
        runs()
            .into_iter()
            .map(|run| {
                let span = text(run.text);
                match run.kind {
                    scene::RunKind::Plain => span,
                    scene::RunKind::Mention => span
                        .font_weight(weight)
                        .text_color(move || colors().text_primary)
                        .bg(move || colors().fill_mention)
                        .rounded(px(radius))
                        .px(px(pad_x))
                        .test_id("mention"),
                    scene::RunKind::Link(url) => span
                        .text_color(move || colors().accent_text)
                        .underline()
                        .role(AccessibilityRole::Link)
                        .test_id("link")
                        .on_press(move || drop(open_url(url.clone()))),
                }
            })
            .collect::<Vec<_>>()
    }))
}
