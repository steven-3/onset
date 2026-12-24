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
    var nextLetters: [Float] { next.letters }
    var nextSpace: Float { next.space }
    private var next = TapReader.Next()
    private(set) var meantLetters: [Int] = []

    /// What the field asks for. Set it when the field changes.
    var rules = FieldRules() {
        didSet { if rules != oldValue { settle(before: known, after: "") } }
    }

    private let words: WordList?
    private let reader: TapReader?
    private let phrases: PhraseReader?
    private let swipes: SwipeDecoder?
    private let spelling: Spelling?
    private var own = OwnWords()
    /// Without the names. Looking for thousands of them in every part of a very long word takes too long.
    private var ownTerms = OwnWords()
    private static let mostTapsWithNames = 14
    /// The same with the words in the field that no list has, for swipes. Kept while the text stays.
    private var ownHere: (text: String, words: OwnWords)?
    private var names: [String] = []
    private let terms: [Term]

    /// The taps behind the word being written, in step with its letters or empty.
    private var taps: [Tap] = []
    /// The word before the last space.
    private var earlier: PhraseReader.Earlier?
    /// What the field shows before the cursor, as far as we know.
    private var known = ""
    private var knownAfter = ""
    /// Some fields never say what is in them. Until one does, nothing is read into its silence.
    /// Set by whoever asks the field: `before` can hold what was typed and not reported yet.
    var fieldShowsText = false
    private var last = Last.nothing
    /// The next space comes too late to be the second of two.
    private var isSpaceLate = false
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
        reader = words.map { TapReader(words: $0) }
        phrases = data.map { PhraseReader(words: $0.words, letters: $0.letters) }
        swipes = data.map { data in SwipeDecoder(words: data.words, model: data.swipes) }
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
        meantLetters = []
        defer { isSpaceLate = false }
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
        case .moveCursor, .moveLines:
            forgetWord()
        case .show, .resize, .emoji:
            break
        }
        return TextEdit()
    }

    private func type(_ text: String, candidates: [String: Double], before: String, after: String) -> TextEdit {
        if text == " " { return space(before: before, after: after, letters: candidates) }
        let tap = Tap(text, candidates: candidates)
        if isAfterSwipe(before) {
            taps = tap.map { [$0] } ?? []
            last = .nothing
            return TextEdit(insert: tap == nil ? markAfterSwipe(text, before: before) : (rules.addsSpaces ? " " : "") + text)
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
        if text == "-", rules.joinsDashes, before.last == "-" {
            last = .nothing
            return TextEdit(delete: 1, insert: "—")
        }
        if text == ".", rules.joinsDots, before.hasSuffix("..") {
            last = .nothing
            return TextEdit(delete: 2, insert: "…")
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
        guard case .swipe(let written, _) = last else { return false }
        return before.hasSuffix(written) || before.isEmpty && !fieldShowsText
    }

    /// As on Apple’s keyboard: what belongs to the word stands at it, anything else apart.
    private func markAfterSwipe(_ text: String, before: String) -> String {
        // Also .com, from its own key.
        if !rules.addsSpaces || text.first == "." { return text }
        if text == "”" || text == "\"" {
            let isOpen = before.reduce(false) { $1 == "“" || $1 == "\"" && !$0 ? true : $1 == "”" || $1 == "\"" ? false : $0 }
            return isOpen ? curled(text, before: before) : " " + curled(text, before: " ")
        }
        return (".,?!:;)]}…’'-–—/%".contains(text) ? "" : " ") + curled(text, before: before)
    }

    private func space(before: String, after: String, letters: [String: Double] = [:]) -> TextEdit {
        if last == .choice, before.last == " " {
            // Ours is there already.
            last = .space
            return TextEdit()
        }
        if !isSpaceLate, isAfterSpace(before), before.last == " ", let mark = before.dropLast().last,
           mark.isLetter || mark.isNumber || ")]”’\"%".contains(mark) {
            last = .nothing
            return TextEdit(delete: 1, insert: ". ")
        }
        let context = TypingContext(before: before, after: after)
        let taps = tapsInStep(with: context.word), previous = previous(in: context), mayChange = mayChange(in: context)
        let wasSwiped = isAfterSwipe(before)
        let edit = finish(with: " ", before: before, after: after)
        if edit.delete == 0 { last = .space }
        // Nobody tapped it, so there is nothing to put right later.
        if wasSwiped { return edit }
        // After two words became one, or one two, the taps are not those of the word that stands there.
        if case .correction(let typed, let written, _) = last, typed.contains(" ") != written.contains(" ") { return edit }
        if !taps.isEmpty {
            let now = String(before.dropLast(edit.delete)) + edit.insert.dropLast()
            let word = TypingContext(before: now).word
            if mayChange, isKnown(word), let letters = Letters.of(word), letters.count == taps.count { meantLetters = letters }
            earlier = .init(written: word, taps: taps, gap: Tap(space: letters), previous: previous,
                            mayChange: mayChange)
        }
        return edit
    }

    /// The user typed the space that stands there, also when it corrected the word.
    private func isAfterSpace(_ before: String) -> Bool {
        if case .correction(_, let written, " ") = last { before.hasSuffix(written + " ") } else { last == .space }
    }

    /// Ends the word being written, corrected if it needs to be.
    private func finish(with tail: String, before: String, after: String) -> TextEdit {
        // A swiped word is a word already.
        let change = isAfterSwipe(before) || !rules.correctsByItself ? nil : change(in: TypingContext(before: before, after: after))
        earlier = nil
        guard let change else {
            last = .nothing
            return TextEdit(insert: tail)
        }
        last = .correction(typed: change.typed, written: change.written, tail: tail)
        let same = zip(change.typed, change.written).prefix { $0 == $1 }.count
        return TextEdit(delete: change.typed.count - same, insert: String(change.written.dropFirst(same)) + tail)
    }

    // MARK: Deleting

    private func deleteOne(before: String) -> TextEdit {
        defer { last = .nothing }
        earlier = nil
        switch last {
        case .correction(let typed, let written, let tail) where before.hasSuffix(written + tail):
            keep(typed)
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

    /// The user wants it as typed.
    private func keep(_ typed: String) {
        kept.insert(typed.lowercased())
        typed.lowercased().split(separator: " ").forEach { kept.insert(String($0)) }
    }

    private func deleteWord(before: String) -> TextEdit {
        last = .nothing
        earlier = nil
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
        let joins = !rules.addsSpaces
            || !isAfterSwipe(before) && (before.last.map { $0.isWhitespace || "([{“‘\"/-—@#".contains($0) } ?? true)
        // Shift looks at the text as it is. Our space may end a sentence.
        let isShifted = isShifted || !joins && !before.isEmpty && TypingContext(before: before + " ").wantsCapital(rules.capitals)
        let guesses = swipes.guesses(for: path, after: previous, own: ownWords(in: before), limit: 4)
            .map { shaped($0.text, isShifted: isShifted) }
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
        earlier = nil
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
    private func shaped(_ word: String, isShifted: Bool) -> String {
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
            let context = TypingContext(before: before)
            // A correction can take in the word before, also one that is only suggested.
            let change = change(in: context, looksBack: false)
            let isAboutChange = suggestion.isNext || suggestion.isVerbatim || suggestion.text == change?.written
            let typed = isAboutChange ? change?.typed ?? context.word : context.word
            if suggestion.isVerbatim { keep(typed) }
            let new = suggestion.text + " "
            last = .choice
            edit = TextEdit(delete: typed.count, insert: new)
        }
        taps = []
        earlier = nil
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

    /// The next space is a second one too late to make a full stop.
    func forgetSpace() { isSpaceLate = true }

    private func forgetWord() {
        taps = []
        earlier = nil
        last = .nothing
    }

    /// Shift, the suggestions and the odds of the next letter for the text as it is now.
    private func settle(before: String, after: String) {
        known = before
        knownAfter = after
        learnOwnWords()
        // What comes after a swiped word starts a new one.
        let context = TypingContext(before: isAfterSwipe(before) && rules.addsSpaces ? before + " " : before, after: after)
        isShifted = isCapsLocked || context.wantsCapital(rules.capitals)
        suggestions = suggested(in: context)
        next = reader?.next(after: tapsInStep(with: context.word), previous: previous(in: context)) ?? .init()
        // Its space comes by itself, but many a thumb still types one.
        if isAfterSwipe(before) { next.space = TapReader.Next.unknownEnd }
    }

    private func suggested(in context: TypingContext) -> [Suggestion] {
        if case .swipe(_, let others) = last { return others.map { Suggestion(text: $0) } }
        guard rules.corrects, let words, !context.isSpecial else { return [] }
        if context.word.isEmpty {
            // Nothing to go by in an empty field.
            guard !context.before.isEmpty else { return [] }
            return words.followers(of: previous(in: context), limit: 3)
                .map { Suggestion(text: shaped(words.text(of: $0), isShifted: isShifted)) }
        }
        var result: [Suggestion] = []
        if let change = change(in: context, looksBack: false) {
            result = [Suggestion(text: change.typed, isVerbatim: true), Suggestion(text: change.written, isNext: rules.correctsByItself)]
        } else if isKnown(context.word) || kept.contains(context.word.lowercased()) {
            result = [Suggestion(text: context.word, isVerbatim: true)]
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

    /// `typed` stands before the cursor, and `written` is what it should be. Space puts it in, unless
    /// the user turned that off.
    private struct Change: Equatable { var typed: String, written: String }

    /// `looksBack` is false for the bar: a word that is half written would keep changing the one before.
    private func change(in context: TypingContext, looksBack: Bool = true) -> Change? {
        let typed = context.word
        guard rules.corrects, !context.isSpecial, !typed.isEmpty, !kept.contains(typed.lowercased()) else { return nil }
        let found = readings(in: context, goingOn: false, limit: 8)
        let written = correction(in: context, readings: found)
        let one = written.map { Change(typed: typed, written: $0) }
        guard let phrases, mayChange(in: context), let letters = Letters.of(typed) else { return one }

        let taps = tapsInStep(with: typed), now = written ?? typed
        if written != nil || !isKnown(typed),
           let parts = phrases.split(taps, written: now, readings: found, after: previous(in: context),
                                     own: taps.count > Self.mostTapsWithNames ? ownTerms : own) {
            return Change(typed: typed, written: Capitals.apply(of: typed, to: parts))
        }
        guard let earlier, letters.count == taps.count else { return one }
        let both = earlier.written + " " + typed
        guard context.before.hasSuffix(both), !kept.contains(both.lowercased()) else { return one }
        if let joined = phrases.joined(earlier, taps, written: now, readings: found, own: own) {
            return Change(typed: both, written: Capitals.apply(of: earlier.written, to: joined))
        }
        if looksBack, let revised = phrases.revised(earlier, before: now, own: own) {
            return Change(typed: both, written: Capitals.apply(of: earlier.written, to: revised) + " " + now)
        }
        return one
    }

    /// A word that may be taken apart, joined to the one before, or changed once the next is known.
    /// Not a name, a word of the vocabulary, or one the user put back.
    private func mayChange(in context: TypingContext) -> Bool {
        let typed = context.word
        guard rules.corrects, !context.isSpecial, !Letters.hasAccent(typed),
              let letters = Letters.of(typed), let end = typed.last, !TypingContext.isApostrophe(end),
              !kept.contains(typed.lowercased()), spelling?.replacements[typed.lowercased()] == nil else { return false }
        return own.word(typedAs: letters) == nil && !isName(context) && (isShouting || typed.dropFirst().allSatisfy(\.isLowercase))
    }

    /// Everything is written in capitals, so they say nothing.
    private var isShouting: Bool { isCapsLocked || rules.capitals == .all }

    /// A capital in the middle of a sentence was asked for.
    private func isName(_ context: TypingContext) -> Bool {
        context.word.first?.isUppercase == true && !isShouting && !context.isSentenceStart && rules.capitals != .words
    }

    /// What the word being written should be, on its own, or nil to leave it.
    private func correction(in context: TypingContext, readings: [TapReader.Reading]) -> String? {
        let typed = context.word
        if let replacement = spelling?.replacements[typed.lowercased()] {
            return Capitals.apply(of: typed, to: replacement)
        }
        // the dogs’ bowls
        guard let letters = Letters.of(typed), let end = typed.last, !TypingContext.isApostrophe(end) else { return nil }
        if let term = own.word(typedAs: letters) {
            if isOrdinary(term.text) { return nil }
            return term.text == Letters.straightened(typed) || typed.contains(where: \.isUppercase) && term.text == typed
                ? nil : Capitals.apply(of: typed, to: term.text)
        }
        // Nobody hits é by accident.
        if Letters.hasAccent(typed) { return nil }
        // "love u" and "size m" were meant. Only i becomes I.
        if letters.count == 1 {
            return readings.first { $0.word != nil && Letters.of($0.text) == letters && $0.text != typed.lowercased() }
                .map { Capitals.apply(of: typed, to: $0.text) }.flatMap { $0 == typed ? nil : $0 }
        }
        let isKnown = isKnown(typed), isName = isName(context)
        // NLRB. Not when caps lock writes everything that way.
        if !isKnown, !isShouting, typed.count > 1, typed == typed.uppercased() { return nil }
        let word = TapCorrection.Typed(
            text: typed, cost: Tap.cost(of: letters, tapsInStep(with: typed)), unknown: phrases?.unknown(letters) ?? 0,
            isKnown: isKnown, isName: isName && !isKnown)
        guard let best = TapCorrection.choose(word, readings: readings, words: words, after: previous(in: context))
            ?? (isKnown || isName ? nil : phoneGuess(for: word, letters: letters)) else { return nil }
        let written = Capitals.apply(of: typed, to: best)
        return written == typed ? nil : written
    }

    /// The phone’s dictionary is larger than our list. Its guess counts if the taps could mean it.
    private func phoneGuess(for typed: TapCorrection.Typed, letters: [Int]) -> String? {
        let taps = tapsInStep(with: typed.text)
        let limit = min(TapCorrection.limit(letters: letters.count, isName: false),
                        TapCorrection.phoneGuess - typed.unknown + typed.cost)
        return spelling?.guesses(for: typed.text).first { guess in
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
        ownTerms = own
        for name in latest { name.split(separator: " ").forEach { addOwn(String($0), share: -5, isName: true) } }
    }

    /// Ordinary words inside a longer term stay ordinary. So do those that somebody is called: who has
    /// a contact named Home, Will or Grace still means home, will and grace. A term of the vocabulary
    /// that is such a word is offered, and never put in by itself.
    private func addOwn(_ word: String, share: Float, isName: Bool = false) {
        guard let words, let listed = words.word(word) else { return own.add(word, share: share) }
        if words.text(of: listed) == Letters.straightened(word) { return }
        guard isOrdinary(word) else { return own.add(word, share: share) }
        if !isName { own.add(word, share: min(share, words.logShare(listed) / 2.302585 - 0.1)) }
    }

    /// The list has it in small letters.
    private func isOrdinary(_ word: String) -> Bool {
        guard let words, let listed = words.word(word) else { return false }
        return words.text(of: listed) == Letters.straightened(word).lowercased()
    }
}
