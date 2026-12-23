import Foundation

/// The addresses that open Onset at the right place.
enum OutsideLink: Equatable {
    /// From the keyboard: listen at once, and hand the words back to it. `isPrivate`: they are for a
    /// password, a one-time code or a card number.
    case listen(mode: String?, isPrivate: Bool = false)
    /// From the Live Activity: show the dictation that runs.
    case show
    /// From the Live Activity: copy what iOS refused to copy in the background.
    case copy

    static let scheme = "onset"

    init?(_ url: URL) {
        guard url.scheme?.lowercased() == Self.scheme else { return nil }
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
        switch url.host()?.lowercased() {
        case "listen":
            self = .listen(
                mode: items?.first { $0.name == "mode" }?.value.flatMap { $0.isEmpty ? nil : $0 },
                isPrivate: items?.contains { $0.name == "private" } == true)
        case "show": self = .show
        case "copy": self = .copy
        default: return nil
        }
    }

    var url: URL {
        var parts = URLComponents()
        parts.scheme = Self.scheme
        switch self {
        case .listen(let mode, let isPrivate):
            parts.host = "listen"
            let items = [mode.map { URLQueryItem(name: "mode", value: $0) }, isPrivate ? URLQueryItem(name: "private", value: "1") : nil]
                .compactMap { $0 }
            if !items.isEmpty { parts.queryItems = items }
        case .show: parts.host = "show"
        case .copy: parts.host = "copy"
        }
        return parts.url!
    }
}

extension LinkFolder {
    /// Whether the app listens right now, for a process that only reads.
    var appIsListening: Bool {
        guard let beat = read(Beat.self, from: .appPulse), LinkClock.age(of: beat.at) < LinkTiming().deadAfter,
              let dictation = read(AppNote.self, from: .app)?.dictation else { return false }
        return dictation.end == nil
    }
}
