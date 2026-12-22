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
}
