import AVFoundation

/// Turns sound of one format into another, keeping its place between the pieces.
nonisolated final class SoundConverter {
    let output: AVAudioFormat
    private let converter: AVAudioConverter

    init?(from input: AVAudioFormat, to output: AVAudioFormat) {
        guard let converter = AVAudioConverter(from: input, to: output) else { return nil }
        // Otherwise only the first channel of a stereo microphone is kept.
        converter.downmix = input.channelCount > output.channelCount
        (self.output, self.converter) = (output, converter)
    }

    func convert(_ piece: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        let ratio = output.sampleRate / piece.format.sampleRate
        let room = AVAudioFrameCount((Double(piece.frameLength) * ratio).rounded(.up)) + 64
        guard piece.frameLength > 0,
              let result = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: room) else { return nil }
        // The converter asks for input on this thread, before `convert` returns.
        nonisolated(unsafe) var next: AVAudioPCMBuffer? = piece
        var problem: NSError?
        converter.convert(to: result, error: &problem) { _, status in
            defer { next = nil }
            status.pointee = next == nil ? .noDataNow : .haveData
            return next
        }
        return problem == nil && result.frameLength > 0 ? result : nil
    }
}

nonisolated extension AVAudioFormat {
    /// The format of `Samples`.
    static var samples: AVAudioFormat {
        AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)!
    }
}

nonisolated extension AVAudioPCMBuffer {
    static func holding(_ samples: Samples) -> AVAudioPCMBuffer? {
        guard let buffer = AVAudioPCMBuffer(
            pcmFormat: .samples, frameCapacity: AVAudioFrameCount(samples.count)),
            let channel = buffer.floatChannelData?[0] else { return nil }
        samples.withUnsafeBufferPointer { from in
            if let start = from.baseAddress { channel.update(from: start, count: from.count) }
        }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        return buffer
    }

    /// The first channel, for a buffer of floats.
    var samples: Samples {
        guard let channel = floatChannelData?[0] else { return [] }
        return Samples(UnsafeBufferPointer(start: channel, count: Int(frameLength)))
    }
}
