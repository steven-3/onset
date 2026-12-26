import AVFoundation
import WebKit

/// The microphone inside the keyboard. iOS refuses a keyboard extension its own audio session, and
/// lets a web view record under the permission the app was given.
///
/// `view` has to be in the keyboard's window, one point large and never hidden. One of these serves
/// every dictation of a keyboard, and of the next one in the same process (`KeptMicrophone`).
final class WebMicrophone: NSObject, AudioSource {
    let view: WKWebView

    /// How the last start went. The times count from the call of `start`.
    struct Opening: Equatable {
        /// What a start found: the page, a page on its way, or none.
        enum Page: String, Codable, Sendable { case ready, loading, missing }
        var page = Page.ready
        var pageReady: Duration?
        /// iOS gave the microphone.
        var microphone: Duration?
        /// What carries the sound out of the page was ready.
        var outlet: Duration?
        /// The iPhone’s own, not one of a headset.
        var isOwn: Bool?
    }
    private(set) var opening = Opening()
    /// How long the last dictation took to give the phone's sound back after its end.
    private(set) var closing: Duration?
    /// How often iOS ended the page since somebody last set this to 0.
    var endings = 0
    /// Ask for the iPhone's own microphone, even when iOS would take the one of a headset.
    var prefersOwn = true
    /// The name the page has for that one. Pages may ask for it only after they had a microphone, and
    /// it stays the same for every page that shares `store`.
    private static var own: String?
    private static let store = WKWebsiteDataStore.nonPersistent()

    private final class Run {
        let id = UUID().uuidString
        let sound: AsyncThrowingStream<Samples, any Error>.Continuation
        let (answers, answer) = AsyncStream<Answer>.makeStream()
        let began = ContinuousClock.now
        /// How many pages were asked for the microphone.
        var tries = 0
        var isOpen = false
        var isHeard = false
        /// Set when the recording ended by itself.
        var problem: ListeningProblem?
        var isInWindow = false
        var lastSound = ContinuousClock.now
        var lastBeat = ContinuousClock.now
        var watch: Task<Void, Never>?
        var closing: Task<Void, Never>?
        init(sound: AsyncThrowingStream<Samples, any Error>.Continuation) { self.sound = sound }
    }

    /// What the page says when it was asked for the microphone.
    private struct Answer {
        /// Empty when it is open.
        var problem = ""
        var microphone: Duration?
        var outlet: Duration?
        var isOwn: Bool?
    }

    var hasFullAccess: () -> Bool
    private let heartbeat: Duration
    private let openingBudget: Duration
    /// How long an open microphone may send nothing.
    private let silenceBudget: Duration = .seconds(1)

    private var run: Run?
    private var loading: Task<Void, any Error>?
    private var arrival: CheckedContinuation<Void, any Error>?
    /// The page is loaded, as far as anybody knows.
    private(set) var isReady = false
    private var reviving: Task<Void, Never>?
    private var readySince: ContinuousClock.Instant?
    /// The waits before a page that iOS ended is loaded again, one for each that did not live long.
    private let rests: [Duration]
    private var shortLives = 0

