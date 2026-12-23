import SwiftUI

/// One note in the system’s own editor. Dictate in the tab bar goes on at the end of it, Dictate
/// above the keyboard at the cursor.
struct NoteScreen: View {
    let id: UUID
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var text = ""
    @State private var selection: TextSelection?
    /// The user was typing when they tapped Dictate, and goes on typing after it.
    @State private var wasWriting = false
    @FocusState private var isWriting: Bool

    private var note: Note? { model.library.notes[id] }

    var body: some View {
        TextEditor(text: $text, selection: $selection)
            .focused($isWriting)
            .font(.body)
            .foregroundStyle(Palette.text)
            .scrollContentBackground(.hidden)
            .scrollDismissesKeyboard(.interactively)
            .contentMargins(.horizontal, 12, for: .scrollContent)
            .frame(maxWidth: CardList<EmptyView>.widest)
            .frame(maxWidth: .infinity)
            .background { Palette.canvas.ignoresSafeArea() }
            .accessibilityLabel("Note")
            .navigationTitle(note.map { $0.created.formatted(.dateTime.day().month(.wide)) } ?? "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar }
            .onChange(of: note?.text, initial: true) { if let saved = note?.text, saved != text { text = saved } }
            .onChange(of: text) { if let note, note.text != text { model.write(text, in: note) } }
            .onChange(of: model.talk.added) { if let added = model.talk.added, added.note == id { show(added) } }
            // Cancelled, or nothing heard.
            .onChange(of: model.talk.isOpen) { if !model.talk.isOpen, wasWriting { goOnWriting() } }
            .sensoryFeedback(.success, trigger: model.talk.added) { $1?.note == id }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .topBarTrailing) {
            if let note {
                CopyTextButton(text: note.text) { isCopied in
                    Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                        .font(.body).contentTransition(.symbolEffect(.replace))
                }
                ShareLink(item: note.text)
                Button("Delete", systemImage: "trash") { model.delete(note) }
            }
        }
        ToolbarItemGroup(placement: .keyboard) {
            Button("Dictate", systemImage: "mic.fill", action: dictate)
            Spacer()
            Button("Done", systemImage: "keyboard.chevron.compact.down") { isWriting = false }
        }
    }

    private func dictate() {
        let cursor = cursor
        (wasWriting, isWriting, selection) = (true, false, nil)
        // What the keyboard was about to correct arrives first.
        Task { if let note { model.dictate(in: note, at: cursor) } }
    }

    /// Characters before the cursor. Selected words stay: the new ones go behind them.
    private var cursor: Int? {
        guard case .selection(let range) = selection?.indices, range.upperBound <= text.endIndex else { return nil }
        return text.distance(from: text.startIndex, to: range.upperBound)
    }

    private func show(_ added: AppTalk.Added) {
        if let note { text = note.text }
        if wasWriting { selection = TextSelection(insertionPoint: text.index(text.startIndex, offsetBy: added.end, limitedBy: text.endIndex) ?? text.endIndex) }
        if voiceOver { AccessibilityNotification.Announcement(added.text).post() }
    }

    private func goOnWriting() { (wasWriting, isWriting) = (false, true) }
}
