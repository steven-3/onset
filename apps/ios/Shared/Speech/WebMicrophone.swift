import AVFoundation
import WebKit

/// The microphone inside the keyboard. iOS refuses a keyboard extension its own audio session, and
/// lets a web view record under the permission the app was given.
///
/// `view` has to be in the keyboard's window, one point large and never hidden. One of these lives
/// as long as the keyboard and serves every dictation.
final class WebMicrophone: NSObject, AudioSource {
    let view: WKWebView

    private final class Run {
        let id = UUID().uuidString
        let sound: AsyncThrowingStream<Samples, any Error>.Continuation
        var isOpen = false
        var isHeard = false
        /// Set when the recording ended by itself.
        var problem: ListeningProblem?
        var isInWindow = false
        var lastSound = ContinuousClock.now
        var lastBeat = ContinuousClock.now
        var watch: Task<Void, Never>?
        init(sound: AsyncThrowingStream<Samples, any Error>.Continuation) { self.sound = sound }
    }

    private let hasFullAccess: () -> Bool
    private let heartbeat: Duration
    private let openingBudget: Duration
    /// How long an open microphone may send nothing.
    private let silenceBudget: Duration = .seconds(1)

    private var run: Run?
    private var loading: Task<Void, any Error>?
    private var arrival: CheckedContinuation<Void, any Error>?

    init(
        hasFullAccess: @escaping () -> Bool = { true },
        heartbeat: Duration = .milliseconds(250), openingBudget: Duration = .seconds(3)
    ) {
        (self.hasFullAccess, self.heartbeat, self.openingBudget) = (hasFullAccess, heartbeat, openingBudget)
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.mediaTypesRequiringUserActionForPlayback = []
        #if os(iOS)
        configuration.allowsInlineMediaPlayback = true
        #endif
        view = WKWebView(frame: CGRect(x: 0, y: 0, width: 1, height: 1), configuration: configuration)
        super.init()
        configuration.userContentController.add(Inbox(owner: self), name: WebMicrophonePage.messages)
        view.navigationDelegate = self
        view.uiDelegate = self
        #if os(iOS)
        view.isUserInteractionEnabled = false
        view.accessibilityElementsHidden = true
        view.isOpaque = false
        view.backgroundColor = .clear
        #endif
    }

    /// Loads the page, so that opening the microphone is all that is left to do. The microphone
    /// stays closed. Call when the keyboard appears.
    func prepare() async throws {
        if loading == nil {
            loading = Task {
                try await withCheckedThrowingContinuation { arrival in
                    self.arrival = arrival
                    view.loadHTMLString(WebMicrophonePage.html(), baseURL: WebMicrophonePage.address)
                }
            }
        }
        try await loading?.value
    }

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        guard hasFullAccess() else { throw ListeningProblem.fullAccessNeeded }
        // Lockdown Mode takes the microphone away from every web view.
        guard !view.configuration.defaultWebpagePreferences.isLockdownModeEnabled else {
            throw ListeningProblem.needsApp
        }
        if run != nil { await stop() }

