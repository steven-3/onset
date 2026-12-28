import AppKit
import SwiftUI
import InflectCore

extension ProviderId {
    static let chatgpt: Self = "chatgpt"
    static let grok: Self = "grok"
}

extension ChatGptStatus {
    var title: String {
        switch state {
        case .signedOut: CoreCopy.chatgptSignedOut
        case .waitingForBrowser: CoreCopy.chatgptWaiting
        case .connected(planUse: false): CoreCopy.chatgptPlanOff
        case .connected: limitReached ? CoreCopy.chatgptLimit : CoreCopy.serviceConnected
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
    var signIn: String? {
        switch state {
        case .signedOut: CoreCopy.chatgptContinue
        case .connected(planUse: false): CoreCopy.chatgptAllowPlan
        case .signInAgain: CoreCopy.chatgptSignInAgain
        case .waitingForBrowser, .connected: nil
        }
    }
}

struct ChatGptRow: View {
    @Environment(Store.self) private var store
    @State private var open = false

    var body: some View {
        let status = store.chatgpt
        let managing = status?.state == .connected(planUse: true)
        SettingRow("ChatGPT", help: help(status)) {
            Button(managing ? CoreCopy.serviceManage : CoreCopy.serviceSetup) { open = true }
                .accessibilityLabel(managing ? "\(CoreCopy.serviceManage) ChatGPT" : CoreCopy.fixSlipsConnect)
        }
        .task { await store.readChatgpt() }
        .sheet(isPresented: $open) { ChatGptSheet() }
    }

    private func help(_ status: ChatGptStatus?) -> String {
        guard let status, status.state != .signedOut else { return CoreCopy.chatgptAbout }
        if status.state == .connected(planUse: true), !status.limitReached {
            return store.usage(of: .chatgpt)
        }
        return status.title
    }
}

struct ChatGptSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var model = ""
    @State private var working = false
    @State private var disconnecting = false
    @State private var message: String?
    @State var signInPage: URL?
    @State var managing = false
    /// Opened to let ChatGPT answer questions, which it then does as soon as it is connected.
    var answers = false

    private var status: ChatGptStatus? { store.chatgpt }
    private var saved: ProviderConfig? { store.settings.providers.first { $0.id == .chatgpt } }
    /// Before anybody signed in too, for what it says about the service.
    private var plan: ProviderConfig { saved ?? ProviderConfig(id: .chatgpt, name: "ChatGPT", kind: .chatGpt(model: "", key: SecretRef("provider.chatgpt"))) }
    private var savedModel: String? {
        if case let .chatGpt(model, _) = saved?.kind { model } else { nil }
    }
    private var changed: Bool { savedModel != nil && model != savedModel }
    private var waiting: Bool { status?.state == .waitingForBrowser }

    var body: some View {
        Group {
            if let status {
                if managing { settings(status) } else { page(status) }
            } else {
                SheetPage("ChatGPT") {
                    ProgressView().controlSize(.small)
                } buttons: {
                    Spacer()
                    Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                }
            }
        }
        .motion(status?.state)
        .motion(managing)
        .task { await store.readChatgpt() }
        .task(id: waiting) { await wait() }
        .onChange(of: savedModel, initial: true) { model = savedModel ?? "" }
        .onChange(of: answers && saved != nil && status?.state == .connected(planUse: true), initial: true) { _, ready in
            if ready && store.settings.helper.answers != .chatgpt { store.update { $0.helper.answers = .chatgpt } }
        }
        .confirmationDialog(serviceDisconnectQuestion(name: "ChatGPT"), isPresented: $disconnecting) {
            Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive) { Task { await disconnect() } }
        } message: { Text(CoreCopy.serviceDisconnectAbout) }
    }

