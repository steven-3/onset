import Testing
@testable import Onset

@Suite struct TypingEngineTests {
    // MARK: Capitals

    @Test func sentencesStartWithACapital() {
        let desk = Desk()
        desk.type("hello there. how are you?\nfine")
        #expect(desk.before == "Hello there. How are you?\nFine")
    }

    @Test func shiftFollowsTheTextAroundTheCursor() {
        for (text, isShifted) in [("", true), ("Hi", false), ("Hi ", false), ("Hi. ", true), ("Hi.", false), ("Hi!\n", true),
                                  ("e.g. ", false), ("at 5 p.m. ", false), ("“", true), ("He said “Yes.” ", true)] {
            #expect(Desk(text).engine.isShifted == isShifted, "after '\(text)'")
        }
    }

    @Test func theFieldDecidesAboutCapitals() {
        #expect(!Desk("", rules: FieldRules(capitals: .none)).engine.isShifted)
        #expect(Desk("Anna ", rules: FieldRules(capitals: .words)).engine.isShifted)
        let shouting = Desk("", rules: FieldRules(capitals: .all))
        shouting.type("ab")
        #expect(shouting.before == "AB")
    }

    @Test func turningShiftOffAtTheStartHolds() {
        let desk = Desk()
        desk.send(.shift(isOn: false, isLocked: false))
        #expect(!desk.engine.isShifted)
        desk.type("hey")
        #expect(desk.before == "hey")
    }

    @Test func capsLockStaysUntilItIsTurnedOff() {
        let desk = Desk("It is ")
        desk.send(.shift(isOn: true, isLocked: true))
        desk.type("so big")
        #expect(desk.before == "It is SO BIG" && desk.engine.isCapsLocked)
    }

    // MARK: Spaces and marks

    @Test func twoSpacesMakeAFullStop() {
        let desk = Desk("See you")
        desk.type("  bye")
        #expect(desk.before == "See you. Bye")
    }

    @Test func twoSpacesMakeAFullStopAfterACorrectionToo() {
        for (typed, right) in [("teh", "the"), ("dont", "don’t")] {
            let desk = Desk("Well, ")
            desk.type(typed + "  ")
            #expect(desk.before == "Well, \(right). " && desk.engine.isShifted)
        }
        // Too late for that, but not for taking the correction back.
        let late = Desk("Well, ")
        late.type("teh ")
        late.engine.forgetSpace()
        late.type(" ")
        #expect(late.before == "Well, the  ")
        let undone = Desk("Well, ")
        undone.type("teh ")
        undone.engine.forgetSpace()
        undone.type("⌫")
        #expect(undone.before == "Well, teh")
    }

    @Test func dashesAndDotsJoinWhereTheFieldWantsIt() {
        let desk = Desk("Well ")
        desk.type("--")
        #expect(desk.before == "Well —")
        desk.type("--")
        #expect(desk.before == "Well ——")
        let dots = Desk("Well")
        dots.type("....")
        #expect(dots.before == "Well….")
        let plain = Desk("Well", rules: FieldRules(joinsDashes: false, joinsDots: false))
        plain.type("--...")
        #expect(plain.before == "Well--...")
    }

    @Test func withoutAutoCorrectionCorrectionsAreOnlySuggested() {
        let asTyped = FieldRules(correctsByItself: false)
        for ending in [" ", ".", ",", "?", "\n", ")"] {
            let desk = Desk("I saw ", rules: asTyped)
            desk.type("teh" + ending)
            #expect(desk.before == "I saw teh" + ending)
        }
        let desk = Desk("I saw ", rules: asTyped)
        desk.type("teh")
        #expect(desk.engine.suggestions.prefix(2) == [Suggestion(text: "teh", isVerbatim: true), Suggestion(text: "the")])
        #expect(!desk.engine.suggestions.contains { $0.isNext })
        desk.choose("the")
        #expect(desk.before == "I saw the ")
    }

    @Test func theTypedWordStandsFirstAndInQuotes() {
        for word in ["house", "teh"] {
            let desk = Desk("I saw the ")
            desk.type(word)
            #expect(desk.engine.suggestions.first == Suggestion(text: word, isVerbatim: true))
        }
    }

