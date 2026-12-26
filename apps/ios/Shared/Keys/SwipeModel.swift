import Accelerate
import Foundation

/// Reads which letters a path means to touch, one guess for each frame.
///
/// A small stack of one-dimensional convolutions (about 550,000 numbers), trained by
/// `scripts/ios-words/train.py` on swipes that people gave to swipe.futo.org.
nonisolated final class SwipeModel {
    /// 26 letters and "between letters".
    static let outputs = 27
    static let between = 26
    private static let inputs = 31
    private static let reach = 7

    private struct Dense { var weights: [Float], bias: [Float] }
    private struct Norm { var scale: [Float], bias: [Float] }
    private struct Block {
        var gap: Int
        /// `reach` rows of one weight per channel.
        var taps: [Float], tapBias: [Float]
        var norm: Norm, up: Dense, down: Dense
    }

    private let width: Int
    private let input: Dense
    private let blocks: [Block]
    private let norm: Norm
    private let output: Dense

    private var state: [Float]
    private var mixed: [Float]
    private var wide: [Float]
    private var features: [Float]
    /// For each frame, how likely each output is. Filled by `read`.
    private(set) var chances: [Float]

    enum Problem: Error { case notAModelFile }

    init(contentsOf url: URL) throws {
        var file = WeightFile(data: try Data(contentsOf: url))
        guard file.word() == 0x4D57_534F, file.word() == 1 else { throw Problem.notAModelFile }
        let width = Int(file.word()), gaps = (0..<Int(file.word())).map { _ in 0 }.map { _ in Int(file.word()) }
        guard width > 0, width <= 512, file.values == Self.size(width: width, blocks: gaps.count) else {
            throw Problem.notAModelFile
        }
        func dense(_ from: Int, _ to: Int) -> Dense { Dense(weights: file.floats(from * to), bias: file.floats(to)) }
        func norm() -> Norm { Norm(scale: file.floats(width), bias: file.floats(width)) }
        self.width = width
        input = dense(Self.inputs, width)
        blocks = gaps.map { gap in
            Block(gap: gap, taps: file.floats(Self.reach * width), tapBias: file.floats(width),
                  norm: norm(), up: dense(width, 2 * width), down: dense(2 * width, width))
        }
        self.norm = norm()
        output = dense(width, Self.outputs)

        let most = SwipeFrames.most
        state = Array(repeating: 0, count: most * width)
        mixed = state
        wide = Array(repeating: 0, count: most * width * 2)
        features = Array(repeating: 0, count: most * Self.inputs)
        chances = Array(repeating: 0, count: most * Self.outputs)
    }

    private static func size(width w: Int, blocks: Int) -> Int {
        (inputs + 1) * w + blocks * (reach * w + w + 2 * w + (w + 1) * 2 * w + (2 * w + 1) * w) + 2 * w + (w + 1) * outputs
    }

    func read(_ frames: [SwipeFrames.Frame]) {
        let count = frames.count
        describe(frames)
        Self.apply(input, to: features, rows: count, into: &state)
        for block in blocks {
            spread(block, rows: count)
            Self.normalise(&mixed, with: block.norm, rows: count, width: width)
            Self.apply(block.up, to: mixed, rows: count, into: &wide)
            var zero: Float = 0
            wide.withUnsafeMutableBufferPointer {
                vDSP_vthr($0.baseAddress!, 1, &zero, $0.baseAddress!, 1, vDSP_Length(count * width * 2))
            }
            Self.apply(block.down, to: wide, rows: count, into: &mixed)
            state.withUnsafeMutableBufferPointer {
                vDSP_vadd($0.baseAddress!, 1, mixed, 1, $0.baseAddress!, 1, vDSP_Length(count * width))
            }
        }
        Self.normalise(&state, with: norm, rows: count, width: width)
        Self.apply(output, to: state, rows: count, into: &chances)
        turnIntoChances(rows: count)
    }

    /// How near each letter is, where on the keys, and which way the finger goes.
    private func describe(_ frames: [SwipeFrames.Frame]) {
        for (row, frame) in frames.enumerated() {
            let base = row * Self.inputs
            for letter in 0..<26 {
                let dx = frame.x - KeyGrid.x[letter], dy = frame.y - KeyGrid.y[letter]
                features[base + letter] = exp(-2 * (dx * dx + dy * dy))
            }
            let before = frames[max(0, row - 1)]
            features[base + 26] = frame.x / 4.5 - 1
            features[base + 27] = frame.y - 1
            features[base + 28] = (frame.x - before.x) * 4
            features[base + 29] = (frame.y - before.y) * 4
            features[base + 30] = frame.movement
        }
    }

    /// Each channel looks at `reach` frames around its own, `gap` frames apart.
    private func spread(_ block: Block, rows: Int) {
        let width = width
        mixed.withUnsafeMutableBufferPointer { out in
            state.withUnsafeBufferPointer { from in
                block.taps.withUnsafeBufferPointer { taps in
                    for row in 0..<rows {
                        let to = out.baseAddress! + row * width
                        to.update(from: block.tapBias, count: width)
                        for tap in 0..<Self.reach {
                            let source = row + (tap - Self.reach / 2) * block.gap
                            guard source >= 0, source < rows else { continue }
                            vDSP_vma(from.baseAddress! + source * width, 1, taps.baseAddress! + tap * width, 1,
                                     to, 1, to, 1, vDSP_Length(width))
                        }
                    }
                }
            }
        }
    }

    private static func normalise(_ values: inout [Float], with norm: Norm, rows: Int, width: Int) {
        values.withUnsafeMutableBufferPointer { all in
            for row in 0..<rows {
                let line = all.baseAddress! + row * width
                var mean: Float = 0, square: Float = 0
                vDSP_meanv(line, 1, &mean, vDSP_Length(width))
                vDSP_measqv(line, 1, &square, vDSP_Length(width))
                var factor = 1 / (max(0, square - mean * mean) + 1e-5).squareRoot()
                var shift = -mean * factor
                vDSP_vsmsa(line, 1, &factor, &shift, line, 1, vDSP_Length(width))
                vDSP_vma(line, 1, norm.scale, 1, norm.bias, 1, line, 1, vDSP_Length(width))
            }
        }
    }

    private static func apply(_ dense: Dense, to values: [Float], rows: Int, into result: inout [Float]) {
        let to = dense.bias.count, from = dense.weights.count / to
        result.withUnsafeMutableBufferPointer { out in
            vDSP_mmul(values, 1, dense.weights, 1, out.baseAddress!, 1,
                      vDSP_Length(rows), vDSP_Length(to), vDSP_Length(from))
            for row in 0..<rows {
                let line = out.baseAddress! + row * to
                vDSP_vadd(line, 1, dense.bias, 1, line, 1, vDSP_Length(to))
            }
        }
    }

    private func turnIntoChances(rows: Int) {
        for row in 0..<rows {
            let range = row * Self.outputs..<(row + 1) * Self.outputs
            let top = chances[range].max() ?? 0
            var sum: Float = 0
            for index in range {
                chances[index] = exp(chances[index] - top)
                sum += chances[index]
            }
            for index in range { chances[index] /= sum }
        }
    }
}

