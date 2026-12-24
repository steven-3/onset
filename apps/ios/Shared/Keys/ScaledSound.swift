import AVFAudio

/// A short sound, louder or softer.
nonisolated enum ScaledSound {
    static func write(_ source: URL, to target: URL, gain: Float) throws {
        let file = try AVAudioFile(forReading: source)
        guard let sound = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)) else {
            throw CocoaError(.fileReadUnknown)
        }
        try file.read(into: sound)
        guard let channels = sound.floatChannelData, sound.frameLength > 0 else { throw CocoaError(.fileReadCorruptFile) }
        for channel in 0..<Int(sound.format.channelCount) {
            for frame in 0..<Int(sound.frameLength) {
                channels[channel][frame] = min(1, max(-1, channels[channel][frame] * gain))
            }
        }
        // Closed when it goes, and only then complete.
        try AVAudioFile(forWriting: target, settings: file.fileFormat.settings).write(from: sound)
    }
}