    @Test func spacesAfterAMarkOrAtTheStartStaySpaces() {
        let desk = Desk()
        desk.type("  ")
        #expect(desk.before == "  ")
        let other = Desk("Wait,")
        other.type("  ")
        #expect(other.before == "Wait,  ")
    }

    @Test func aMarkAfterAChosenWordTakesTheSpaceAway() {
        for (mark, result) in [(",", "Hello,"), ("?", "Hello?"), ("’", "Hello’"), ("-", "Hello -")] {
            let desk = Desk()
            desk.type("hel")
            desk.choose("Hello")
            #expect(desk.before == "Hello ")
            desk.type(mark)
            #expect(desk.before == result)
        }
    }

    @Test func aMarkAfterATypedSpaceKeepsIt() {
        let desk = Desk()
        desk.type("hello .")
        #expect(desk.before == "Hello .")
    }

    @Test func spaceAfterAChosenWordIsNotASecondSpace() {
        let desk = Desk()
        desk.type("hel")
        desk.choose("Hello")
        desk.type(" ")
        #expect(desk.before == "Hello ")
    }

    @Test func quotesCurlTheRightWay() {
        let desk = Desk("She said ")
        desk.type("”yes”")
        #expect(desk.before == "She said “yes”")
        let code = Desk("x = ", rules: FieldRules(curlsQuotes: false))
        code.type("”a”")
        #expect(code.before == "x = \"a\"")
    }

    // MARK: Correcting

    @Test func slipsAreCorrectedAtTheSpace() {
        for (typed, right) in [("teh", "the"), ("adn", "and"), ("becuase", "because"), ("recieve", "receive"),
                               ("tommorow", "tomorrow"), ("definately", "definitely"), ("seperate", "separate"),
                               ("thier", "their"), ("wierd", "weird"), ("freind", "friend"), ("untill", "until"),
                               ("occured", "occurred"), ("accross", "across"), ("beleive", "believe"), ("wich", "which"),
                               ("peopel", "people"), ("shoudl", "should")] {
            let desk = Desk("Well, ")
            desk.type(typed + " ")
            #expect(desk.before == "Well, \(right) ")
        }
    }

    /// "love u", "k", "size m": one letter in the middle of its key was meant.
    @Test func aLetterOnItsOwnStays() {
        let phone = PhoneWords()
        phone.known = Set("abcdefghijklmnopqrstuvwxyz".map(String.init))
        for spelling in [nil, phone] {
            for text in ["love u ", "how are u ", "where r u ", "r u ok ", "k ", "n ", "y ", "size m ", "t shirt ", "love u.", "plan b\n"] {
                let desk = Desk("So ", spelling: spelling)
                desk.type(text)
                #expect(desk.before == "So " + text)
            }
        }
        let desk = Desk("So ")
        desk.type("i am ")
        #expect(desk.before == "So I am ")
    }

    @Test func contractionsGetTheirApostrophe() {
        for (typed, right) in [("dont", "don’t"), ("im", "I’m"), ("cant", "can’t"), ("ive", "I’ve"), ("youre", "you’re"),
                               ("thats", "that’s"), ("didnt", "didn’t"), ("isnt", "isn’t"), ("theyre", "they’re"), ("i", "I")] {
            let desk = Desk("Well, ")
            desk.type(typed + " ")
            #expect(desk.before == "Well, \(right) ")
        }
    }

    @Test func realWordsThatLookLikeContractionsStay() {
        for sentence in ["We went well ", "They were here ", "Its colour ", "He is ill ", "Go to hell ", "She has a shell "] {
            let desk = Desk()
            desk.type(sentence)
            #expect(desk.before == sentence)
        }
    }

    @Test func ordinaryWritingIsLeftAlone() {
        let texts = [
            "The quick brown fox jumps over the lazy dog ",
            "I’ll be there around seven, save me a seat ",
            "Could you send the form to your sister ",
            "My cat ate a bat and now we are fine ",
            "Fir trees and wands and tins of paint ",
            "Lots of love from all of us at home ",
        ]
        for text in texts {
            let desk = Desk()
            desk.type(text)
            #expect(desk.before == text)
        }
    }

    @Test func namesGetTheirCapital() {
        let desk = Desk("We met ")
        desk.type("danny in london on monday ")
        #expect(desk.before == "We met Danny in London on Monday ")
    }