/// Little-endian half-precision numbers behind a few whole ones.
nonisolated struct WeightFile {
    private let data: Data
    private var at = 0
    init(data: Data) { self.data = data }

    /// How many numbers are left.
    var values: Int { (data.count - at) / 2 }

    mutating func word() -> UInt32 {
        guard at + 4 <= data.count else { return 0 }
        defer { at += 4 }
        return data.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: at, as: UInt32.self) }
    }

    mutating func floats(_ count: Int) -> [Float] {
        defer { at += count * 2 }
        return Self.floats(data[(data.startIndex + at)...], count: count)
    }

    /// `Float16` does not exist on Intel Macs, where the tests may run.
    static func floats(_ halves: Data, count: Int) -> [Float] {
        precondition(halves.count >= count * 2)
        return [Float](unsafeUninitializedCapacity: count) { room, filled in
            halves.withUnsafeBytes { bytes in
                let width = vImagePixelCount(count)
                var from = vImage_Buffer(data: UnsafeMutableRawPointer(mutating: bytes.baseAddress), height: 1,
                                         width: width, rowBytes: count * 2)
                var to = vImage_Buffer(data: room.baseAddress, height: 1, width: width, rowBytes: count * 4)
                vImageConvert_Planar16FtoPlanarF(&from, &to, vImage_Flags(kvImageNoFlags))
            }
            filled = count
        }
    }
}
