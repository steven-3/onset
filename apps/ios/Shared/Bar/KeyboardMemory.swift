import Foundation

/// What the keyboard remembers for itself. Its own store, because without Full Access it cannot
/// write to the one it shares with the app.
struct KeyboardMemory {
    private let store: UserDefaults
    init(_ store: UserDefaults = .standard) { self.store = store }

    /// The size to open in: the one chosen in the app, else the last one.
    func opening(_ preferences: Preferences = Preferences()) -> KeyboardSize { preferences.keyboardOpensAs ?? size }

    var size: KeyboardSize {
        get { store.string(forKey: "size").flatMap(KeyboardSize.init) ?? .compact }
        nonmutating set { store.set(newValue.rawValue, forKey: "size") }
    }

    /// Numbers only: see `ThumbMiss`.
    var thumbs: ThumbMiss {
        get { (store.array(forKey: "thumbs") as? [Float]).flatMap(ThumbMiss.init) ?? ThumbMiss() }
        nonmutating set { store.set(newValue.numbers, forKey: "thumbs") }
    }
}
