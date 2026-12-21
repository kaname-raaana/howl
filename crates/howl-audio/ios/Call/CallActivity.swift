// The call's Live Activity: the data that the app gives and the widget
// extension draws. Both compile this file, and ActivityKit matches their
// copies by type name. src/call_activity.rs makes the content.

import ActivityKit
import Foundation

public struct HowlCallAttributes: ActivityAttributes {
    public struct ContentState: Codable, Hashable {
        public var title: String
        /// Empty before the room names one.
        public var channel: String
        public var server: String
        /// The call's start, which its timer counts from.
        public var since: Date?
        /// `nil` shows no microphone key.
        public var mic: Mic?
        /// `nil` shows no leave key.
        public var leave: Key?
    }

    public struct Mic: Codable, Hashable {
        public var muted: Bool
        public var key: Key
    }

    /// `press` names the Darwin notification that a press posts and the
    /// app listens for.
    public struct Key: Codable, Hashable {
        public var label: String
        public var press: String
    }

    public init() {}
}
