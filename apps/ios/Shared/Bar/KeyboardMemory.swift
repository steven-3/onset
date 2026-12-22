import Foundation

/// What the keyboard remembers for itself. Its own store, because without Full Access it cannot
/// write to the one it shares with the app.
struct KeyboardMemory {
    private let store: UserDefaults
    init(_ store: UserDefaults = .standard) { self.store = store }

    var size: KeyboardSize {
        get { store.string(forKey: "size").flatMap(KeyboardSize.init) ?? .compact }
        nonmutating set { store.set(newValue.rawValue, forKey: "size") }
    }
    /// When the user last went to the app to dictate there.
    var handedOffAt: Date? {
        get { store.object(forKey: "handed_off_at") as? Date }
        nonmutating set { store.set(newValue, forKey: "handed_off_at") }
    }
}
