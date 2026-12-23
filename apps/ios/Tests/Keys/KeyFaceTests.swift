import CoreGraphics
import Testing
@testable import Onset

@Suite struct KeyFaceTests {
    private func face(_ kind: KeyKind, width: CGFloat = 33.33, returnKey: ReturnKey = ReturnKey(), isLandscape: Bool = false,
                      isShifted: Bool = false, x: CGFloat = 0) -> KeyFace {
        KeyFace(.init(kind: kind, frame: CGRect(x: x, y: 0, width: width, height: 43), touchArea: .zero),
                isShifted: isShifted, returnKey: returnKey, isLandscape: isLandscape)
    }

    @Test func lowerCaseIsLargerAndLighterThanCapitals() {
        let small = face(.character("g")), capital = face(.character("g"), isShifted: true)
        #expect(small.size == 25 && small.isLight && small.baseline == 28)
        #expect(capital.size == 23 && !capital.isLight && capital.baseline == 28 && capital.content == .text("G"))
        #expect(face(.character("g"), isLandscape: true).size == 22 && face(.character("5"), isLandscape: true).size == 20)
    }

    @Test func theSpaceBarIsBlank() { #expect(face(.space).content == .nothing) }

    @Test func returnIsBlueOnlyWhereItEndsTheMatter() {
        let search = ReturnKey(symbol: "magnifyingglass", name: "Search", isMain: true)
        #expect(face(.returnKey).plate == .key && face(.returnKey).content == .symbol("return"))
        #expect(face(.returnKey, returnKey: search).plate == .main && face(.returnKey, returnKey: search).content == .symbol("magnifyingglass"))
        var off = search
        off.isEnabled = false
        #expect(face(.returnKey, returnKey: off).plate == .off && face(.returnKey, returnKey: off).isOff)
        #expect(face(.returnKey, returnKey: ReturnKey(isEnabled: false)).plate == .key)
    }

    /// 123 is smaller in the place of shift, whatever the keys measure on this phone.
    @Test func theNumbersKeyIsSmallerInThePlaceOfShift() {
        for width in [CGFloat(43.33), 48.33] {
            let key = KeyLayout.Key(kind: .layer(.numbers), frame: CGRect(x: 6.67, y: 0, width: width, height: 39), touchArea: .zero)
            #expect(KeyFace(key, layer: .letters).size == 19 && KeyFace(key, layer: .symbols).size == 16)
        }
    }

    /// Apple’s blue key turns into a plain one under a finger, the grey one stays.
    @Test func aBlueKeyIsPlainWhileItIsHeld() {
        let go = ReturnKey(symbol: "arrow.right", name: "Go", isMain: true)
        #expect(face(.returnKey, returnKey: go).pressed.plate == .mainHeld)
        var off = go
        off.isEnabled = false
        #expect(face(.returnKey, returnKey: off).pressed.plate == .off)
    }

    /// Apple centres a letter on its key at whole points and then moves the key to whole pixels.
    @Test func aLetterStandsWhereItsKeyWasBeforeItMovedToPixels() {
        #expect(abs(face(.character("a"), x: 26.33).nudge + 0.33) < 0.01)
        #expect(abs(face(.character("s"), x: 65.67).nudge - 0.33) < 0.01)
        #expect(face(.character("q"), x: 7).nudge == 0)
        #expect(face(.character("a"), x: 26.33).inPopover(baseline: 46, isLandscape: false, scale: 1).nudge == 0)
    }

    /// Measured on Apple’s keyboard: beside space it is smaller and 4 higher than beside the comma.
    @Test func aFullStopBesideSpaceStandsHigher() {
        #expect(face(.character("."), width: 43.33).baseline == 26.4 && face(.character("."), width: 33.33).size == 23)
        #expect(face(.character("."), width: 49.33).baseline == 31 && face(.character("."), width: 59.67).size == 27)
    }

    @Test func deleteIsFilledWhileItIsHeld() {
        #expect(face(.delete).pressed.content == .symbol("delete.left.fill"))
        #expect(face(.shift).pressed == face(.shift))
    }
}
