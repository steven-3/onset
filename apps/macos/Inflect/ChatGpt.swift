import AppKit
import SwiftUI
import InflectCore

extension ProviderId { static let chatgpt: Self = "chatgpt" }

extension ChatGptStatus {
    /// Whether the service is connected, needs the user, or is not there.
    var title: String {
        switch state {
        case .signedOut: CoreCopy.chatgptSignedOut
        case .waitingForBrowser: CoreCopy.chatgptWaiting
        case .connected(planUse: false): CoreCopy.chatgptPlanOff
        case .connected: limitReached ? CoreCopy.chatgptLimit : CoreCopy.chatgptInUse
        case .signInAgain: CoreCopy.chatgptSignInAgain
        }
    }
    var about: String? {
        switch state {
        case .signedOut: email
        case .waitingForBrowser: CoreCopy.chatgptWaitingAbout
        case .connected(planUse: false): CoreCopy.chatgptPlanOffAbout
        case .connected: limitReached ? CoreCopy.chatgptLimitAbout : email
        case .signInAgain: CoreCopy.chatgptSignInAgainAbout
        }
    }
    var symbol: String {
        switch state {
        case .signedOut: "person.crop.circle"
        case .waitingForBrowser: "safari"
        case .connected(planUse: true) where !limitReached: "checkmark.circle"
        case .connected, .signInAgain: "exclamationmark.triangle"
        }
    }
    var tint: Color {
        switch state {
        case .signedOut, .waitingForBrowser: Onset.secondary
        case .connected(planUse: true) where !limitReached: Onset.success
        case .connected, .signInAgain: Onset.warning
        }
    }
    /// What the main button does to go on, when there is something.
    var signIn: String? {
        switch state {
        case .signedOut: CoreCopy.chatgptContinue
        case .connected(planUse: false): CoreCopy.chatgptAllowPlan
        case .signInAgain: CoreCopy.chatgptSignInAgain
        case .waitingForBrowser, .connected: nil
        }
    }
    var isSignedIn: Bool {
        switch state {
        case .connected, .signInAgain: true
        case .signedOut, .waitingForBrowser: false
        }
    }
}

/// The first of the services: a plan the user has already.
struct ChatGptRow: View {
    @Environment(Store.self) private var store
    let use: String
    @State private var open = false

    var body: some View {
        let status = store.chatgpt
        SettingRow("ChatGPT", help: help(status)) {
            if status?.isSignedIn == true {
                Button("Edit") { open = true }.accessibilityLabel("Edit ChatGPT")
            } else {
                Button(CoreCopy.chatgptContinue) { open = true }
            }
        }
        .task { await store.readChatgpt() }
        .sheet(isPresented: $open) { ChatGptSheet() }
    }

    private func help(_ status: ChatGptStatus?) -> String {
        guard let status, status.isSignedIn else { return CoreCopy.chatgptAbout }
        if status.state == .connected(planUse: true) { return "\(status.title). \(use)" }
        return status.title
    }
}