        let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        let run = Run(sound: sound)
        self.run = run
        run.isInWindow = view.window != nil
        // From the start: the page may take seconds to open the microphone, and wants to hear from
        // somebody all along.
        run.watch = Task { [weak self, heartbeat] in
            // Holds on to nobody while it sleeps: when the keyboard goes, the microphone goes.
            while !Task.isCancelled, self?.isAlive(run) == true { try? await Task.sleep(for: heartbeat) }
        }
        let answer = await DictationSession.within(openingBudget) { await self.open(run) } ?? "Timeout"
        guard self.run === run else { throw run.problem as (any Error)? ?? CancellationError() }
        guard answer.isEmpty else {
            self.run = nil
            run.watch?.cancel()
            // A page that was refused once can stay refused.
            reload()
            throw Self.problem(answer)
        }
        (run.isOpen, run.lastSound) = (true, .now)
        return stream
    }

    func stop() async {
        guard let run else { return }
        let closed: Void? = await DictationSession.within(.seconds(1)) {
            _ = try? await self.view.callAsyncJavaScript(
                "await closeMicrophone()", contentWorld: .page)
            await self.view.setMicrophoneCaptureState(.none)
        }
        guard self.run === run else { return }
        self.run = nil
        run.watch?.cancel()
        // A page that does not answer may still hold the microphone. Without a page nothing does.
        if closed == nil { reload() }
        run.sound.finish()
    }

    /// Whether `view` may record. Only our own page, only sound, and only while a dictation wants it.
    static func mayRecord(
        host: String, scheme: String, isMainFrame: Bool, type: WKMediaCaptureType, isWanted: Bool
    ) -> Bool {
        isWanted && isMainFrame && type == .microphone
            && scheme == "https" && host == WebMicrophonePage.host
    }

    static func problem(_ name: String) -> ListeningProblem {
        guard name == "NotAllowedError" else { return .needsApp }
        #if os(iOS)
        // The user said yes and WebKit says no: only the app can help.
        if AVAudioApplication.shared.recordPermission == .granted { return .needsApp }
        #endif
        return .microphoneDenied
    }

    private func open(_ run: Run) async -> String {
        do {
            try await prepare()
            guard self.run === run else { return "AbortError" }
            return try await view.callAsyncJavaScript(
                "return await openMicrophone(run)", arguments: ["run": run.id],
                contentWorld: .page) as? String ?? "Error"
        } catch {
            return "Error"
        }
    }

    /// Tells the page that somebody listens, and ends the recording when the page sends nothing any
    /// more or the keyboard has left the screen.
    private func isAlive(_ run: Run) -> Bool {
        guard self.run === run else { return false }
        let now = ContinuousClock.now
        // This process was held up, and what the page sent meanwhile is still on its way.
        if now - run.lastBeat > heartbeat * 2 { run.lastSound = now }
        run.lastBeat = now
        let isSilent = run.isOpen && now - run.lastSound > (run.isHeard ? silenceBudget : openingBudget)
        if isSilent || (run.isInWindow && view.window == nil) {
            fail(run, reloads: true)
            return false
        }
        view.evaluateJavaScript("beat()", completionHandler: nil)
        return true
    }

    private func fail(_ run: Run, reloads: Bool) {
        guard self.run === run else { return }
        self.run = nil
        run.watch?.cancel()
        if reloads { reload() }
        let problem = run.isHeard ? ListeningProblem.interrupted : .needsApp
        run.problem = problem
        run.sound.finish(throwing: problem)
    }

    /// A fresh page. The old one goes, and every microphone it held with it.
    private func reload() {
        arrive(throwing: ListeningProblem.needsApp)
        loading = nil
        Task { try? await prepare() }
    }

    private func arrive(throwing problem: (any Error)? = nil) {
        let arrival = arrival
        self.arrival = nil
        if let problem { arrival?.resume(throwing: problem) } else { arrival?.resume() }
    }

    fileprivate func receive(_ message: Any) {
        guard let message = message as? [String: Any], let run, message["run"] as? String == run.id else { return }
        if message["ended"] != nil { return fail(run, reloads: false) }
        guard let text = message["sound"] as? String, let bytes = Data(base64Encoded: text) else { return }
        (run.isHeard, run.lastSound) = (true, .now)
        run.sound.yield(bytes.withUnsafeBytes { raw in
            raw.bindMemory(to: Int16.self).map { Float(Int16(littleEndian: $0)) / 32_768 }
        })
    }
}

/// The web view keeps its message handler, and would keep the microphone with it.
private final class Inbox: NSObject, WKScriptMessageHandler {
    private weak var owner: WebMicrophone?
    init(owner: WebMicrophone) { self.owner = owner }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        owner?.receive(message.body)
    }
}

extension WebMicrophone: WKNavigationDelegate {
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        let isOurs = arrival != nil && action.targetFrame?.isMainFrame == true
            && action.request.url == WebMicrophonePage.address
        return isOurs ? .allow : .cancel
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation?) { arrive() }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation?, withError error: any Error) {
        loadFailed()
    }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation?, withError error: any Error
    ) {
        loadFailed()
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        if let run { fail(run, reloads: true) } else { loadFailed() }
    }

    /// The next dictation tries again.
    private func loadFailed() {
        arrive(throwing: ListeningProblem.needsApp)
        loading = nil
    }
}

extension WebMicrophone: WKUIDelegate {
    func webView(
        _ webView: WKWebView, decideMediaCapturePermissionsFor origin: WKSecurityOrigin,
        initiatedBy frame: WKFrameInfo, type: WKMediaCaptureType
    ) async -> WKPermissionDecision {
        Self.mayRecord(
            host: origin.host, scheme: origin.protocol, isMainFrame: frame.isMainFrame, type: type,
            isWanted: run != nil) ? .grant : .deny
    }

    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for action: WKNavigationAction, windowFeatures: WKWindowFeatures
    ) -> WKWebView? { nil }
}
