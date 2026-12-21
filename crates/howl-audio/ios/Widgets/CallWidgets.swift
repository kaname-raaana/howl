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
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(heading(state)).font(.system(size: Phone.emphasis, weight: .semibold))
                        .foregroundStyle(Palette.textPrimary).lineLimit(1)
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

/// The call bar's mic and leave keys, filled as the app fills them.
struct Keys: View {
    let state: State

    var body: some View {
        HStack(spacing: Phone.tileGap) {
            if let mic = state.mic {
                KeyButton(
                    key: mic.key, symbol: mic.muted ? "mic.slash.fill" : "mic.fill",
                    fill: mic.muted ? Palette.danger : Palette.fillKey,
                    ink: mic.muted ? Palette.dangerOn : Palette.textPrimary)
            }
            if let leave = state.leave {
                KeyButton(
                    key: leave, symbol: "phone.down.fill", fill: Palette.dangerSoft,
                    ink: Palette.danger)
            }
        }
    }
}

struct KeyButton: View {
    let key: HowlCallAttributes.Key
    let symbol: String
    let fill: Color
    let ink: Color

    var body: some View {
        Button(intent: CallKeyIntent(press: key.press)) {
            HStack(spacing: Phone.iconText) {
                Image(systemName: symbol).font(.system(size: Phone.iconSmallKey))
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

    var body: some View {
        VStack(alignment: .leading, spacing: Phone.tileGap) {
            HStack(spacing: Phone.rowGap) {
                MicSymbol(mic: state.mic).font(.system(size: Phone.iconRow))
                Text(heading(state)).font(.system(size: Phone.emphasis, weight: .semibold))
                    .foregroundStyle(Palette.textPrimary).lineLimit(1)
                Spacer()
                if !state.channel.isEmpty {
                    Text(state.title).font(.system(size: Phone.caption))
                        .foregroundStyle(Palette.textSecondary).lineLimit(1)
                }
            }
            Keys(state: state)
        }
        .padding(Phone.page)
    }
}
