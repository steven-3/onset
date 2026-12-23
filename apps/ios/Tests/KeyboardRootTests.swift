import Foundation
import Testing

struct KeyboardRootTests {
    /// Where all of a keyboard is fully clear iOS gives it no touch, and every tap between two keys
    /// is lost. Nothing on a Mac shows that, so this reads the file. `KeyboardTaps` in `UITests` taps.
    @Test func theRootOfTheKeyboardIsNotFullyClear() throws {
        let folder = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../Keyboard")
        let root = try String(contentsOf: folder.appending(path: "KeyboardView.swift"), encoding: .utf8)
        let controller = try String(contentsOf: folder.appending(path: "KeyboardController.swift"), encoding: .utf8)
        let alpha = try #require(root.firstMatch(of: /backgroundColor = UIColor\(white: 1, alpha: (0\.\d+)\)/))
        #expect(try #require(Double(alpha.1)) >= 0.004)
        #expect(!controller.contains(" view.backgroundColor"), "nobody else paints the root")
    }
}
