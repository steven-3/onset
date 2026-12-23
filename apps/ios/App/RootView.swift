import SwiftUI

struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver

    var body: some View {
        @Bindable var model = model
        ZStack {
            if model.settings.finishedSetup {
                MainTabs()
                    .accessibilityHidden(model.talk.isOpen || model.setup != nil)
            }
            if model.talk.isOpen {
                TalkScreen()
                    .transition(TalkTransition())
                    .zIndex(1)
            }
            if let setup = model.setup {
                SetupFlow(setup: setup)
                    .transition(reduceMotion || !setup.isSingle
                        ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                    .accessibilityHidden(model.talk.isOpen && !setup.isSingle)
                    // The Action Button may start a dictation before setup is done. Then the
                    // screen with Stop is in front.
                    .zIndex(setup.isSingle ? 2 : 0)
            }
        }
        .background(Palette.canvas.ignoresSafeArea())
        // Here and not on the talk screen, which is gone when the words are a note.
        .sensoryFeedback(.success, trigger: model.talk.outcome?.dictation.id) { $1 != nil }
        .animation(Moves.grow(reduceMotion), value: model.talk.isOpen)
        .animation(Moves.grow(reduceMotion), value: model.setup == nil)
        .alert(model.failure ?? "", isPresented: $model.hasFailure) {} message: { Text("Try again.") }
        .onChange(of: scenePhase, initial: true) {
            if scenePhase == .active { Task { await model.activate() } }
        }
        .onChange(of: voiceOver, initial: true) {
            model.undoSeconds = voiceOver ? Tokens.Seconds.undoSpoken : Tokens.Seconds.undo
        }
        .onChange(of: model.talk.isOver) { if model.talk.isOver { model.talk.close() } }
        // Setup may be done while its last screen still moves away.
        .onChange(of: model.setup?.isDone) { if model.setup?.isDone == true { model.closeSetup() } }
    }
}

private struct MainTabs: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        TabView(selection: $model.place) {
            Tab("History", systemImage: "clock", value: Place.history) { HistoryScreen() }
            Tab("Notes", systemImage: "note.text", value: Place.notes) { NotesScreen() }
            Tab("Modes", systemImage: "slider.horizontal.3", value: Place.modes) { ModesScreen() }
            Tab("Vocabulary", systemImage: "character.book.closed", value: Place.vocabulary) { VocabularyScreen() }
            // The talk screen covers this tab, so it has nothing of its own to show.
            if #available(iOS 27.0, *) {
                Tab("Dictate", systemImage: "mic.fill", value: Place.dictate, role: .prominent) { Palette.canvas.ignoresSafeArea() }
            } else {
                // iOS 26 gives only a search tab its own place at the end of the bar.
                Tab(value: Place.dictate, role: .search) {
                    Palette.canvas.ignoresSafeArea()
                } label: {
                    Label { Text("Dictate") } icon: { Image(uiImage: Self.microphoneOnDisc) }
                }
            }
        }
        .tint(Palette.action)
        .tabBarMinimizeBehavior(.onScrollDown)
    }

    private static let microphoneOnDisc = UIImage(
        systemName: "mic.circle.fill",
        withConfiguration: UIImage.SymbolConfiguration(pointSize: Tokens.Size.touch))!
}