/// The sign-in of a ChatGPT plan, and the model it rewrites with.
struct ChatGptSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var model = ""
    @State private var working = false
    @State private var disconnecting = false
    /// Nobody was signed in before on this Mac, so the sign-in ends with a word about the plan.
    @State private var isFirst = false
    @State var welcome = false
    @State private var message: String?

    private var status: ChatGptStatus? { store.chatgpt }
    private var saved: ProviderConfig? { store.settings.providers.first { $0.id == .chatgpt } }
    private var savedModel: String? {
        if case let .chatGpt(model, _) = saved?.kind { model } else { nil }
    }
    /// An empty field is no change: it is so until the saved name is read, and it cannot be saved.
    private var changed: Bool { savedModel != nil && !model.isEmpty && model != savedModel }
    private var connected: Bool { savedModel != nil && status?.state == .connected(planUse: true) }
    private var fixesSlips: Binding<Bool> {
        Binding(get: { store.settings.fixSlips == .chatgpt },
                set: { on in store.update { $0.fixSlips = on ? .chatgpt : nil } })
    }
    private var waiting: Bool { status?.state == .waitingForBrowser }

    var body: some View {
        Group {
            if welcome { welcomePage } else { page }
        }
        .motion(status?.state)
        .task {
            await store.readChatgpt()
            model = savedModel ?? ""
        }
        .task(id: waiting) { await wait() }
        .onChange(of: savedModel) { model = savedModel ?? "" }
        .confirmationDialog("Disconnect ChatGPT?", isPresented: $disconnecting) {
            Button("Disconnect", role: .destructive) { Task { await disconnect() } }
        } message: { Text("Modes that use it go back to word rules.") }
    }

    private var welcomePage: some View {
        SheetPage(CoreCopy.chatgptWelcome) {
            Text(CoreCopy.chatgptWelcomeAbout).muted().fixedSize(horizontal: false, vertical: true)
        } buttons: {
            ManageUsage()
            Spacer()
            Button(CoreCopy.chatgptWelcomeDone) { welcome = false }.buttonStyle(.main).keyboardShortcut(.defaultAction)
        }
    }

    private var page: some View {
        SheetPage("ChatGPT") {
            // Once it is connected, the switch says what is sent.
            Text(connected ? CoreCopy.chatgptAbout : "\(CoreCopy.chatgptAbout) \(serviceUsedFor(name: "ChatGPT"))")
                .muted().fixedSize(horizontal: false, vertical: true)
            if let status {
                Card {
                    state(status)
                    if connected {
                        Rule()
                        SettingRow(CoreCopy.chatgptSlips, help: CoreCopy.chatgptSlipsAbout) {
                            Toggle(CoreCopy.chatgptSlips, isOn: fixesSlips).accessibilityIdentifier("chatgpt_slips")
                        }
                        Rule()
                        ConnectionTest(service: .chatgpt, idle: changed ? "Save your changes before testing." : CoreCopy.chatgptTestAbout,
                                       blocked: changed).id(model)
                    }
                }
            }
            if savedModel != nil { LineField("Model", text: $model).labeled("Model") }
            if let problem = message ?? status?.problem {
                Text(problem).foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true)
            }
        } buttons: { buttons }.onExitCommand { dismiss() }
    }

    private func state(_ status: ChatGptStatus) -> some View {
        HStack(spacing: Space.row) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Label { Text(status.title) } icon: { Image(systemName: status.symbol).foregroundStyle(status.tint) }
                    .font(Type.label)
                if let about = status.about {
                    Text(about).font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            switch status.state {
            case .connected where !status.limitReached: ManageUsage()
            case .signedOut where status.knowsAccount, .signInAgain:
                Button(CoreCopy.chatgptOtherAccount) { signIn(another: true) }.disabled(working)
            default: EmptyView()
            }
        }.cardRow()
    }

    @ViewBuilder private var buttons: some View {
        if status?.isSignedIn == true {
            Button("Disconnect…", role: .destructive) { disconnecting = true }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                .disabled(working)
        }
        Spacer()
        if waiting {
            Button("Cancel") { Task { await cancel() } }.keyboardShortcut(.cancelAction)
        } else {
            let next = status?.signIn != nil || status?.limitReached == true || changed
            // Nothing is left to do, so Done is the main button.
            Button(saved == nil || changed ? "Cancel" : "Done") { dismiss() }.buttonStyle(next ? .other : .main)
                .keyboardShortcut(next ? .cancelAction : .defaultAction)
            if let title = status?.signIn {
                Button(title) { signIn(another: false) }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(working)
            } else if status?.limitReached == true && !changed {
                Button("\(CoreCopy.chatgptManageUsage) ↗") { if let page = URL(string: CoreCopy.chatgptUsagePage) { NSWorkspace.shared.open(page) } }
                    .buttonStyle(.main).keyboardShortcut(.defaultAction)
            } else if changed {
                Button("Save") { save() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            }
        }
    }

    private func signIn(another: Bool) {
        isFirst = status?.knowsAccount == false
        run {
            let page = try await store.engine.startChatgptSignIn(anotherAccount: another)
            await store.readChatgpt()
            if let url = URL(string: page) { NSWorkspace.shared.open(url) }
        }
    }

    /// Looks for the browser's return until it has come, or the sheet closes.
    private func wait() async {
        guard waiting else { return }
        while waiting {
            do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
            await store.readChatgpt()
        }
        welcome = isFirst && status?.state == .connected(planUse: true)
    }

    private func cancel() async {
        do { try await store.engine.cancelChatgptSignIn() } catch { message = error.userMessage }
        await store.readChatgpt()
    }

    private func disconnect() async {
        working = true
        defer { working = false }
        do { message = try await store.engine.disconnectChatgpt() ? nil : CoreCopy.chatgptNotRevoked }
        catch { message = error.userMessage }
        await store.readChatgpt()
    }

    private func run(_ work: @escaping () async throws -> Void) {
        working = true
        message = nil
        Task {
            defer { working = false }
            do { try await work() } catch { message = error.userMessage }
        }
    }

    private func save() {
        guard var config = saved, case let .chatGpt(_, key) = config.kind else { return }
        let name = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return message = "Enter a model name." }
        config.kind = .chatGpt(model: name, key: key)
        message = nil
        store.perform { try $0.updateProvider(config) }
    }
}

/// The page of ChatGPT that shows what the plan was used for and sets its limits.
private struct ManageUsage: View {
    var body: some View {
        if let page = URL(string: CoreCopy.chatgptUsagePage) {
            Link("\(CoreCopy.chatgptManageUsage) ↗", destination: page).buttonStyle(.textLink)
        }
    }
}
