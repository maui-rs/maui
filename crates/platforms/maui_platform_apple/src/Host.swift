import Foundation

struct SemanticPeer: Decodable, Identifiable {
    let id, label, role, value, description: String
    let x, y, width, height: Double
    let click, focus, disabled: Bool
    let actions: [String]
    let selected, checked: Bool?
    var adjustable: Bool { actions.contains("increment") || actions.contains("decrement") }
}

struct EditorValue: Decodable {
    let text: String
    let start, end: Int
}

struct HostState: Decodable {
    let semantics: [SemanticPeer]?
    let editor: EditorValue?
    let session: Int
    let password: Bool
    let action: String
    let multiline: Bool
}

@MainActor enum Host {
    static func send(_ message: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        data.withUnsafeBytes { bytes in
            _ = maui_apple_exchange(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, nil)
        }
    }
    static func poll() -> HostState? {
        var count = 0
        guard let ptr = maui_apple_exchange(nil, 0, &count) else { return nil }
        return try? JSONDecoder().decode(HostState.self, from: Data(bytes: ptr, count: count))
    }
    static func edit(_ text: String, session: Int, start: Int? = nil, end: Int? = nil,
                     mark: [Int]? = nil, confirm: Bool = false) {
        var event: [String: Any] = ["type":confirm ? "confirm" : "edit", "session":session, "text":text,
                                    "start": start ?? text.utf16.count, "end": end ?? text.utf16.count]
        if let mark { event["mark"] = mark }
        send(event)
    }
    static func settings(dark: Bool, scale: CGFloat, rtl: Bool, reduce: Bool, contrast: Bool, reader: Bool) {
        send(["type":"settings", "dark":dark, "scale":scale, "rtl":rtl, "reduce":reduce,
              "contrast":contrast, "locale":Locale.preferredLanguages.first ?? "", "accessibility":true,
              "reader":reader, "insets":reportsInsets, "entry":true, "urls":true,
              "memory": supportsMemoryWarnings])
    }
    #if os(tvOS)
    private static let reportsInsets = true
    private static let supportsMemoryWarnings = true
    #else
    private static let reportsInsets = false
    private static let supportsMemoryWarnings = false
    #endif
}
