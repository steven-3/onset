import Foundation
import OnsetText

/// Turns key events into text, the way Apple’s keyboard does. See `Typing`.
///
/// It keeps no text of its own: every answer starts from what the field shows before the cursor,
/// so a change made by the app or by the user is never fought.
final class TypingEngine: Typing {
    private(set) var suggestions: [Suggestion] = []
    private(set) var isShifted = true
    private(set) var isCapsLocked = false
    private(set) var nextLetters: [Float] = []

    /// What the field asks for. Set it when the field changes.
    var rules = FieldRules() {
        didSet { if rules != oldValue { settle(before: known, after: "") } }
    }

    private let words: WordList?
    private let reader: TapReader?
    private let swipes: SwipeDecoder?
    private let spelling: Spelling?
    private var own = OwnWords()
    /// The same with the words in the field that no list has, for swipes. Kept while the text stays.
    private var ownHere: (text: String, words: OwnWords)?
    private var names: [String] = []
    private let terms: [Term]

    /// The taps behind the word being written, in step with its letters or empty.
    private var taps: [Tap] = []
    /// What the field shows before the cursor, as far as we know.
    private var known = ""
    private var knownAfter = ""
    /// Some fields never say what is in them. Until one does, nothing is read into its silence.
    private var fieldShowsText = false
    private var last = Last.nothing
    /// Words the user put back after a correction. They stay as typed from then on.
    private var kept: Set<String> = []

    /// What the last event did, for the few keys whose meaning depends on it.
    private enum Last: Equatable {
        case nothing
        /// The user typed this space.
        case space
        /// Space or a mark replaced `typed` by `written`, and added `tail`.
        case correction(typed: String, written: String, tail: String)
        /// A word chosen in the bar, with a space of ours behind it.
        case choice
        /// A swiped word. The space after it comes with what follows.
        case swipe(written: String, others: [String])
    }

    init(vocabulary: [Term], spelling: Spelling?, data: TypingData? = .bundled) {
        terms = vocabulary
        self.spelling = spelling
        words = data?.words
        reader = words.map(TapReader.init)
        swipes = data.map { SwipeDecoder(words: $0.words, model: $0.swipes) }
        learnOwnWords()
        settle(before: "", after: "")
    }

    convenience init(vocabulary: [Term]) {
        #if canImport(UIKit)
        self.init(vocabulary: vocabulary, spelling: SystemSpelling())
        #else
        self.init(vocabulary: vocabulary, spelling: nil)
        #endif
    }

    // MARK: Events

    func edit(for event: KeyEvent, before: String, after: String) -> TextEdit {
        if !before.isEmpty { fieldShowsText = true }
        let lastBefore = last
        let edit = answer(event, before: before, after: after)
        if edit != TextEdit() || last != lastBefore {
            settle(before: String(before.dropLast(edit.delete)) + edit.insert, after: after)
        }
        return edit
    }

    private func answer(_ event: KeyEvent, before: String, after: String) -> TextEdit {
        switch event {
        case .character(let text, let candidates):
            return type(text, candidates: candidates, before: before, after: after)
        case .space:
            return space(before: before, after: after)
        case .returnKey:
            let edit = finish(with: "\n", before: before, after: after)
            last = .nothing
            return edit
        case .deleteCharacter:
            return deleteOne(before: before)
        case .deleteWord:
            return deleteWord(before: before)
        case .swipe(let path, let isFinal):
            return swipe(path, isFinal: isFinal, before: before)
        case .shift(let isOn, let isLocked):
            isShifted = isOn
            isCapsLocked = isLocked
        case .moveCursor:
            forgetWord()
        case .show, .resize:
            break
        }
        return TextEdit()
    }

    private func type(_ text: String, candidates: [String: Double], before: String, after: String) -> TextEdit {
        let tap = Tap(text, candidates: candidates)
        if isAfterSwipe(before) {
            taps = tap.map { [$0] } ?? []
            last = .nothing
            return TextEdit(insert: tap == nil ? markAfterSwipe(text, before: before) : " " + text)
        }
        if let tap {
            taps = tapsInStep(with: TypingContext(before: before).word) + [tap]
            last = .nothing
            return TextEdit(insert: text)
        }
        taps = []
        // word’s: the space we added is not wanted.
        if last == .choice, before.last == " ", text == "’" || text == "'" {
            last = .nothing
            return TextEdit(delete: 1, insert: rules.curlsQuotes ? "’" : "'")
        }
        let mark = curled(text, before: before)
        // Marks that end a word also settle it, as space does.
        guard mark.count == 1, ".,?!:;)]}”…".contains(mark) else {
            last = .nothing
            return TextEdit(insert: mark)
        }
        if last == .choice, before.last == " " {
            last = .nothing
            return TextEdit(delete: 1, insert: mark)
        }
        return finish(with: mark, before: before, after: after)
    }

