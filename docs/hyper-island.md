# HyperOS Super Island for calls

The Android phone app posts the call's ongoing notification with Xiaomi's
HyperOS 3 Super Island payload (小米超级岛). This follows the same
`CallNotice` that drives iOS's Live Activity: mute, unmute and leave act on
the same Rust controls.

## What it shows

The payload uses only templates from the official Xiaomi Super Island
template library, in `param_v2` of the notification extra
`miui.focus.param`:

| Where | Xiaomi template | Content |
| --- | --- | --- |
| Big island (summary) | Summary template 1: image-text 1 + empty | State mic glyph and channel title in the left area; no timer |
| Small island | Template 1: icon | The same mic glyph |
| Expanded island, lock screen, notification card | Template 17: new image-text + recognition graphic 1 + button component 4 | The state mic, the channel (or call title before the room names one), the server as the secondary line, and two labelled pills: mute/unmute and leave |

The pictures are drawn by `CallIcons` rather than using Android's legacy
notification drawables: a modern microphone, green while open and crossed out
in coral while muted, and a call-end handset for leaving. This gives the
expanded card the same reading as iOS's call activity: the mic glyph carries
the call state at the left, and the actions are wide labelled pills instead
of unlabelled icon buttons. The mute pill is dark with white text; the leave
pill is coral with a dark handset and text. Their labels are the same
`闭麦` / `取消闭麦` / `Unmute` and `离开语音` / `Leave voice` words as the
ordinary notification; each sends the state to set, not a toggle.

The call-end handset in `CallIcons` is adapted from Google's Material Symbols
`call_end` (Apache-2.0; see `crates/howl-audio/android/LICENSE-MaterialSymbols.txt`).

### Background and material

The payload does **not** send `bgInfo`, so the card keeps HyperOS's own
surface: on HyperOS 4 this can be the translucent 柔光玻璃 (soft glass)
material, and older HyperOS versions use their default focus-notification
surface. The earlier black card was a flat `bgInfo.colorBg` override; that
was removed because a flat colour cannot match the system material.

What a third-party payload can choose is narrow: omitting `bgInfo` (system
default surface), `bgInfo.colorBg` for a flat colour (optionally translucent
if the system accepts an alpha colour), or `bgInfo.picBg` for a custom
background image. There is no blur radius or backdrop-filter field in the
public Super Island payload; real-time frosted glass is a system material
(or a root/Xposed theme module), not something this app can request. Title
and content colours are left to HyperOS so they stay readable on whichever
surface it supplies; only the pill colours and the drawn mic/handset colours
are fixed.

Template 17 is listed as OS3-only, which fits the existing protocol 3 gate.
Voice calls do not show a timer anywhere: the summary sends no
`sameWidthDigitInfo`, and template 17's icon-text component has no timer
field. `CallNotice.since` is still passed from Rust and drives the ordinary
notification's `when`, but the island does not construct a timer.

`miui.focus.actions` still carries a `Notification.Action` for each control,
because the `textButton` entries name those keys. There is no top-level
`param_v2.actions` array, which would draw the old icon-only action row on
top of the text buttons.

## Lifecycle and fallback

The foreground `CallService` updates the same notification ID while the call
lasts. The island ends when the service stops and its notification is
cancelled. `reopen` lets the island return on the next update after a swipe.
`islandTimeout` and `timeout` are set to twelve hours, the longest service
duration Xiaomi's admission rules allow.

The app adds the Super Island extras only when
`Settings.System.getInt("notification_focus_protocol")` is at least 3, which
Xiaomi documents as HyperOS 3. On older systems, other Android devices, or
when the app lacks the Super Island grant, the ordinary call notification is
unchanged. `filterWhenNoPermission` is false so the notification is never
hidden for lacking the grant.

## Xiaomi service requirements

The code alone cannot make the island appear on a locked-down retail phone.
Xiaomi's developer platform requires the app team to:

1. Have the app listed in the Xiaomi app store, register as a developer, and
   enable the Super Island service on the app.
2. Add the app's release and test certificate fingerprints and the App ID
   from the console as `com.xiaomi.xms.APP_ID` in the app manifest
   (`apps/mobile/nsh.json` here), plus `com.xiaomi.xms.BUILD_TYPE_DEBUG` for a
   debug-signature build. Howl has no App ID yet, so this is not committed.
3. Pass the scenario pre-review and the full scenario/design review.
   Xiaomi's admission rules require a finite service with an explicit start
   and end (no more than 12 hours), started by the user, and forbid marketing
   and static low-value notifications. An ongoing call started by joining a
   voice channel fits those principles.
4. Add up to ten test devices by OAID for local validation (the whitelist
   bypasses the local Super Island permission check for 30 days), then submit
   a release APK for online verification. A new grant rolls out gradually
   over about 7 to 15 days.

Howl's own manifest has no `com.xiaomi.xms.APP_ID`. The owner must add it
after registering the app before an approved build can authenticate. On an
unapproved build the extra is ignored and the normal notification remains.

### CallKit rule

Xiaomi's `业务介绍` lists callkit voice and video call scenarios among the
ones it reserves to its CallKit team, and says third-party apps may not
integrate them separately. Template 12 is the library's "电话/视频等参考模版",
but Xiaomi's review may still classify a self-hosted voice room as a CallKit
scenario. Confirm the scenario with Xiaomi before submitting; if it is
reserved, the alternative is Xiaomi's VoIP Service Kit, which is a separate
proprietary SDK and is not integrated here.

## References

- Development guide (client implementation, extras, queries):
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2131>
- Onboarding, certificates, whitelist and verification:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2132>
- Business intro and admission principles:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2140>
- Expanded templates and design rules:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2142>
- Summary templates:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2143>
- Template library (PDF):
  <https://mag-admin.cnbj1.mi-fds.com/mag-admin/island/小米超级岛模板库20260129.pdf>
- Common questions:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2146>
- VoIP Service Kit:
  <https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2245>