    @Test func whereTheFingerLandedDecides() {
        let desk = Desk("I need my ")
        desk.tap("j", leaningTo: "k"); desk.tap("w", leaningTo: "e"); desk.tap("y", leaningTo: "y"); desk.tap("s", leaningTo: "s")
        desk.type(" ")
        #expect(desk.before == "I need my keys ")
    }

    @Test func theWordBeforeDecides() {
        // The same touches, between r and f, in two sentences.
        for (start, right) in [("It is a gift ", "for"), ("I gave the dog some ", "food")] {
            let desk = Desk(start)
            desk.type(right == "for" ? "fo" : "foo")
            desk.tap(right == "for" ? "t" : "s", leaningTo: right == "for" ? "r" : "d")
            desk.type(" ")
            #expect(desk.before == start + right + " ")
        }
    }

    @Test func returnAndMarksCorrectToo() {
        let desk = Desk()
        desk.type("not teh, dont\n")
        #expect(desk.before == "Not the, don’t\n")
    }

    @Test func deleteAfterACorrectionGivesTheTypedWordBackForGood() {
        let desk = Desk("Call ")
        desk.type("teh ")
        #expect(desk.before == "Call the ")
        desk.type("⌫")
        #expect(desk.before == "Call teh")
        desk.type(" and teh ")
        #expect(desk.before == "Call teh and teh ")
    }

    @Test func deleteLaterIsAnOrdinaryDelete() {
        let desk = Desk("Call ")
        desk.type("teh a⌫⌫")
        #expect(desk.before == "Call the")
    }

    @Test func choosingTheQuotedWordKeepsIt() throws {
        let desk = Desk("Meet at ")
        desk.type("teh")
        let quoted = try #require(desk.engine.suggestions.first)
        #expect(quoted == Suggestion(text: "teh", isVerbatim: true))
        #expect(desk.offered.dropFirst().first == "the")
        #expect(desk.engine.suggestions.map(\.isNext) == [false, true, false], "space puts in the second one")
        desk.apply(desk.engine.edit(choosing: quoted, before: desk.before))
        desk.type("teh ")
        #expect(desk.before == "Meet at teh teh ")
    }

    @Test func wordsTheUserTaughtAreKeptAndPreferred() {
        let plain = Desk("Ask "), taught = Desk("Ask ", vocabulary: ["Kestrelle", "Anouk Vandermeer"])
        plain.type("kestrelle "); taught.type("kestrelle ")
        #expect(plain.before != "Ask Kestrelle " && taught.before == "Ask Kestrelle ")
        taught.type("vandermer ")
        #expect(taught.before == "Ask Kestrelle Vandermeer ")
    }

    /// A contact can be called Home, Will or Grace.
    @Test func aNameThatIsAnOrdinaryWordChangesNothing() {
        let phone = PhoneWords()
        phone.names = ["Home", "Will Marks", "Grace Baker", "Siobhan"]
        for text in ["I’m not home ", "they will be there ", "the baker marks the bread ", "say grace "] {
            let desk = Desk("Well, ", spelling: phone)
            desk.type(text)
            #expect(desk.before == "Well, " + text)
        }
        let desk = Desk("I’m not ", spelling: phone)
        desk.type("home")
        #expect(!desk.engine.suggestions.contains { $0.text == "Home" || $0.isNext })
        let swiped = Desk("I’m not ", spelling: phone)
        swiped.swipe("home")
        #expect(swiped.before == "I’m not home")
    }

    @Test func aTermThatIsAnOrdinaryWordIsOnlyOffered() {
        let desk = Desk("We use ", vocabulary: ["Overcast", "IT"])
        desk.type("overcast")
        #expect(desk.engine.suggestions.contains { $0.text == "Overcast" && !$0.isNext })
        desk.choose("Overcast")
        #expect(desk.before == "We use Overcast ")
        desk.type("and it is overcast ")
        #expect(desk.before == "We use Overcast and it is overcast ")
    }

    @Test func namesAndReplacementsFromThePhoneWork() {
        let phone = PhoneWords()
        phone.names = ["Siobhan Okonkwo"]
        phone.replacements = ["omw": "On my way!"]
        phone.known = ["skedaddled"]
        let desk = Desk("Ask ", spelling: phone)
        desk.type("okonkwo skedaddled omw ")
        #expect(desk.before == "Ask Okonkwo skedaddled On my way! ")
    }