    private func isAfterSwipe(_ before: String) -> Bool {
        if case .swipe(let written, _) = last { before.hasSuffix(written) } else { false }
    }

    /// As on Apple’s keyboard: what belongs to the word stands at it, anything else apart.
    private func markAfterSwipe(_ text: String, before: String) -> String {
        if text == "”" || text == "\"" {
            let isOpen = before.reduce(false) { $1 == "“" || $1 == "\"" && !$0 ? true : $1 == "”" || $1 == "\"" ? false : $0 }
            return isOpen ? curled(text, before: before) : " " + curled(text, before: " ")
        }
        return (".,?!:;)]}…’'-–—/%".contains(text) ? "" : " ") + curled(text, before: before)
    }

    private func space(before: String, after: String) -> TextEdit {
        if last == .choice, before.last == " " {
            // Ours is there already.
            last = .space
            return TextEdit()
        }
        if last == .space, before.last == " ", let mark = before.dropLast().last,
           mark.isLetter || mark.isNumber || ")]”’\"%".contains(mark) {
            last = .nothing
            return TextEdit(delete: 1, insert: ". ")
        }
        let edit = finish(with: " ", before: before, after: after)
        if edit.delete == 0 { last = .space }
        return edit
    }

    /// Ends the word being written, corrected if it needs to be.
    private func finish(with tail: String, before: String, after: String) -> TextEdit {
        // A swiped word is a word already.
        if isAfterSwipe(before) { return TextEdit(insert: tail) }
        let context = TypingContext(before: before, after: after)
        guard let written = correction(in: context) else {
            last = .nothing
            return TextEdit(insert: tail)
        }
        last = .correction(typed: context.word, written: written, tail: tail)
        let same = zip(context.word, written).prefix { $0 == $1 }.count
        return TextEdit(delete: context.word.count - same, insert: String(written.dropFirst(same)) + tail)
    }

    // MARK: Deleting

    private func deleteOne(before: String) -> TextEdit {
        defer { last = .nothing }
        switch last {
        case .correction(let typed, let written, let tail) where before.hasSuffix(written + tail):
            kept.insert(typed.lowercased())
            taps = []
            return TextEdit(delete: written.count + tail.count, insert: typed)
        case .swipe(let written, _) where before.hasSuffix(written):
            taps = []
            return TextEdit(delete: written.count)
        default:
            guard !before.isEmpty else { return TextEdit(delete: 1) }
            let word = TypingContext(before: before).word
            taps = word.isEmpty ? [] : Array(tapsInStep(with: word).dropLast())
            return TextEdit(delete: 1)
        }
    }

    private func deleteWord(before: String) -> TextEdit {
        last = .nothing
        taps = []
        let spaces = before.reversed().prefix(while: \.isWhitespace).count
        let rest = before.dropLast(spaces)
        let letters = rest.reversed().prefix { $0.isLetter || $0.isNumber || TypingContext.isApostrophe($0) }.count
        return TextEdit(delete: max(1, spaces + (letters > 0 ? letters : rest.isEmpty ? 0 : 1)))
    }

    // MARK: Swiping

    private func swipe(_ path: [SwipePoint], isFinal: Bool, before: String) -> TextEdit {
        guard let swipes, let words else { return TextEdit() }
        let context = TypingContext(before: before)
        let previous = context.word.isEmpty ? self.previous(in: context)
            : words.word(context.word).map { .word($0) } ?? .unknown
        let guesses = swipes.guesses(for: path, after: previous, own: ownWords(in: before), limit: 4).map { shaped($0.text) }
        guard isFinal else {
            suggestions = guesses.prefix(3).map { Suggestion(text: $0) }
            // The likeliest in the middle, where the word that space puts in stands too.
            if !suggestions.isEmpty { suggestions[0].isNext = true }
            if suggestions.count > 1 { suggestions.swapAt(0, 1) }
            return TextEdit()
        }
        guard let first = guesses.first else {
            settle(before: before, after: "")
            return TextEdit()
        }
        taps = []
        let joins = before.last.map { $0.isWhitespace || "([{“‘\"/-—@#".contains($0) } ?? true
        last = .swipe(written: first, others: Array(guesses.dropFirst()))
        return TextEdit(insert: (joins ? "" : " ") + first)
    }

