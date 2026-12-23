import InflectCore
import SwiftUI

/// What is picked in a list of modes: Auto, or one mode for every app. The core says which settings
/// that is (`pick.rs`).
typealias ModePick = FfiModePick

extension Settings {
    var picked: ModePick { pickedMode(settings: record) }
    mutating func pick(_ pick: ModePick) { take(pickMode(settings: record, pick: pick)) }

    /// The mode of the apps Auto has no other one for. It can be read and changed on any pick.
    var otherApps: ModeId {
        get { ModeId(otherAppsMode(settings: record)) }
        set { take(setOtherAppsMode(settings: record, id: newValue.value)) }
    }

    private mutating func take(_ value: FfiSettings) {
        mode = ModeId(value.mode)
        modeForOtherApps = value.modeForOtherApps.map { ModeId($0) }
        appStyles.enabled = value.appStyles.enabled
    }

    func modeName(_ id: ModeId) -> String {
        modes.first { $0.id == id }?.name ?? Style.allCases.first { $0.modeId == id }?.name
            ?? (id == "raw" ? "Raw" : id.value)
    }
    var pickedName: String {
        switch picked {
        case .auto: CoreCopy.modeAuto
        case .mode(let id): modeName(ModeId(id))
        }
    }
}

extension Mode {
    var pick: ModePick { .mode(id: id.value) }
}

extension Store {
    func pick(_ pick: ModePick) { update { $0.pick(pick) } }
    var pick: Binding<ModePick> { Binding(get: { self.settings.picked }, set: { self.pick($0) }) }
    var pickedName: String { settings.pickedName }

    /// What a dictation started now becomes, for the popover.
    var modeInUse: String {
        let auto = settings.picked == .auto
        let mode = auto ? modeName(autoHere.map { ModeId($0.modeId) } ?? settings.otherApps) : pickedName
        return InflectCore.modeInUse(onAuto: auto, mode: mode, app: autoHere?.appName)
    }
    /// Asks which app is in front and what Auto does there. The answer comes a moment later.
    func lookAtAppInFront() {
        autoHere = nil
        Task { autoHere = try? await engine.autoHere() }
    }
}
