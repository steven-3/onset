import WebKit

#if os(iOS)
typealias HostView = UIView
#else
typealias HostView = NSView
#endif

/// The keyboard's microphone page, ready before anybody taps Dictate and for as long as it can be.
///
/// iOS makes a new keyboard for each text field that opens, mostly in the same process, and some
/// apps open and close one all the time. So the page outlives its keyboard and waits on the shelf for
/// the next one. All that costs this process is under 1 MB: the page itself lives in a process of
/// WebKit's, and what WebKit takes in here for the first page never comes back anyway.
final class KeptMicrophone {
    /// Where the page of a keyboard that is gone waits.
    final class Shelf {
        static let shared = Shelf()
        /// What went wrong since the last dictation, for `StartNote`.
        var warnings = 0
        /// The keyboard that came last. It has a page of its own, or takes the one from here.
        fileprivate weak var newest: KeptMicrophone?
        private var microphone: WebMicrophone?
        private var end: Task<Void, Never>?

        fileprivate func put(_ microphone: WebMicrophone, for time: Duration) {
            self.microphone = microphone
            end?.cancel()
            // Only counts while iOS lets this process run. While it is stopped, iOS ends the page's
            // process itself when it needs the memory.
            end = Task { [weak self] in
                try? await Task.sleep(for: time)
                if !Task.isCancelled { self?.clear() }
            }
        }

        fileprivate func take() -> WebMicrophone? {
            defer { clear() }
            return microphone
        }

        func clear() {
            end?.cancel()
            (end, microphone) = (nil, nil)
        }
    }

    private let hasFullAccess: () -> Bool
    private let shelf: Shelf
    private let staying: Duration
    private weak var host: HostView?
    private(set) var microphone: WebMicrophone?

    init(shelf: Shelf = .shared, staying: Duration = .seconds(300), hasFullAccess: @escaping () -> Bool) {
        (self.shelf, self.staying, self.hasFullAccess) = (shelf, staying, hasFullAccess)
    }

    /// Loads the page, or makes sure that the one from before still answers. The microphone stays closed.
    func prepare(in host: HostView) async {
        self.host = host
        shelf.newest = self
        try? await open().wake()
    }

    /// The microphone for a dictation. Its page may still be loading.
    func open() -> WebMicrophone {
        let microphone = microphone ?? shelf.take() ?? WebMicrophone()
        self.microphone = microphone
        microphone.hasFullAccess = hasFullAccess
        // WebKit records only for a page that is in a window.
        if let host, microphone.view.superview !== host {
            microphone.view.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
            #if os(iOS)
            host.insertSubview(microphone.view, at: 0)
            #else
            host.addSubview(microphone.view, positioned: .below, relativeTo: nil)
            #endif
        }
        return microphone
    }

    /// The keyboard is off the screen, and no dictation runs.
    func putAway() {
        guard let microphone else { return }
        self.microphone = nil
        microphone.view.removeFromSuperview()
        microphone.hasFullAccess = { false }
        // The next keyboard is there already, with a page.
        if let newest = shelf.newest, newest !== self, newest.microphone != nil { return }
        shelf.put(microphone, for: staying)
    }

    /// iOS is short of memory. A page on screen stays: letting go of it saves next to nothing here,
    /// and the next dictation would wait for a new one.
    func runLow() {
        shelf.warnings += 1
        shelf.clear()
    }
}
