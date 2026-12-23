import Foundation
import Testing
@testable import Onset

struct CompareKeyboardsTests {
    /// Made up, in the shape of the format Apple documents.
    @Test func theNumbersOfAKeyboardAreReadFromItsFiles() throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(throws: (any Error).self) { try AppleKeys.read(folder).get() }

        let haptics = folder.appending(path: "Generic/Haptics"), pattern = haptics.appending(path: "Patterns/tap.ahap")
        for name in ["Library", "Patterns"] {
            try FileManager.default.createDirectory(at: haptics.appending(path: name), withIntermediateDirectories: true)
        }
        try Data("""
            {"Version": 1.0, "Configuration": {"Locality": "Somewhere"}, "Pattern": [
              {"Event": {"Time": 0.0, "EventType": "HapticTransient", "EventParameters": [
                {"ParameterID": "HapticIntensity", "ParameterValue": 0.25}, {"ParameterID": "HapticSharpness", "ParameterValue": 0.75}]}},
              {"Event": {"Time": 0.01, "EventType": "AudioCustom", "EventWaveformPath": "../sounds/tick.caf", "EventParameters": [
                {"ParameterID": "AudioVolume", "ParameterValue": 0.5}]}}]}
            """.utf8).write(to: pattern)
        try PropertyListSerialization.data(
            fromPropertyList: ["KeyboardOne": pattern.path, "KeyboardTwo": "/nowhere.ahap", "Button": pattern.path], format: .binary, options: 0
        ).write(to: haptics.appending(path: "Library/hapticpatternlibrary.plist"))

        let lines = try AppleKeys.read(folder).get().split(separator: "\n")
        #expect(lines.count == 2)
        #expect(lines.first == "KeyboardOne: HapticTransient HapticIntensity 0.25 HapticSharpness 0.75; AudioCustom tick.caf at 0.01 s AudioVolume 0.5; Locality Somewhere")
        #expect(lines.last?.hasPrefix("KeyboardTwo: ") == true)
    }

    @Test func aKeyIsKnownByWhatItDoesToTheText() {
        for (old, new, kind) in [("", "a", KeyMeasure.Kind.letters), ("a", "a ", .spaces), ("a ", "a. ", .spaces), ("a ", "a.", .spaces), ("ab", "a", .deletes)] {
            #expect(KeyMeasure.Kind(from: old, to: new) == kind)
        }
    }

    /// Ten keys a second apart: a click at 4 kHz and a tap at 150 Hz of known size, one letter twice as loud.
    @Test func clicksAndTapsAreMeasuredApart() throws {
        var measure = KeyMeasure()
        measure.soundBegan = 100
        measure.sound = Array(repeating: 0, count: Int(12 * KeyMeasure.rate))
        for key in 0..<10 {
            let time = 101 + Double(key), loud: Float = key == 3 ? 2 : 1
            let start = Int((time - 0.1 - 100) * KeyMeasure.rate)
            for frame in 0..<72 { measure.sound[start + frame] += loud * 0.1 * Float(sin(2 * .pi * 4000 * Double(frame) / KeyMeasure.rate)) }
            for frame in 0..<480 { measure.sound[start + frame] += 0.02 * Float(sin(2 * .pi * 150 * Double(frame) / KeyMeasure.rate)) }
            for step in -40...40 { measure.shakes.append((time + Double(step) / 100, SIMD3(0, 0, step == -10 ? -1.05 : -1))) }
            measure.keys.append((time, .letters))
        }
        // Its sound had not arrived when the page was left.
        measure.keys.append((111.9, .letters))
        #expect(!measure.isDone)

        let numbers = measure.numbers()
        let letters = try #require(numbers[.letters])
        #expect(numbers.count == 1 && letters.keys == 10)
        #expect(abs(letters.click + 20) < 2)
        #expect(abs(letters.hum + 34) < 4)
        #expect((20...40).contains(letters.humMilliseconds))
        #expect(abs(letters.shake - 0.05) < 0.001)

        var louder = measure
        louder.sound = louder.sound.map { $0 * 1.6 }
        #expect(abs(try #require(louder.numbers()[.letters]).click - letters.click - 4.08) < 0.05)
        #expect(KeyMeasure.report([("One", numbers)]).hasPrefix("One\nLetters (10): click -"))
    }
}
