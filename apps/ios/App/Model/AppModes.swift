import OnsetText

/// The modes, asked from the engine once.
enum AppModes {
    static let all = modes()

    static func mode(_ id: String) -> ModeInfo? { all.first { $0.id == id } }
    static func name(_ id: String) -> String { mode(id)?.name ?? id.capitalized }
}

/// The sentence the Modes screen shows, the one every mode’s example is written from.
enum ModeSample {
    static let said = "Um, can we, like, move the meeting to two PM?"
}