    @Test(arguments: ["oknokwo", "okonwo", "okonkkwo", "okonkeo", "okonkw"])
    func aNameIsOfferedForASlip(_ typed: String) {
        let phone = PhoneWords()
        phone.names = ["Siobhan Okonkwo", "Bartholomew Quillfeather"]
        let desk = Desk("Ask ", spelling: phone)
        desk.type(typed)
        #expect(desk.offered.contains("Okonkwo"))
    }

    @Test func thePhoneHelpsWithWordsWeDoNotHave() {
        let phone = PhoneWords()
        phone.guesses = ["flibbertigibet": ["elephants", "flibbertigibbet"]]
        let desk = Desk("What a ", spelling: phone)
        desk.type("flibbertigibet ")
        #expect(desk.before == "What a flibbertigibbet ")
    }

    /// Nobody hits ë by accident: it takes holding the key.
    @Test func anAccentTheUserChoseStays() {
        let phone = PhoneWords()
        phone.known = ["zoë", "à", "andré", "maría", "über"]
        for spelling in [nil, phone] {
            for text in ["We met Zoë ", "The menu à la carte ", "Ask André ", "We met María and Sofía ", "It was über good "] {
                let desk = Desk(spelling: spelling)
                desk.type(text)
                #expect(desk.before == text)
            }
        }
        // One the phone knows by name still gets its capital.
        phone.names = ["Zoë"]
        let desk = Desk("We met ", spelling: phone)
        desk.type("zoë ")
        #expect(desk.before == "We met Zoë ")
    }

    @Test func addressesTagsAndNumbersAreNotTouched() {
        for text in ["mail teh@exampel.com ", "see #teh ", "www.teh.com ", "code 4teh "] {
            let desk = Desk("Now ")
            desk.type(text)
            #expect(desk.before == "Now " + text)
        }
        let off = Desk("Now ", rules: FieldRules(corrects: false))
        off.type("teh ")
        #expect(off.before == "Now teh " && off.offered.isEmpty)
    }

    @Test func namesAndOwnersAreLeftAlone() {
        for text in ["We met Thibault at the dogs’ home ", "Ask NLRB about it ", "It is my wife’s car "] {
            let desk = Desk()
            desk.type(text)
            #expect(desk.before == text)
        }
    }

    @Test func insideAWordNothingIsCorrected() {
        let desk = Desk("Now ")
        desk.after = "ory"
        desk.type("teh ")
        #expect(desk.before == "Now teh ")
    }

    @Test func slursAreNeverOfferedOrWritten() {
        let list = Desk.data.words
        for word in (0..<list.wordCount).filter(list.isHidden).enumerated().filter({ $0.offset % 9 == 0 }).map(\.element) {
            let text = list.text(of: word)
            guard let letters = Letters.of(text), letters.count > 2 else { continue }
            let desk = Desk("The ")
            desk.type(String(text.dropLast()).lowercased())
            #expect(!desk.offered.contains { $0.lowercased() == text.lowercased() }, "offered while typing")
            #expect(list.word(text) != nil, "typed out, it is left alone")
        }
    }

    // MARK: Suggestions

    @Test func suggestionsFinishTheWord() {
        let desk = Desk("I’ll meet you at the ")
        desk.type("ent")
        #expect(desk.engine.suggestions.first == Suggestion(text: "ent", isVerbatim: true))
        #expect(desk.offered.count == 3 && desk.offered.contains { $0.count > 4 && $0.hasPrefix("ent") })
    }

    @Test func suggestionsGuessTheNextWord() {
        let desk = Desk()
        desk.type("thank ")
        #expect(desk.offered.first == "you")
        #expect(Desk().offered.isEmpty, "an empty field has nothing to go by")
    }

    @Test func suggestionsTakeTheCapitalsOfTheWord() {
        let desk = Desk()
        desk.type("Tomor")
        #expect(desk.offered.contains("Tomorrow"))
    }

    // MARK: Swiping

    @Test func aSwipeWritesTheWordAndASpace() {
        let desk = Desk()
        desk.swipe("hello"); desk.swipe("there")
        #expect(desk.before == "Hello there")
        #expect(desk.offered.count == 3, "three others stay to swap it")
    }