    /// A name typed once in this text can be swiped from then on. Nothing outlives the text.
    private func ownWords(in before: String) -> OwnWords {
        if let ownHere, ownHere.text == before { return ownHere.words }
        var found = own
        // The word at the end may not be finished.
        let line = before.suffix(1000), end = TypingContext(before: before).word.count
        for word in line.dropLast(end).split(whereSeparator: { !$0.isLetter && !TypingContext.isApostrophe($0) }) {
            let word = word.trimmingCharacters(in: CharacterSet(charactersIn: "’'"))
            if word.count > 2, words?.word(word) == nil { found.add(word, share: -5) }
        }
        ownHere = (before, found)
        return found
    }

    /// The capitals shift asks for.
    private func shaped(_ word: String) -> String {
        isCapsLocked || rules.capitals == .all ? word.uppercased() : isShifted ? Capitals.first(of: word) : word
    }

    // MARK: Choosing

    func edit(choosing suggestion: Suggestion, before: String) -> TextEdit {
        let edit: TextEdit
        if case .swipe(let written, let others) = last, before.hasSuffix(written), others.contains(suggestion.text) {
            let new = suggestion.text
            last = .swipe(written: new, others: others.map { $0 == new ? written : $0 })
            edit = TextEdit(delete: written.count, insert: new)
        } else {
            let typed = TypingContext(before: before).word
            if suggestion.isVerbatim { kept.insert(typed.lowercased()) }
            let new = suggestion.text + " "
            last = .choice
            edit = TextEdit(delete: typed.count, insert: new)
        }
        taps = []
        settle(before: String(before.dropLast(edit.delete)) + edit.insert, after: "")
        return edit
    }

    // MARK: After each change

    func contextChanged(before: String, after: String) {
        // Our own change coming back, maybe cut short: apps show only the last sentence.
        let isOurs = before.isEmpty ? known.isEmpty || !fieldShowsText
            : known.hasSuffix(before) || !known.isEmpty && before.hasSuffix(known)
        if !before.isEmpty { fieldShowsText = true }
        if isOurs, after == knownAfter { return }
        forgetWord()
        isCapsLocked = false
        settle(before: before, after: after)
    }

    private func forgetWord() {
        taps = []
        last = .nothing
    }

    /// Shift, the suggestions and the odds of the next letter for the text as it is now.
    private func settle(before: String, after: String) {
        known = before
        knownAfter = after
        learnOwnWords()
        // What comes after a swiped word starts a new one.
        let context = TypingContext(before: isAfterSwipe(before) ? before + " " : before, after: after)
        isShifted = isCapsLocked || context.wantsCapital(rules.capitals)
        suggestions = suggested(in: context)
        nextLetters = reader?.nextLetters(after: tapsInStep(with: context.word), previous: previous(in: context)) ?? []
    }

    private func suggested(in context: TypingContext) -> [Suggestion] {
        if case .swipe(_, let others) = last { return others.map { Suggestion(text: $0) } }
        guard rules.corrects, let words, !context.isSpecial else { return [] }
        if context.word.isEmpty {
            // Nothing to go by in an empty field.
            guard !context.before.isEmpty else { return [] }
            return words.followers(of: previous(in: context), limit: 3)
                .map { Suggestion(text: shaped(words.text(of: $0))) }
        }
        var result: [Suggestion] = []
        if let written = correction(in: context) {
            result = [Suggestion(text: context.word, isVerbatim: true), Suggestion(text: written, isNext: true)]
        } else if isKnown(context.word) || kept.contains(context.word.lowercased()) {
            result = [Suggestion(text: context.word)]
        }
        // Words that go on from exactly what was typed come before other corrections.
        let found = readings(in: context, goingOn: true, limit: 8)
        let goingOn = found.filter { $0.isLonger && $0.cost < 1 }
        for reading in goingOn.prefix(2) + found where result.count < 3 {
            let text = Capitals.apply(of: context.word, to: reading.text)
            if !result.contains(where: { $0.text == text }) { result.append(Suggestion(text: text)) }
        }
        return result
    }

    // MARK: Correcting

