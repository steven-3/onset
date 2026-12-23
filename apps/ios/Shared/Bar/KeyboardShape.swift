import CoreGraphics
import Observation

/// Sizes of the bar and the keyboard around it, in points. Follows section 3 and 14 of DESIGN.md.
struct BarMetrics: Equatable {
    var size: KeyboardSize
    var isLandscape = false
    /// 0 for the standard text size and below, 3 for the largest the bar follows.
    var textStep = 0

    private var step: CGFloat { isLandscape ? 0 : CGFloat(min(3, max(0, textStep))) }
    private var isFull: Bool { size == .full }

    /// Small, because iOS mostly adds 17 of its own above, and does not say when.
    var top: CGFloat { isFull && !isLandscape ? 3 : 4 }
    var barHeight: CGFloat {
        isLandscape ? 36 : (isFull ? Tokens.Size.barFull : Tokens.Size.barCompact) + 4 * step
    }
    var tallHeight: CGFloat { isLandscape ? 60 : Tokens.Size.barTall + 8 * step }
    /// Dictate, X and Stop.
    var control: CGFloat {
        isLandscape ? 30 : (isFull ? Tokens.Size.barControlFull : Tokens.Size.barControlCompact) + 4 * step
    }
    var tallControl: CGFloat { isLandscape ? 36 : Tokens.Size.barControlCompact + 4 * step }
    var inset: CGFloat { (barHeight - control) / 2 }
    var tallInset: CGFloat { 8 }

    func height(isTall: Bool) -> CGFloat { isTall ? tallHeight : barHeight }
    func radius(isTall: Bool) -> CGFloat { isTall ? Tokens.Size.cardRadius : barHeight / 2 }

    var dictateWidth: CGFloat { isLandscape ? 104 : (isFull ? 112 : 124) + 14 * step }
    let microphoneWidth: CGFloat = 56
    /// From the left end of the bar to the mark at rest.
    var markLead: CGFloat { isFull || isLandscape ? 14 : 16 }
    var markHeight: CGFloat { 18 * growth }
    /// The X in its circle.
    var cross: CGFloat { control * 0.375 }
    var waveHeight: CGFloat { isLandscape ? 22 : (isFull ? 28 : 32) + 4 * step }
    var waveLead: CGFloat { inset + control + 12 }

    private var growth: CGFloat { 1 + step * 2 / 17 }
    /// Text of the buttons in the bar.
    var text: CGFloat { isLandscape ? 15 : (isFull ? 16 : 17) * growth }
    var quietText: CGFloat { isLandscape ? 14 : 15 * growth }
    var smallText: CGFloat { 13 * growth }
    var liveText: CGFloat { isLandscape ? 15 : 17 * growth }
    /// The system font’s own line, so that two lines fill their room exactly.
    var liveLine: CGFloat { liveText * 1.193 }
    /// A notice has more to say in the same room, so it stops growing earlier.
    var noticeText: CGFloat { min(17, quietText) }
    var noticeLine: CGFloat { min(14, smallText) }

    func sideWidth(_ side: SidePiece) -> CGFloat {
        let width: CGFloat = switch side {
        case .undo: isFull || isLandscape ? 90 : 98
        case .restore: isFull || isLandscape ? 102 : 112
        }
        return width * growth
    }

    /// The bar's touch area reaches to halfway between it and the first row of keys.
    func stripHeight(isTall: Bool) -> CGFloat { top + height(isTall: isTall) + (isLandscape ? 2.5 : Tokens.Size.rowGap / 2) }
    var keysHeight: CGFloat {
        if isLandscape { return isFull ? 138.5 : 39.5 }
        return isFull ? 214.5 : 106.5
    }
    /// Around the mode tiles: from the bar, across and down.
    var tileGap: CGFloat { isLandscape ? 6 : 8 }
    func keyboardHeight(isTall: Bool) -> CGFloat { stripHeight(isTall: isTall) + keysHeight }
}

/// The size of the keyboard now, and what there is to know about the room it has.
@Observable
final class KeyboardShape {
    private(set) var size: KeyboardSize
    var isLandscape = false
    var textStep = 0
    @ObservationIgnored private let memory: KeyboardMemory

    init(memory: KeyboardMemory = KeyboardMemory()) {
        self.memory = memory
        size = memory.opening()
    }

    var metrics: BarMetrics { BarMetrics(size: size, isLandscape: isLandscape, textStep: textStep) }

    /// `isRemembered` is false for a field that only wants numbers: it says nothing about taste.
    func change(to size: KeyboardSize, isRemembered: Bool = true) {
        if isRemembered { memory.size = size }
        if size != self.size { self.size = size }
    }

    /// A finger pulled the bar up or down, 40 points or as a flick. Returns whether that was enough.
    func pull(up distance: CGFloat, speed: CGFloat = 0) -> Bool {
        guard abs(distance) >= 40 || abs(speed) > 300 else { return false }
        change(to: (abs(speed) > 300 ? speed : distance) > 0 ? .full : .compact)
        return true
    }
}
