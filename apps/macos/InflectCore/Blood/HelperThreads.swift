// What `FfiHelperDesk.threads` answers with. The same as crates/inflect-ffi/src/helper_threads.rs, and made by
// blood/engine/helper/threads.blood.

public enum FfiThreadState: String, Sendable, Codable {
    case working, waiting, finished, failed, stopped, idle
}

/// "Runs", "12 min", "Login page", "Garden".
public struct FfiThreadRow: Hashable, Sendable, Codable {
    public var id: String
    /// Whose thread it is, by the id of its connection.
    public var source: String
    public var title: String
    public var place: String
    public var state: FfiThreadState
    public var what: String
    public var span: String

    public init(id: String, source: String, title: String, place: String, state: FfiThreadState, what: String, span: String) {
        self.id = id
        self.source = source
        self.title = title
        self.place = place
        self.state = state
        self.what = what
        self.span = span
    }
}

/// A message before it is sent.
public struct FfiThreadDraft: Hashable, Sendable, Codable {
    /// For `sendDraft`. Another draft has another number.
    public var number: UInt64
    /// The thread it goes to, for a link.
    public var id: String
    public var title: String
    public var place: String
    /// What the thread asked, or empty for a message.
    public var question: String
    /// The answers to pick from. A click puts one into the text, or sends it: see `atOnce`.
    public var options: [String]
    /// The user may write something else.
    public var free: Bool
    public var text: String
    /// Why it cannot go out as it is, or empty.
    public var problem: String
    /// Why it did not go out and what to do, above everything else, or empty.
    public var note: String
    /// The word on the button that opens the thread and comes first, or empty.
    public var open: String
    public var send: String
    public var cancel: String
    /// A click on an option is the answer.
    public var atOnce: Bool

    public init(number: UInt64, id: String, title: String, place: String, question: String, options: [String], free: Bool, text: String, problem: String, note: String, open: String, send: String, cancel: String, atOnce: Bool = false) {
        self.number = number
        self.id = id
        self.title = title
        self.place = place
        self.question = question
        self.options = options
        self.free = free
        self.text = text
        self.problem = problem
        self.note = note
        self.open = open
        self.send = send
        self.cancel = cancel
        self.atOnce = atOnce
    }
}

/// The sign-in that may write is missing. The button is for `allowWriting`.
public struct FfiThreadAllow: Hashable, Sendable, Codable {
    public var server: String
    public var button: String

    public init(server: String, button: String) {
        self.server = server
        self.button = button
    }
}

/// What a card about threads has beside its `FfiHelperAlert`.
public struct FfiThreadCard: Hashable, Sendable, Codable {
    public var rows: [FfiThreadRow]
    /// A click on a row is for `pickThread`. Otherwise it opens the thread.
    public var picks: Bool
    /// Lines under the rows.
    public var notes: [String]
    public var draft: FfiThreadDraft?
    public var allow: FfiThreadAllow?

    public init(rows: [FfiThreadRow], picks: Bool, notes: [String], draft: FfiThreadDraft?, allow: FfiThreadAllow?) {
        self.rows = rows
        self.picks = picks
        self.notes = notes
        self.draft = draft
        self.allow = allow
    }
}

/// Whether Onset may write to the threads of a machine, for the settings.
public struct FfiThreadWriting: Hashable, Sendable, Codable {
    public var server: String
    public var name: String
    public var line: String
    public var allowed: Bool
    /// The word on the button for `allowWriting`, or empty.
    public var button: String

    public init(server: String, name: String, line: String, allowed: Bool, button: String) {
        self.server = server
        self.name = name
        self.line = line
        self.allowed = allowed
        self.button = button
    }
}

/// What the shell does for the timers, beside the card. Made by blood/engine/helper/timers.blood.
public struct FfiTimersView: Hashable, Sendable, Codable {
    /// Play the sound once now.
    public var rings: Bool
    public var isRunning: Bool
    public var keepsAwake: Bool
    /// Keep these in the settings.
    public var save: [FfiHelperTimer]?