    /// What space would write instead of the word being written, or nil to leave it.
    private func correction(in context: TypingContext) -> String? {
        let typed = context.word
        guard rules.corrects, !context.isSpecial, !typed.isEmpty, !kept.contains(typed.lowercased()) else { return nil }
        if let replacement = spelling?.replacements[typed.lowercased()] {
            return Capitals.apply(of: typed, to: replacement)
        }
        // the dogs’ bowls
        guard let letters = Letters.of(typed), let end = typed.last, !TypingContext.isApostrophe(end) else { return nil }
        if let term = own.word(typedAs: letters) {
            return term.text == Letters.straightened(typed) || typed.contains(where: \.isUppercase) && term.text == typed
                ? nil : Capitals.apply(of: typed, to: term.text)
        }
        let isKnown = isKnown(typed)
        // NLRB. Not when caps lock writes everything that way.
        let isShouted = isCapsLocked || rules.capitals == .all
        if !isKnown, !isShouted, typed.count > 1, typed == typed.uppercased() { return nil }
        // A capital in the middle of a sentence was asked for.
        let isName = typed.first?.isUppercase == true && !isShouted && !context.isSentenceStart && rules.capitals != .words
        guard let best = TapCorrection.choose(
            typed: typed, readings: readings(in: context, goingOn: false, limit: 8), isKnown: isKnown,
            isName: isName && !isKnown, words: words, after: previous(in: context))
            ?? (isKnown || isName ? nil : phoneGuess(for: typed, letters: letters)) else { return nil }
        let written = Capitals.apply(of: typed, to: best)
        return written == typed ? nil : written
    }

    /// The phone’s dictionary is larger than our list. Its guess counts if the taps could mean it.
    private func phoneGuess(for typed: String, letters: [Int]) -> String? {
        let taps = tapsInStep(with: typed), limit = TapCorrection.limit(letters: letters.count, isName: false)
        return spelling?.guesses(for: typed).first { guess in
            guard let letters = Letters.of(guess), words?.word(guess).map({ words?.isHidden($0) == true }) != true else { return false }
            return TapReader.cost(of: letters, taps: taps, goingOn: false).map { $0 <= limit } ?? false
        }
    }

    private func isKnown(_ word: String) -> Bool {
        if words?.word(word) != nil { return true }
        // Anything can own something.
        if let owner = ["’s", "'s"].lazy.compactMap({ word.hasSuffix($0) ? word.dropLast(2) : nil }).first {
            return isKnown(String(owner))
        }
        return spelling?.knows(word) ?? false
    }

    private func readings(in context: TypingContext, goingOn: Bool, limit: Int) -> [TapReader.Reading] {
        reader?.readings(of: tapsInStep(with: context.word), after: previous(in: context), own: own,
                         goingOn: goingOn, limit: limit) ?? []
    }

    private func previous(in context: TypingContext) -> WordList.Previous {
        if let word = context.previousWord { return words?.word(word).map { .word($0) } ?? .unknown }
        return context.isSentenceStart ? .sentenceStart : .unknown
    }

    /// The touches behind `word`. Letters that came from anywhere else count as tapped in the middle.
    private func tapsInStep(with word: String) -> [Tap] {
        guard let letters = Letters.of(word) else { return [] }
        if letters.count == taps.count, zip(letters, taps).allSatisfy({ $0 == $1.letter }) { return taps }
        let kept = zip(letters, taps).prefix { $0 == $1.letter }.count
        return Array(taps.prefix(kept)) + letters.dropFirst(kept).map { Tap(letter: $0) }
    }

    // MARK: Text

    /// ” opens after a space and closes after a letter.
    private func curled(_ text: String, before: String) -> String {
        let opens = before.last.map { $0.isWhitespace || "([{“‘—".contains($0) } ?? true
        return switch text {
        case "”", "\"": rules.curlsQuotes ? (opens ? "“" : "”") : "\""
        case "’", "'": rules.curlsQuotes ? (opens ? "‘" : "’") : "'"
        default: text
        }
    }

    /// The vocabulary, and the names from Contacts once iOS has handed them over.
    private func learnOwnWords() {
        let latest = spelling?.names ?? []
        guard own.all.isEmpty || latest != names else { return }
        names = latest
        ownHere = nil
        own = OwnWords()
        for term in terms { term.term.split(separator: " ").forEach { addOwn(String($0), share: -4.3) } }
        for name in latest { name.split(separator: " ").forEach { addOwn(String($0), share: -5) } }
    }

    /// Ordinary words inside a longer term stay ordinary.
    private func addOwn(_ word: String, share: Float) {
        if let listed = words?.word(word), words?.text(of: listed) == Letters.straightened(word) { return }
        own.add(word, share: share)
    }
}