    @Test func aSwipeAfterALetterStartsAWordOfItsOwn() {
        let desk = Desk()
        desk.type("so"); desk.swipe("what")
        #expect(desk.before == "So what")
        let quoted = Desk("“")
        quoted.swipe("what")
        #expect(quoted.before == "“What")
    }

    @Test func guessesShowWhileTheFingerMoves() {
        let desk = Desk("Come to the ")
        desk.swipe("house", isFinal: false)
        #expect(desk.before == "Come to the " && desk.offered.count == 3)
        // Where the word that space puts in stands too.
        #expect(desk.offered[1] == "house" && desk.engine.suggestions.map(\.isNext) == [false, true, false])
    }

    @Test func swappingASwipedWordKeepsTheChoiceOpen() throws {
        let desk = Desk("Come to the ")
        desk.swipe("house")
        let other = try #require(desk.offered.first)
        desk.choose(other)
        #expect(desk.before == "Come to the \(other)")
        desk.choose("house")
        #expect(desk.before == "Come to the house")
    }

    @Test func deleteTakesASwipedWordAway() {
        for text in ["Come to the", "Come to the "] {
            let desk = Desk(text)
            desk.swipe("house")
            #expect(desk.before == "Come to the house")
            desk.type("⌫")
            #expect(desk.before == "Come to the ")
            desk.type("⌫")
            #expect(desk.before == "Come to the")
        }
        // After a space it is a word like any other.
        let spaced = Desk("Come to the ")
        spaced.swipe("house"); spaced.type(" ⌫⌫")
        #expect(spaced.before == "Come to the hous")
    }

    /// The space comes with what needs one, so a message does not end in a space nobody typed.
    @Test(arguments: [
        ("a", "I think tomorrow a"), ("3", "I think tomorrow 3"), ("(", "I think tomorrow ("), ("\"", "I think tomorrow “"),
        ("$", "I think tomorrow $"), ("🙂", "I think tomorrow 🙂"),
        (" ", "I think tomorrow "), ("  ", "I think tomorrow. "), ("\n", "I think tomorrow\n"),
        (".", "I think tomorrow."), (",", "I think tomorrow,"), ("?", "I think tomorrow?"), (")", "I think tomorrow)"),
        ("-", "I think tomorrow-"), ("’s", "I think tomorrow’s"), ("/", "I think tomorrow/"),
    ])
    func whatFollowsASwipedWordDecidesTheSpace(typed: String, text: String) {
        let desk = Desk("I think ")
        desk.swipe("tomorrow"); desk.type(typed)
        #expect(desk.before == text)
    }

    @Test func aQuoteAfterASwipedWordClosesOneThatIsOpen() {
        let desk = Desk("He said “")
        desk.swipe("hello"); desk.type("\"")
        #expect(desk.before == "He said “hello”")
    }

    @Test func aSwipedWordIsNeverCorrectedAndTheNextLetterStartsAWord() {
        let desk = Desk("Ask ", vocabulary: ["Kestrelle"], rules: FieldRules(capitals: .words))
        desk.swipe("kestrelle")
        #expect(desk.engine.isShifted, "every word of this field has a capital")
        desk.type("teh ")
        #expect(desk.before == "Ask Kestrelle The ")
    }

    @Test func aMarkAfterASwipeStaysAtTheWordAndTheNextSwipeBringsASpace() {
        let desk = Desk()
        desk.swipe("hello"); desk.type(","); desk.swipe("there"); desk.type("!")
        #expect(desk.before == "Hello, there!")
    }

    @Test func aSwipedWordAfterTheEndOfASentenceGetsACapital() {
        for mark in [".", "?", "!"] {
            let desk = Desk()
            desk.swipe("hello"); desk.type(mark); desk.swipe("there"); desk.swipe("house")
            #expect(desk.before == "Hello\(mark) There house")
        }
    }

