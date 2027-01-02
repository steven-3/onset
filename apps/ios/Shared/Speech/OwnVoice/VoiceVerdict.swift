import Foundation

/// Which parts of a dictation somebody else said, and the words without them.
///
/// A word goes only when all of it lies in such a part. Next to the sound of the user it stays
/// unless there was a pause in between, because the end of a sentence is soft and the times of the
/// recognizer are not exact.
nonisolated struct VoiceVerdict: Sendable {
    /// The parts somebody else said, in frames of 10 ms, in order.
    var others: [Range<Int>] = []
    /// Where the user talks, and where anybody does.
    var user: [Bool] = []
    var talks: [Bool] = []
    /// Somebody else was talking when this was decided.
    var othersTalkNow = false

    /// Words this close after the user's voice stay without a pause, in seconds, and words of the
    /// same sentence for longer.
    private static let after = 0.5, afterInSentence = 1.0
    private static let before = 0.2, beforeInSentence = 0.5
    /// A pause, in frames.
    private static let pause = 15
    /// The recognizer gives the silence after a word to the word, and sometimes the one before it.
    /// So this much of it counts, and a word that reaches into the user's voice is the user's.
    private static let longestWord = 0.35

    /// What was decided about the frames before this one.
    func until(_ end: Int) -> VoiceVerdict {
        VoiceVerdict(
            others: others.compactMap { $0.lowerBound < end ? $0.lowerBound..<min($0.upperBound, end) : nil },
            user: Array(user.prefix(end)), talks: Array(talks.prefix(end)))
    }

    func followed(user: [Bool], talks: [Bool]) -> VoiceVerdict {
        VoiceVerdict(others: others, user: self.user + user, talks: self.talks + talks)
    }

    /// Followed by so many frames in which nobody has talked enough to tell.
    func followed(by frames: Int) -> VoiceVerdict {
        let nobody = [Bool](repeating: false, count: frames)
        return followed(user: nobody, talks: nobody)
    }

    func words(_ heard: HeardWords) -> HeardWords {
        guard !others.isEmpty else { return heard }
        let all = heard.settledPieces + heard.openPieces
        var stays: [Bool] = []
        for (index, piece) in all.enumerated() {
            let last = index > 0 ? all[index - 1] : nil
            let next = index + 1 < all.count ? all[index + 1] : nil
            let goesOn = stays.last == true && last.map { $0.goesOn(in: piece) } == true
            stays.append(!isOthers(piece, goesOn: goesOn, leadsOn: next.map { piece.goesOn(in: $0) } == true))
        }
        var result = HeardWords()
        let settled = heard.settledPieces.count
        result.settledPieces = Self.left(Array(all[..<settled]), stays[..<settled])
        result.openPieces = Self.left(Array(all[settled...]), stays[settled...])
        // All of it somebody else's? Then something is wrong here, and not with the user.
        return result.text.isEmpty ? heard : result
    }

    private func isOthers(_ piece: HeardWords.Piece, goesOn: Bool, leadsOn: Bool) -> Bool {
        // Nobody knows when a word without a time was said.
        guard let time = piece.time else { return false }
        let start = time.lowerBound, end = min(time.upperBound, start + Self.longestWord)
        guard joined.contains(where: { start >= Self.seconds($0.lowerBound) - 0.15 && end <= Self.seconds($0.upperBound) + 0.2 })
        else { return false }
        let first = min(max(0, Int((start * 100).rounded(.up))), user.count)
        if let next = user[first...].firstIndex(of: true),
           Self.seconds(next) < max(end + (leadsOn ? Self.beforeInSentence : Self.before), time.upperBound - Self.before) { return false }
        if let last = user[..<first].lastIndex(of: true),
           start - Self.seconds(last) < (goesOn ? Self.afterInSentence : Self.after) {
            return hasPause(last..<min(first + 10, talks.count))
        }
        return true
    }

    private func hasPause(_ frames: Range<Int>) -> Bool {
        var quiet = 0
        for frame in frames {
            quiet = talks[frame] ? 0 : quiet + 1
            if quiet >= Self.pause { return true }
        }
        return false
    }

    /// Parts with a short pause between them are one.
    private var joined: [Range<Int>] {
        others.reduce(into: []) { parts, next in
            if let last = parts.last, next.lowerBound - last.upperBound < 50 {
                parts[parts.count - 1] = last.lowerBound..<next.upperBound
            } else {
                parts.append(next)
            }
        }
    }

    private static func seconds(_ frame: Int) -> Double { Double(frame) / 100 }

    /// What stays. When the end of a sentence goes, its full stop moves to the last word before it.
    private static func left(_ pieces: [HeardWords.Piece], _ stays: ArraySlice<Bool>) -> [HeardWords.Piece] {
        var result: [HeardWords.Piece] = []
        var endsHere = false
        for (piece, stays) in zip(pieces, stays) {
            if stays {
                if endsHere, piece.startsSentence { end(&result) }
                endsHere = false
                result.append(piece)
            } else {
                endsHere = piece.endsSentence
            }
        }
        if endsHere { end(&result) }
        return result
    }

    private static func end(_ pieces: inout [HeardWords.Piece]) {
        guard var text = pieces.last?.text, !pieces[pieces.count - 1].endsSentence else { return }
        while let last = text.last, last.isWhitespace || ",;:".contains(last) { text.removeLast() }
        if text.last?.isLetter == true || text.last?.isNumber == true { text += "." }
        pieces[pieces.count - 1].text = text
    }
}

private nonisolated extension HeardWords.Piece {
    var endsSentence: Bool { text.last { !$0.isWhitespace }.map(".?!…。？！".contains) == true }
    var startsSentence: Bool { text.first { !$0.isWhitespace }?.isUppercase == true }
    /// The same sentence, without a gap between the two.
    func goesOn(in next: Self) -> Bool {
        guard let end = time?.upperBound, let start = next.time?.lowerBound else { return false }
        return start - end < 0.05 && !endsSentence
    }
}
