import SwiftUI

/// One note in the system’s own editor. Dictate in the tab bar goes on at the end of it, Dictate
/// above the keyboard at the cursor.
struct NoteScreen: View {
    let id: UUID
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var text = ""
    @State private var selection: TextSelection?
    /// The user was typing here when they tapped Dictate, and goes on typing after it.
    @State private var leftAt: Int?
    /// Goes up when words were added at the end.
    @State private var additions = 0
    @FocusState private var isWriting: Bool

    private var note: Note? { model.library.notes[id] }

    var body: some View {
        TextEditor(text: $text, selection: $selection)
            .accessibilityLabel("Note")
            .focused($isWriting)
            .font(.words)
            .foregroundStyle(Palette.text)
            .scrollContentBackground(.hidden)
            .background { EndOfEditor(additions: additions) }
            .scrollDismissesKeyboard(.interactively)
            // The editor forgets content margins when its text changes.
            .padding(.horizontal, Tokens.Space.gap)
            .frame(maxWidth: Tokens.Size.readableWidth)
            .frame(maxWidth: .infinity)
            .toastBar()
            // Room for the two buttons that float above the keyboard.
            .padding(.bottom, isWriting ? Tokens.Size.touch : 0)
            .background { Palette.canvas.ignoresSafeArea() }
            .navigationTitle(note.map { $0.created.formatted(.dateTime.day().month(.wide)) } ?? "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar }
            .onAppear { if note?.isBlank == true, !model.talk.isOpen { isWriting = true } }
            .onChange(of: note?.text, initial: true) { if let saved = note?.text, saved != text { text = saved } }
            .onChange(of: text) { if let note, note.text != text { model.write(text, in: note) } }
            .onChange(of: model.talk.added) { if let added = model.talk.added, added.note == id { show(added) } }
            .onChange(of: model.talk.isOpen) { if !model.talk.isOpen { goOnWriting() } }
            .sensoryFeedback(.success, trigger: model.talk.added) { $1?.note == id }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .topBarTrailing) {
            if let note {
                CopyTextButton(text: note.text).disabled(note.isBlank)
                ShareLink(item: note.text).disabled(note.isBlank)
                Button(said.delete, systemImage: "trash") { model.delete(note) }
            }
        }
        ToolbarItemGroup(placement: .keyboard) {
            Button("Dictate", systemImage: "mic.fill", action: dictate)
            Spacer()
            Button("Done", systemImage: "keyboard.chevron.compact.down") { isWriting = false }
        }
    }

    private func dictate() {
        let cursor = cursor ?? text.count
        (leftAt, isWriting, selection) = (cursor, false, nil)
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
        if leftAt != nil { leftAt = added.end } else { additions += 1 }
        if voiceOver { AccessibilityNotification.Announcement(added.text).post() }
    }

    private func goOnWriting() {
        guard let cursor = leftAt else { return }
        if let note { text = note.text }
        let place = text.index(text.startIndex, offsetBy: cursor, limitedBy: text.endIndex) ?? text.endIndex
        (leftAt, selection, isWriting) = (nil, TextSelection(insertionPoint: place), true)
    }
}

/// Brings the end of the text editor it is behind into sight. The editor follows its cursor only while
/// the keyboard is up, and SwiftUI has no other way to scroll it.
private struct EndOfEditor: UIViewRepresentable {
    let additions: Int

    func makeUIView(context: Context) -> UIView { UIView() }

    func updateUIView(_ view: UIView, context: Context) {
        // Dark mode and the like bring it here too.
        guard view.tag != additions else { return }
        view.tag = additions
        // Once the editor has the new text.
        Task {
            guard let editor = sequence(first: view, next: \.superview).lazy.compactMap(\.editor).first else { return }
            editor.layoutIfNeeded()
            editor.scrollRangeToVisible(NSRange(location: editor.text.utf16.count, length: 0))
        }
    }
}

private extension UIView {
    var editor: UITextView? { self as? UITextView ?? subviews.lazy.compactMap(\.editor).first }
}
