// The call's Live Activity on the lock screen and in the Dynamic Island.
// Every word comes from the app in the activity's content; colors and
// sizes come from Tokens.swift, which tokens.swift writes at build time.

import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct HowlWidgets: WidgetBundle {
    var body: some Widget {
        CallActivity()
    }
}

/// A key's press. iOS runs it in this extension, as the app's bundle has
/// no App Intents metadata, so it relays the press to the app, which
/// runs through the call (audio background mode).
struct CallKeyIntent: LiveActivityIntent {
    // Identifiers only: the intent is not discoverable, so no one sees them.
    static var title: LocalizedStringResource = "CallKeyIntent"
    static var isDiscoverable = false

    @Parameter(title: "press")
    var press: String

    init() {}

    init(press: String) {
        self.press = press
    }

    func perform() async throws -> some IntentResult {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(press as CFString), nil,
            nil, true)
        return .result()
    }
}

typealias State = HowlCallAttributes.ContentState

struct CallActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: HowlCallAttributes.self) { context in
            LockScreen(state: context.state)
                .activityBackgroundTint(Palette.surfaceWindow)
                .activitySystemActionForegroundColor(Palette.textPrimary)
        } dynamicIsland: { context in
            let state = context.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    MicSymbol(mic: state.mic).font(.system(size: Phone.iconCall))
                        .islandSide(.leading)
                }
                DynamicIslandExpandedRegion(.center) {
                    VStack(spacing: 0) {
                        Text(heading(state)).font(.system(size: Phone.emphasis, weight: .bold))
                            .foregroundStyle(Palette.textPrimary).lineLimit(1)
                        Text(state.server).font(.system(size: Phone.caption))
                            .foregroundStyle(Palette.textSecondary).lineLimit(1)
                    }
                }
                DynamicIslandExpandedRegion(.trailing) {
                    CallTimer(since: state.since).islandSide(.trailing)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    Keys(state: state)
                }
            } compactLeading: {
                MicSymbol(mic: state.mic)
            } compactTrailing: {
                Text(state.channel).font(.system(size: Phone.caption, weight: .semibold))
                    .foregroundStyle(Palette.textPrimary).lineLimit(1).frame(maxWidth: Phone.islandChannel)
            } minimal: {
                MicSymbol(mic: state.mic)
            }
        }
    }
}

extension View {
    /// The expanded island's mic and timer: each centered in its region's
    /// height, so the two share a line, and as far in from its side. iOS
    /// clips the regions' content along the island's rounded corners, so
    /// the timer keeps clear of the top corner.
    func islandSide(_ edge: HorizontalEdge) -> some View {
        frame(maxHeight: .infinity)
            .padding(edge == .leading ? .leading : .trailing, Phone.tileGap)
    }
}

/// The channel, or before the room names one, the title.
func heading(_ state: State) -> String {
    state.channel.isEmpty ? state.title : state.channel
}

struct MicSymbol: View {
    let mic: HowlCallAttributes.Mic?

    var body: some View {
        switch mic?.muted {
        case .some(true): Image(systemName: "mic.slash.fill").foregroundStyle(Palette.danger)
        case .some(false): Image(systemName: "mic.fill").foregroundStyle(Palette.accent)
        case .none: Image(systemName: "waveform").foregroundStyle(Palette.textPrimary)
        }
    }
}

/// Counts from the call's start by itself, with no update.
struct CallTimer: View {
    let since: Date?

    var body: some View {
        if let since {
            Text(timerInterval: since...Date.distantFuture, countsDown: false)
                .font(.system(size: Phone.emphasis, weight: .semibold)).monospacedDigit()
                .foregroundStyle(Palette.textSecondary)
                .multilineTextAlignment(.trailing)
                .frame(width: Phone.islandTimer, alignment: .trailing)
        }
    }
}

/// The call's mic and leave keys. Only the leave key is solid red, so
/// solid red always means the heaviest action; a muted mic shows red in
/// its symbol alone.
struct Keys: View {
    let state: State

    var body: some View {
        HStack(spacing: Phone.tileGap) {
            if let mic = state.mic {
                KeyButton(
                    key: mic.key, symbol: mic.muted ? "mic.slash.fill" : "mic.fill",
                    fill: Palette.fillKey, ink: Palette.textPrimary,
                    symbolInk: mic.muted ? Palette.danger : Palette.textPrimary)
            }
            if let leave = state.leave {
                KeyButton(
                    key: leave, symbol: "phone.down.fill", fill: Palette.danger,
                    ink: Palette.dangerOn, symbolInk: Palette.dangerOn)
            }
        }
    }
}

struct KeyButton: View {
    let key: HowlCallAttributes.Key
    let symbol: String
    let fill: Color
    let ink: Color
    let symbolInk: Color

    var body: some View {
        Button(intent: CallKeyIntent(press: key.press)) {
            HStack(spacing: Phone.iconText) {
                Image(systemName: symbol).font(.system(size: Phone.iconSmallKey))
                    .foregroundStyle(symbolInk)
                Text(key.label).lineLimit(1)
            }
            .font(.system(size: Phone.emphasis, weight: .semibold))
            .foregroundStyle(ink)
            .frame(maxWidth: .infinity, minHeight: Phone.hit)
            .background(fill, in: Capsule())
        }
        .buttonStyle(.plain)
    }
}

struct LockScreen: View {
    let state: State

    func name(_ text: String) -> some View {
        Text(text).font(.system(size: Phone.emphasis, weight: .bold))
            .foregroundStyle(Palette.textPrimary).lineLimit(1)
    }

    var server: some View {
        Text(state.server).font(.system(size: Phone.caption))
            .foregroundStyle(Palette.textSecondary).lineLimit(1)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Phone.tileGap) {
            HStack(spacing: Phone.rowGap) {
                MicSymbol(mic: state.mic).font(.system(size: Phone.iconRow))
                // The server's name only where it leaves the channel's whole.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Phone.tagGap) {
                        name(heading(state)).fixedSize()
                        server.fixedSize()
                    }
                    name(heading(state))
                }
                Spacer(minLength: 0)
                CallTimer(since: state.since)
            }
            Keys(state: state)
        }
        .padding(Phone.page)
    }
}