    public init(rings: Bool, isRunning: Bool, keepsAwake: Bool, save: [FfiHelperTimer]?) {
        self.rings = rings
        self.isRunning = isRunning
        self.keepsAwake = keepsAwake
        self.save = save
    }
}

/// What Buddy has to ask before he uses a tool that may change something. The call itself stays in the engine.
public struct FfiToolOffer: Hashable, Sendable, Codable {
    public struct Input: Hashable, Sendable, Codable {
        public var name: String
        public var value: String

        public init(name: String, value: String) {
            self.name = name
            self.value = value
        }
    }

    public var number: UInt64
    public var server: String
    public var tool: String
    public var inputs: [Input]

    public init(number: UInt64, server: String, tool: String, inputs: [Input]) {
        self.number = number
        self.server = server
        self.tool = tool
        self.inputs = inputs
    }
}

/// What comes before an answer.
enum AnswerPart: Decodable {
    case text(String), asks(FfiToolOffer)

    init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Text": self = .text(try it.field("0"))
        case "Asks": self = .asks(try it.field("0"))
        default: throw it.unknown
        }
    }
}

/// For `Engine.answer`, as `FfiTalkOrder.ask`.
public struct FfiThreadQuestion: Hashable, Sendable, Codable {
    public var id: UInt64
    public var system: String
    public var user: String
    /// See `FfiTalkOrder.ask`. A question about threads has none.
    public var search: FfiQuestionSearch?
    /// The engine puts the text of the window in front into the question. This side never sees it.
    public var window = false

    public init(id: UInt64, system: String, user: String, search: FfiQuestionSearch? = nil, window: Bool = false) {
        self.id = id
        self.system = system
        self.user = user
        self.search = search
        self.window = window
    }
}

/// What a question needs that may be looked up. The engine made it and reads it again.
public struct FfiQuestionSearch: Hashable, Sendable, Codable {
    public var itself: String
    public var asks: String
    public var reads: String
    public var message: String
    public var onlyTool: String
}

/// A page that the answer on the card cites. The address is always https.
public struct FfiSource: Hashable, Sendable, Codable {
    public var host: String
    public var url: String
    /// What its button does.
    public var label: String

    public init(host: String, url: String, label: String) {
        self.host = host
        self.url = url
        self.label = label
    }
}

public struct FfiThreadsView: Hashable, Sendable, Codable {
    public var card: FfiThreadCard?
    /// Empty while the switch is off.
    public var writing: [FfiThreadWriting]
    /// The waiting threads for `answerThread`, and the word on that button.
    public var answerable: [String]
    public var answer: String
    /// To be asked once.
    public var ask: FfiThreadQuestion?
    /// The question that the card could not answer, for its field.
    public var again: String
    public var sources: [FfiSource]
    /// Drawn below the title of the card.
    public var show: FfiShow?
    /// To be kept in the settings: the place whose weather was found.
    public var weatherPlace: String?
    /// It is time for the morning brief: `FfiHelperDesk.brief`, once.
    public var brief = false

    public init(card: FfiThreadCard?, writing: [FfiThreadWriting], answerable: [String], answer: String, ask: FfiThreadQuestion?, again: String, sources: [FfiSource] = [], show: FfiShow? = nil) {
        self.card = card
        self.writing = writing
        self.answerable = answerable
        self.answer = answer
        self.ask = ask
        self.again = again
        self.sources = sources
        self.show = show
    }
}

/// Other apps on this Mac that use Buddy, for the Buddy page.
public struct FfiGuestsView: Hashable, Sendable, Codable {
    public var rows: [FfiConnection]
    /// JSON to paste into the settings of an app. Empty where the helper cannot run.
    public var settings: String

    public init(rows: [FfiConnection], settings: String) { (self.rows, self.settings) = (rows, settings) }
}

/// A reminder that another app wants to add. `number` is for `FfiHelperDesk.reminderAdded`.
public struct FfiGuestReminder: Hashable, Sendable, Codable {
    public var number: UInt64
    public var title: String
    public var due: UInt64
    public var wholeDay: Bool

    public init(number: UInt64, title: String, due: UInt64, wholeDay: Bool) {
        (self.number, self.title, self.due, self.wholeDay) = (number, title, due, wholeDay)
    }
}
