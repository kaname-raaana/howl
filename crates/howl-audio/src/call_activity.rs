//! What the call's Live Activity on iOS shows, and the names its keys
//! post. The keys run in the widget extension, a process apart from the
//! app's, which tells the app of a press only by a Darwin notification:
//! the extension posts the name its key holds, and the app maps it back.

use crate::{CallControl, CallNotice};

/// The activity's content: ios/Call/CallActivity.swift's `ContentState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Activity<'a> {
    pub title: &'a str,
    /// `""` before the room names one.
    pub channel: &'a str,
    pub server: &'a str,
    /// The call's start, ms since the Unix epoch, which its timer counts
    /// from.
    pub since: Option<u64>,
    pub mic: Option<MicKey<'a>>,
    pub leave: Option<Key<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MicKey<'a> {
    pub muted: bool,
    pub key: Key<'a>,
}

/// A key's label, and the name of the notification a press posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key<'a> {
    pub label: &'a str,
    pub press: &'static str,
}

/// The activity while the notice offers a key, which it does in a call
/// only; `None` ends it.
pub(crate) fn activity(notice: CallNotice<'_>) -> Option<Activity<'_>> {
    if notice.mic.is_none() && notice.leave.is_none() {
        return None;
    }
    Some(Activity {
        title: notice.title,
        channel: notice.channel,
        server: notice.server,
        since: notice.since,
        mic: notice.mic.map(|mic| MicKey {
            muted: mic.muted,
            key: Key {
                label: mic.label,
                press: name(mic.press()),
            },
        }),
        leave: notice.leave.map(|label| Key {
            label,
            press: name(CallControl::Leave),
        }),
    })
}

/// Each control's notification name. The app scopes each to its bundle
/// id, as every process on the device shares Darwin notifications.
pub(crate) const RELAY: [(CallControl, &str); 3] = [
    (CallControl::SetMuted(false), "call.unmute"),
    (CallControl::SetMuted(true), "call.mute"),
    (CallControl::Leave, "call.leave"),
];

fn name(control: CallControl) -> &'static str {
    let (_, name) = RELAY.iter().find(|(c, _)| *c == control).unwrap();
    name
}

/// The control a relayed name stands for.
pub(crate) fn relayed(name: &str) -> Option<CallControl> {
    RELAY.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MicNotice;

    fn notice<'a>(channel: &'a str, muted: Option<bool>, leave: Option<&'a str>) -> CallNotice<'a> {
        CallNotice {
            title: "Howl 语音通话中",
            category: "语音通话",
            channel,
            server: "127.0.0.1",
            since: leave.map(|_| 1_000),
            mic: muted.map(|muted| MicNotice {
                muted,
                label: if muted { "取消闭麦" } else { "闭麦" },
            }),
            leave,
        }
    }

    #[test]
    fn the_activity_shows_in_a_call_follows_it_and_ends_with_it() {
        // Online with no call, then joining before the room names the
        // channel, then in the room, muted, with a failed device, and
        // out of the call again.
        let steps = [
            notice("", None, None),
            notice("", Some(false), Some("离开")),
            notice("大厅", Some(false), Some("离开语音")),
            notice("大厅", Some(true), Some("离开语音")),
            notice("大厅", None, Some("离开语音")),
            notice("", None, None),
        ];
        let leave = |label| Key {
            label,
            press: "call.leave",
        };
        let mute = Key {
            label: "闭麦",
            press: "call.mute",
        };
        let unmute = Key {
            label: "取消闭麦",
            press: "call.unmute",
        };
        let shown = |channel, mic, leave| Activity {
            title: "Howl 语音通话中",
            channel,
            server: "127.0.0.1",
            since: Some(1_000),
            mic,
            leave: Some(leave),
        };
        let want = [
            None,
            Some(shown(
                "",
                Some(MicKey {
                    muted: false,
                    key: mute,
                }),
                leave("离开"),
            )),
            Some(shown(
                "大厅",
                Some(MicKey {
                    muted: false,
                    key: mute,
                }),
                leave("离开语音"),
            )),
            Some(shown(
                "大厅",
                Some(MicKey {
                    muted: true,
                    key: unmute,
                }),
                leave("离开语音"),
            )),
            Some(shown("大厅", None, leave("离开语音"))),
            None,
        ];
        let got: Vec<_> = steps.into_iter().map(activity).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn each_name_relays_its_control_and_the_mic_key_sets_its_target() {
        for (control, name) in RELAY {
            assert_eq!(relayed(name), Some(control));
        }
        assert_eq!(relayed("call.toggle"), None);
        // A muted mic's key unmutes, an open one's mutes: a second press,
        // or one on a key the system has not redrawn yet, changes nothing.
        for muted in [false, true] {
            let shown = activity(notice("大厅", Some(muted), Some("离开语音"))).unwrap();
            let press = shown.mic.unwrap().key.press;
            assert_eq!(relayed(press), Some(CallControl::SetMuted(!muted)));
        }
        let shown = activity(notice("大厅", Some(false), Some("离开语音"))).unwrap();
        assert_eq!(
            relayed(shown.leave.unwrap().press),
            Some(CallControl::Leave)
        );
    }
}
