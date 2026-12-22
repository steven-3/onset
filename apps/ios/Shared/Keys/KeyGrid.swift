import CoreGraphics
import Foundation

/// Where the letters stand, in keys: x 0 is the middle of q and 9 of p, y 0 is the top row and
/// 2 the bottom one. The same for every width, size and direction of the phone, so what reads
/// touches never needs to know how large the keyboard is.
nonisolated enum KeyGrid {
    static let rows = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    static let rowStart: [Float] = [0, 0.5, 1.5]

    static let x: [Float] = centres.map(\.0)
    static let y: [Float] = centres.map(\.1)

    private static let centres: [(Float, Float)] = {
        var result = Array(repeating: (Float(0), Float(0)), count: 26)
        for (row, letters) in rows.enumerated() {
            for (column, letter) in letters.utf8.enumerated() {
                result[Int(letter) - 97] = (rowStart[row] + Float(column), Float(row))
            }
        }
        return result
    }()

    static func centre(of letter: Int) -> CGPoint {
        CGPoint(x: CGFloat(x[letter]), y: CGFloat(y[letter]))
    }
}