    private func page(_ status: ChatGptStatus) -> some View {
        SheetPage("ChatGPT") {
            switch status.state {
            case .signedOut:
                if answers {
                    AnswersIntro(service: plan)
                    Text(CoreCopy.chatgptPlanLimits).muted()
                } else {
                    Text(CoreCopy.chatgptAbout).font(Type.label)
                    Card { SlipExample() }
                    Text("\(status.title) \(CoreCopy.chatgptPlanLimits)").muted().fixedSize(horizontal: false, vertical: true)
                }
                if let email = status.email { Text(email).muted() }
            case .waitingForBrowser:
                HStack(spacing: Space.gap) {
                    ProgressView().controlSize(.small)
                    stateText(status)
                }
            case .connected(planUse: true):
                if status.limitReached {
                    warning(status)
                } else {
                    ConnectedAccount(email: status.email)
                }
                if answers {
                    AnswersIntro(service: plan, connected: true)
                } else if let saved {
                    ServiceSlips(service: saved, paused: status.limitReached)
                }
            case .connected(planUse: false), .signInAgain:
                warning(status)
            }
            problem
        } buttons: {
            if waiting {
                if let signInPage {
                    Button(CoreCopy.browserAgain) { NSWorkspace.shared.open(signInPage) }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                }
                Spacer()
                Button("Cancel") { Task { await cancel() } }.keyboardShortcut(.cancelAction)
            } else {
                if status.knowsAccount {
                    Button(CoreCopy.serviceSettings) { managing = true }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                }
                Spacer()
                if let title = status.signIn {
                    Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                    Button(title) { signIn(another: false) }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(working)
                } else if status.limitReached, let url = URL(string: CoreCopy.chatgptUsagePage) {
                    Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
                    Button("\(CoreCopy.chatgptManageUsage) ↗") { NSWorkspace.shared.open(url) }
                        .buttonStyle(.main).keyboardShortcut(.defaultAction)
                } else {
                    Button("Done") { dismiss() }.buttonStyle(answers || store.settings.fixSlips == .chatgpt ? .main : .other)
                        .keyboardShortcut(.defaultAction)
                }
            }
        }.onExitCommand {
            if waiting { Task { await cancel() } } else { dismiss() }
        }
    }

    private func warning(_ status: ChatGptStatus) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.small) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(Onset.warning)
            stateText(status)
        }
    }

    private func stateText(_ status: ChatGptStatus) -> some View {
        VStack(alignment: .leading, spacing: Space.unit) {
            Text(status.title).font(Type.label)
            if let about = status.about { Text(about).muted().fixedSize(horizontal: false, vertical: true) }
        }
    }

    @ViewBuilder private var problem: some View {
        if let problem = message ?? status?.problem {
            Text(problem).foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func settings(_ status: ChatGptStatus) -> some View {
        SheetPage(CoreCopy.serviceSettings) {
            Card {
                SettingRow("ChatGPT", help: status.email) {
                    Button(CoreCopy.chatgptOtherAccount) { signIn(another: true) }.disabled(working || changed)
                }
                if saved != nil {
                    Rule()
                    ConnectionTest(idle: changed ? CoreCopy.serviceTestSaveFirst : CoreCopy.chatgptTestAbout,
                                   blocked: changed) { try await $0.testConnection(.chatgpt) }.id(model)
                }
            }
            if saved != nil {
                LineField(CoreCopy.serviceModel, text: $model).labeled(CoreCopy.serviceModel)
                if let url = URL(string: CoreCopy.chatgptUsagePage) {
                    Link("\(CoreCopy.chatgptManageUsage) ↗", destination: url).buttonStyle(.textLink)
                }
            }
            problem
        } buttons: {
            if status.state != .signedOut {
                Button(CoreCopy.serviceDisconnect + "…", systemImage: "minus.circle", role: .destructive) { disconnecting = true }
                    .buttonStyle(.quiet).padding(.leading, -Space.gap).disabled(working)
            }
            Spacer()
            if changed {
                Button("Cancel") { back() }.keyboardShortcut(.cancelAction)
                Button("Save") { save() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            } else {
                Button("Back") { back() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            }
        }.onExitCommand { back() }
    }

    private func back() {
        model = savedModel ?? ""
        message = nil
        managing = false
    }

    private func signIn(another: Bool) {
        working = true
        message = nil
        Task {
            defer { working = false }
            do {
                let page = try await store.engine.startChatgptSignIn(anotherAccount: another)
                managing = false
                await store.readChatgpt()
                signInPage = URL(string: page)
                if let signInPage { NSWorkspace.shared.open(signInPage) }
            } catch { message = error.userMessage }
        }
    }

    private func wait() async {
        while waiting {
            do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
            await store.readChatgpt()
        }
    }

    private func cancel() async {
        do { try await store.engine.cancelChatgptSignIn() } catch { message = error.userMessage }
        await store.readChatgpt()
    }

    private func disconnect() async {
        working = true
        defer { working = false }
        do {
            message = try await store.engine.disconnectChatgpt() ? nil : CoreCopy.chatgptNotRevoked
            managing = false
        } catch { message = error.userMessage }
        await store.readChatgpt()
    }

    private func save() {
        guard var config = saved, case let .chatGpt(_, key) = config.kind else { return }
        let name = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return message = CoreCopy.serviceNeedsModel }
        config.kind = .chatGpt(model: name, key: key)
        if store.perform({ try $0.updateProvider(config) }) { back() }
    }
}