    init(
        hasFullAccess: @escaping () -> Bool = { true },
        heartbeat: Duration = .milliseconds(250), openingBudget: Duration = .seconds(3),
        rests: [Duration] = [.zero, .milliseconds(500), .seconds(2), .seconds(8)]
    ) {
        (self.hasFullAccess, self.heartbeat, self.openingBudget) = (hasFullAccess, heartbeat, openingBudget)
        self.rests = rests
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = Self.store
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
                    // Whoever waits for a page that was given up before it began to load.
                    self.arrive(throwing: ListeningProblem.needsApp)
                    self.arrival = arrival
                    view.loadHTMLString(WebMicrophonePage.html(), baseURL: WebMicrophonePage.address)
                }
            }
        }
        try await loading?.value
    }

    /// The keyboard is back on screen. Like `prepare`, and a page that no longer answers is replaced:
    /// iOS may have had it and the keyboard stopped for hours.
    func wake() async throws {
        shortLives = 0
        if isReady, run == nil {
            let page = loading
            let isAwake = await DictationSession.within(.seconds(1)) { [view] in
                (try? await view.evaluateJavaScript("1")) != nil
            } ?? false
            if !isAwake, run == nil, loading == page { forgetPage() }
        }
        try await prepare()
    }

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        guard hasFullAccess() else { throw ListeningProblem.fullAccessNeeded }
        // Lockdown Mode takes the microphone away from every web view.
        guard !view.configuration.defaultWebpagePreferences.isLockdownModeEnabled else {
            throw ListeningProblem.needsApp
        }
        if run != nil { await stop() }
        opening = Opening(page: isReady ? .ready : loading != nil ? .loading : .missing)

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
        ask(run)
        let answer = await DictationSession.within(openingBudget) {
            for await answer in run.answers { return answer }
            return Answer(problem: "AbortError")
        } ?? Answer(problem: "Timeout")
        guard self.run === run else { throw run.problem as (any Error)? ?? CancellationError() }
        (opening.microphone, opening.outlet, opening.isOwn) = (answer.microphone, answer.outlet, answer.isOwn)
        guard answer.problem.isEmpty else {
            self.run = nil
            run.watch?.cancel()
            if answer.problem == "Timeout", isReady { replaceOnceClosed(run) } else { reload() }
            throw Self.problem(answer.problem)
        }
        (run.isOpen, run.lastSound) = (true, .now)
        return stream
    }

    func stop() async {
        guard let run else { return }
        let isClosed = await close(run)
        guard self.run === run else { return }
        self.run = nil
        run.watch?.cancel()
        // A page that does not answer may still hold the microphone. Without a page nothing does.
        if !isClosed { reload() }
        run.sound.finish()
    }

    /// Whether the page closed the microphone and gave the phone's sound back. It is asked before
    /// anything else happens to the page: one that is loaded anew or removed instead can leave the app
    /// underneath without sound.
    private func close(_ run: Run) async -> Bool {
        // Holds on to the page until it is done, also when the keyboard is gone by then.
        let closing = run.closing ?? Task {
            let began = ContinuousClock.now
            _ = try? await view.callAsyncJavaScript("await closeMicrophone()", contentWorld: .page)
            await view.setMicrophoneCaptureState(.none)
            self.closing = .now - began
        }
        run.closing = closing
        // iOS may take seconds to open a microphone nobody wants any more. The page closes it then.
        guard run.isOpen else { return true }
        return await DictationSession.within(.seconds(1)) { await closing.value } != nil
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

    /// Asks the page for the microphone. When iOS ends that page meanwhile, a new one is asked, and
    /// what the first one says no longer counts.
    private func ask(_ run: Run) {
        run.tries += 1
        let mine = run.tries
        Task {
            let answer = await self.answer(for: run)
            if run.tries == mine { run.answer.yield(answer) }
        }
    }

    private func answer(for run: Run) async -> Answer {
        do {
            try await prepare()
            // Stop came while the page was loading. Asking now would open a microphone nobody closes.
            guard self.run === run, run.closing == nil else { return Answer(problem: "AbortError") }
            let asked = ContinuousClock.now - run.began
            opening.pageReady = asked
            let said = try await view.callAsyncJavaScript(
                "return await openMicrophone(run, own)",
                arguments: ["run": run.id, "own": prefersOwn ? Self.own ?? "" : ""],
                contentWorld: .page) as? [String: Any] ?? [:]
            func time(_ key: String) -> Duration? { (said[key] as? Double).map { asked + .milliseconds($0) } }
            return Answer(
                problem: said["problem"] as? String ?? "Error", microphone: time("microphone"),
                outlet: time("outlet"), isOwn: said["isOwn"] as? Bool)
        } catch {
            return Answer(problem: "Error")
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
            Task {
                let isClosed = await close(run)
                fail(run, reloads: isSilent || !isClosed)
            }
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
        run.answer.finish()
        run.sound.finish(throwing: problem)
    }

    /// A fresh page. The old one goes, and every microphone it held with it.
    private func reload() {
        forgetPage()
        Task { try? await prepare() }
    }

    /// A page that was refused once can stay refused. This one may still get the microphone, so it
    /// closes that first. The next dictation may need the page before then, and keeps it.
    private func replaceOnceClosed(_ run: Run) {
        let page = loading
        Task {
            _ = await close(run)
            _ = await DictationSession.within(.seconds(5)) { await run.closing?.value }
            if self.run == nil, loading == page { reload() }
        }
    }

    private func forgetPage() {
        arrive(throwing: ListeningProblem.needsApp)
        loading = nil
        isReady = false
    }

    /// iOS ends the page of a keyboard beside a heavy app before anything else. A new one is loaded at
    /// once, or the next dictation would wait for it. One that keeps ending gets longer and longer
    /// rests, and then none is loaded before the next tap or the next keyboard asks: each costs memory
    /// the phone does not have. Off screen there is none either.
    private func revive() {
        if let readySince, .now - readySince > .seconds(60) { shortLives = 0 }
        readySince = nil
        guard view.window != nil, shortLives < rests.count else { return }
        let rest = rests[shortLives]
        shortLives += 1
        reviving?.cancel()
        reviving = Task { [weak self] in
            try? await Task.sleep(for: rest)
            guard !Task.isCancelled else { return }
            try? await self?.prepare()
        }
    }

    private func arrive(throwing problem: (any Error)? = nil) {
        let arrival = arrival
        self.arrival = nil
        if arrival != nil, problem == nil { (isReady, readySince) = (true, .now) }
        if let problem { arrival?.resume(throwing: problem) } else { arrival?.resume() }
    }

    fileprivate func receive(_ message: Any) {
        guard let message = message as? [String: Any] else { return }
        if let own = message["own"] as? String { return Self.own = own }
        guard let run, message["run"] as? String == run.id else { return }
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
        forgetPage()
    }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation?, withError error: any Error
    ) {
        forgetPage()
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        endings += 1
        guard let run else {
            forgetPage()
            return revive()
        }
        // Nothing is lost yet, and the user should not have to tap again.
        guard !run.isOpen, run.tries < 2 else { return fail(run, reloads: true) }
        forgetPage()
        ask(run)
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
