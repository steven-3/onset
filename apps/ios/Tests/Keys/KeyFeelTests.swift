import Foundation
import Testing
@testable import Onset

@Suite struct KeyFeelTests {
    @Test(arguments: [KeyFeel.strengths.lowerBound, KeyFeel.strength, KeyFeel.strengths.upperBound])
    func everyKeyFeelsLikeALetterAndSpaceSofter(_ strength: Float) {
        let letter = KeyFeel.tap(.character, strength: strength), space = KeyFeel.tap(.space, strength: strength)
        for press in KeyPress.allCases where ![.space, .cursor].contains(press) {
            #expect(KeyFeel.tap(press, strength: strength) == letter)
        }
        #expect(letter.strength == strength)
        #expect(space.strength < letter.strength && space.strength > 0)
        #expect(space.sharpness == letter.sharpness)
    }

    @Test func theStrengthSomebodyChoseIsKept() throws {
        let name = UUID().uuidString, store = try #require(UserDefaults(suiteName: name))
        defer { store.removePersistentDomain(forName: name) }
        let preferences = Preferences(store)
        #expect(preferences.tapStrength == KeyFeel.strength)
        preferences.tapStrength = 0.22
        #expect(Preferences(store).tapStrength == 0.22)
    }
}
