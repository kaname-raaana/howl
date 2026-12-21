// Writes the design tokens that the widget extension draws with, from
// crates/howl-ui/tokens.json, as howl-ui's build.rs does for the app: the
// colors of the dark theme, as the Dynamic Island is always dark and the
// lock screen shows the activity on the same dark ground, and the phone's
// metrics.
// Usage: xcrun swift tokens.swift <tokens.json> <out.swift>

import Foundation

let args = CommandLine.arguments
let json = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: args[1])))
let root = json as! [String: Any]

func tokens(_ group: String) -> [[String: Any]] {
    (root[group] as! [String: Any])["tokens"] as! [[String: Any]]
}

func camel(_ name: String) -> String {
    let parts = name.split(separator: "-")
    return parts[0] + parts.dropFirst().map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined()
}

let colors = tokens("color")

/// A color's CSS in the dark theme, following `{name}` references.
func css(_ value: Any) -> String {
    let s = (value as? [String: String])?["dark"] ?? value as! String
    guard s.hasPrefix("{") else { return s }
    let name = String(s.dropFirst().dropLast())
    return css(colors.first { $0["name"] as! String == name }!["value"]!)
}

/// `#RRGGBB` or `rgba(r,g,b,a)` as red, green, blue and opacity in 0...1.
func rgba(_ css: String) -> [Double] {
    if css.hasPrefix("#") {
        let v = Int(css.dropFirst(), radix: 16)!
        return [v >> 16, v >> 8 & 0xff, v & 0xff].map { Double($0) / 255 } + [1]
    }
    let parts = css.dropFirst(5).dropLast().split(separator: ",").map {
        Double($0.trimmingCharacters(in: .whitespaces))!
    }
    precondition(parts.count == 4, "unknown color \(css)")
    return parts[..<3].map { $0 / 255 } + [parts[3]]
}

var out = "// Written by tokens.swift from crates/howl-ui/tokens.json.\n\nimport SwiftUI\n\n"
out += "enum Palette {\n"
for t in colors {
    let c = rgba(css(t["value"]!)).map { String(format: "%.4f", $0) }
    out += "    static let \(camel(t["name"] as! String)) = Color(.sRGB, red: \(c[0]), green: \(c[1]), blue: \(c[2]), opacity: \(c[3]))\n"
}
out += "}\n\nenum Phone {\n"
for t in tokens("phone") {
    let value = (t["value"] as! String).replacingOccurrences(of: "px", with: "")
    out += "    static let \(camel(t["name"] as! String)): CGFloat = \(value)\n"
}
out += "}\n"
try out.write(toFile: args[2], atomically: true, encoding: .utf8)
