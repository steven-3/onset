import CoreGraphics
import Observation

/// Sizes of the bar and the keyboard around it, in points. Follows section 3 and 14 of DESIGN.md.
struct BarMetrics: Equatable {
    var size: KeyboardSize
    var isLandscape = false
    var isPad = false
    /// 0 for the standard text size and below, 3 for the largest the bar follows.
    var textStep = 0

    private var step: CGFloat { isLandscape ? 0 : CGFloat(min(3, max(0, textStep))) }
    private var isFull: Bool { size == .full }

    private var rows: KeyRows { KeyRows(isFull ? .letters : .compact, isLandscape: isLandscape, isPad: isPad) }

    /// Small, because iOS mostly adds 17 of its own above, and does not say when.
    var top: CGFloat { isFull && !isLandscape ? (isPad ? Tokens.Space.bar : Tokens.Space.small) : Tokens.Space.unit }
    /// Between the bar and the keys. In Full a popover has to fit above the first row.
    private var gap: CGFloat {
        switch (isFull, isLandscape) {
        case (true, false): isPad ? Tokens.Size.rowGap : 19
        case (false, false): Tokens.Size.rowGap
        case (true, true): 8
        case (false, true): 6
        }
    }
    /// The bar’s sides line up with the outer keys.
    var margin: CGFloat { isLandscape ? Tokens.Size.keyMarginLandscape : Tokens.Size.keyMargin }
    var barHeight: CGFloat {
        isLandscape ? Tokens.Size.barLandscape : (isFull ? Tokens.Size.barFull : Tokens.Size.barCompact) + 4 * step
    }
    var tallHeight: CGFloat { isLandscape ? Tokens.Size.barTallLandscape : Tokens.Size.barTall + 8 * step }
    /// Dictate, X and Stop.
    var control: CGFloat {
        isLandscape ? Tokens.Size.barControlLandscape : (isFull ? Tokens.Size.barControlFull : Tokens.Size.barControlCompact) + 4 * step
    }
    var tallControl: CGFloat { isLandscape ? Tokens.Size.barLandscape : Tokens.Size.barControlCompact + 4 * step }
    var inset: CGFloat { (barHeight - control) / 2 }
    var tallInset: CGFloat { Tokens.Space.small }

    func height(isTall: Bool) -> CGFloat { isTall ? tallHeight : barHeight }
    func radius(isTall: Bool) -> CGFloat { isTall ? Tokens.Size.cardRadius : barHeight / 2 }

    var dictateWidth: CGFloat {
        isLandscape ? Tokens.Size.dictateLandscape : (isFull ? Tokens.Size.dictateFull : Tokens.Size.dictateCompact) + 14 * step
    }
    let microphoneWidth = Tokens.Size.dictateNarrow
    /// From the left end of the bar to what stands there without a button around it.
    var lead: CGFloat { isFull || isLandscape ? Tokens.Size.barLeadFull : Tokens.Size.barLead }
    var waveHeight: CGFloat { isLandscape ? Tokens.Size.waveLandscape : isFull ? Tokens.Size.waveFull : Tokens.Wave.waveformMax }

    private var growth: CGFloat { 1 + step * 2 / 17 }
    /// Text of the buttons in the bar.
    var text: CGFloat { isLandscape ? Tokens.Size.barTextLandscape : (isFull ? Tokens.Size.barTextFull : Tokens.Size.barText) * growth }
    /// Apple’s, in both directions of the phone.
    var suggestionText: CGFloat { Tokens.Size.barText * growth }
    var quietText: CGFloat { isLandscape ? Tokens.Size.barQuietTextLandscape : Tokens.Size.barQuietText * growth }
    var smallText: CGFloat { Tokens.Size.barSmallText * growth }
    var liveText: CGFloat { isLandscape ? Tokens.Size.barTextLandscape : Tokens.Size.barText * growth }
    /// The line above the live words.
    var smallLine: CGFloat { Tokens.Size.barSmallText + (isLandscape ? 1 : 2) }
    /// The system font’s own line, so that two lines fill their room exactly.
    var liveLine: CGFloat { liveText * 1.193 }
    /// A notice has more to say in the same room, so it stops growing earlier.
    var noticeText: CGFloat { min(Tokens.Size.barText, quietText) }
    var noticeLine: CGFloat { min(Tokens.Size.barQuietTextLandscape, smallText) }

    func sideWidth(_ side: SidePiece) -> CGFloat {
        let width: CGFloat = switch side {
        case .undo: isFull || isLandscape ? Tokens.Size.undoFull : Tokens.Size.undoCompact
        case .restore: isFull || isLandscape ? Tokens.Size.restoreFull : Tokens.Size.restoreCompact
        }
        return width * growth
    }

    /// The bar has everything above the place where the first row begins to listen.
    func stripHeight(isTall: Bool) -> CGFloat { top + height(isTall: isTall) + gap - rows.firstReach }
    var keysHeight: CGFloat { rows.touchHeight }
    /// Around the mode tiles: from the bar, across and down.
    var tileGap: CGFloat { isLandscape ? Tokens.Space.tight : Tokens.Space.small }
    func keyboardHeight(isTall: Bool) -> CGFloat { stripHeight(isTall: isTall) + keysHeight }
}

/// The size of the keyboard now, and what there is to know about the room it has.
@Observable
final class KeyboardShape {
    private(set) var size: KeyboardSize
    var isLandscape = false
    var isPad = false
    var textStep = 0
    @ObservationIgnored private let memory: KeyboardMemory

    init(memory: KeyboardMemory = KeyboardMemory()) {
        self.memory = memory
        size = memory.opening()
    }

    var metrics: BarMetrics { BarMetrics(size: size, isLandscape: isLandscape, isPad: isPad, textStep: textStep) }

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
