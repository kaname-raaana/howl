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
| Big island (summary) | Template 6: image-text 1 + equal-width digits | Mic pictogram and channel title in the left area; count-up call timer in the right area |
| Small island | Template 1: icon | The same mic pictogram |
| Expanded island, lock screen, notification card | Template 12: IM text + button component 1 | Mic pictogram as the avatar, the channel (or call title before the room names one) as the title, the running timer, and the mic and leave buttons |

The mic pictogram is `ic_btn_speak_now` while the microphone is open or
unavailable, and `stat_notify_call_mute` while muted. The mic button is
labelled with the same `闭麦` / `取消闭麦` / `Unmute` words as the ordinary
notification; it sends the state to set, not a toggle.

The timer uses the Rust call's start (`CallNotice.since`), so a mute, a
channel switch, a language change or a reconnect does not restart it. It is
also the timestamp the ordinary notification's `when` uses.

The server name is carried in the payload, and is shown as the secondary
line only when no call-start timestamp is available. With the timer active,
HyperOS's IM text component takes its one secondary line for the timer.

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