    /// Swipe "house", tap .com. A space there makes a search of an address, or a wrong password.
    @Test func addressesGetNoSpaceNobodyTyped() {
        let rules = FieldRules(capitals: .none, corrects: false, curlsQuotes: false, joinsDashes: false, joinsDots: false, addsSpaces: false)
        let site = Desk("", rules: rules)
        site.swipe("house"); site.type(".com")
        #expect(site.before == "house.com")
        let key = Desk("", rules: rules)
        key.swipe("house"); key.send(.character(".com", candidates: [:]))
        #expect(key.before == "house.com")
        let mail = Desk("", rules: rules)
        mail.swipe("hello"); mail.type("@"); mail.swipe("house"); mail.type("."); mail.swipe("there")
        #expect(mail.before == "hello@house.there")
        let shown = Desk("", rules: rules)
        shown.swipe("house"); shown.type("9x"); shown.swipe("there")
        #expect(shown.before == "house9xthere")
        // Where words are searched for too, the key for .com still ends an address.
        let search = Desk("")
        search.swipe("apple"); search.send(.character(".com", candidates: [:]))
        #expect(search.before == "Apple.com")
    }

    @Test func wordsTheUserTaughtCanBeSwiped() {
        let desk = Desk("Ask ", vocabulary: ["Kestrelle"])
        desk.swipe("kestrelle")
        #expect(desk.before == "Ask Kestrelle")
    }

    @Test func aNameAlreadyInTheTextCanBeSwiped() {
        let desk = Desk("Nechervan is late. Ask ")
        desk.swipe("nechervan")
        #expect(desk.before == "Nechervan is late. Ask Nechervan")
        let elsewhere = Desk("He is late. Ask ")
        elsewhere.swipe("nechervan")
        #expect(!elsewhere.before.contains("Nechervan"), "nothing is remembered from another text")
        // A word that is still being written is not one yet.
        let begun = Desk("Ask Necherv")
        begun.swipe("necherv")
        #expect(!begun.before.hasSuffix("Necherv Necherv"))
    }

    @Test func swipesFollowShift() {
        let desk = Desk("We saw ")
        desk.send(.shift(isOn: true, isLocked: true))
        desk.swipe("house")
        #expect(desk.before == "We saw HOUSE")
    }

    // MARK: Deleting and moving

    @Test func deletingWordsTakesTheSpaceBehindThem() {
        let desk = Desk("One two three  ")
        desk.send(.deleteWord)
        #expect(desk.before == "One two ")
        desk.send(.deleteWord); desk.send(.deleteWord); desk.send(.deleteWord)
        #expect(desk.before == "")
    }

    @Test func aChangeByTheAppStartsAfresh() {
        let desk = Desk("Call ")
        desk.type("teh ")
        desk.before = ""
        desk.engine.contextChanged(before: "", after: "")
        #expect(desk.engine.isShifted)
        desk.type("⌫")
        #expect(desk.before == "", "nothing of the old field comes back")
    }

    /// A terminal or a game may never show its text. The first letter is a capital, the rest is not.
    @Test func aFieldThatShowsNothingIsNotShoutedAt() {
        let engine = Desk("").engine
        var typed = ""
        for key in "hey" {
            let letter = engine.isShifted ? key.uppercased() : String(key)
            typed += engine.edit(for: .character(letter, candidates: [:]), before: "", after: "").insert
            engine.contextChanged(before: "", after: "")
        }
        #expect(typed == "Hey")
    }

    @Test func swipedWordsStandApartInAFieldThatShowsNothing() {
        let engine = Desk("").engine
        var typed = ""
        for word in ["hello", "there", "house"] {
            typed += engine.edit(for: .swipe(Desk.path(word), isFinal: true), before: "", after: "").insert
            engine.contextChanged(before: "", after: "")
        }
        typed += engine.edit(for: .character("a", candidates: [:]), before: "", after: "").insert
        #expect(typed == "Hello there house a")
    }

    @Test func aReturnIsHandedOverOnItsOwn() {
        #expect(TextEdit(delete: 2, insert: "he\n").steps == [TextEdit(delete: 2, insert: "he"), TextEdit(insert: "\n")])
        #expect(TextEdit(delete: 1, insert: "\n").steps == [TextEdit(delete: 1), TextEdit(insert: "\n")])
        for whole in [TextEdit(insert: "\n"), TextEdit(insert: "a"), TextEdit(delete: 1)] { #expect(whole.steps == [whole]) }
    }

    @Test func ourOwnChangeComingBackChangesNothing() {
        let desk = Desk("Call ")
        desk.type("teh ")
        // Apps often show only the end of the text.
        desk.engine.contextChanged(before: "the ", after: "")
        desk.type("⌫")
        #expect(desk.before == "Call teh")
    }
}
