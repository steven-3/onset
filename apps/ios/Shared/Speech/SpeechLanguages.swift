import Foundation
import Observation
import Speech

/// The languages Onset can listen in, and the download of the one the user wants. The app shows
/// it in setup and settings.
@Observable
final class SpeechLanguages {
    enum State: Equatable, Sendable {
        case available
        /// From 0 to 1.
        case downloading(Double)
        case installed
        case failed(ListeningProblem)
    }

    struct Language: Identifiable, Equatable, Sendable {
        let locale: Locale
        var state: State
        var id: String { SpeechCatalog.tag(locale) }
        /// In the user's own language, such as "German (Germany)".
        var name: String { Locale.current.localizedString(forIdentifier: locale.identifier) ?? id }
    }

    /// Sorted by name. Empty until the first `refresh`, and on a device without speech recognition.
    private(set) var all: [Language] = []

    @ObservationIgnored private let assets: any SpeechAssets

    init(assets: any SpeechAssets = AppleSpeechAssets()) { self.assets = assets }

    /// The language that listens for `locale`, or nothing when Apple has none for it.
    func language(for locale: Locale) -> Language? {
        SpeechCatalog.match(locale, in: all.map(\.locale)).flatMap { match in
            all.first { $0.locale == match }
        }
    }

    func refresh() async {
        let catalog = await assets.catalog()
        let known = Dictionary(all.map { ($0.id, $0.state) }) { first, _ in first }
        all = catalog.languages.map { locale in
            var state = catalog.model(for: locale)?.isInstalled == true ? State.installed : .available
            if state == .available, let before = known[SpeechCatalog.tag(locale)], before != .installed {
                state = before
            }
            return Language(locale: locale, state: state)
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Downloads what `locale` needs. Returns when the language is ready or the download failed.
    func download(_ locale: Locale) async {
        guard let language = language(for: locale), !language.isBusy else { return }
        set(language.id, .downloading(0))
        do {
            guard let found = await assets.catalog().model(for: language.locale) else {
                throw ListeningProblem.languageUnavailable
            }
            try await assets.install(found.model) { share in
                self.set(language.id, .downloading(share))
            }
            set(language.id, .installed)
        } catch {
            set(language.id, .failed(error as? ListeningProblem ?? .failed(error.localizedDescription)))
        }
    }

    private func set(_ id: String, _ state: State) {
        guard let index = all.firstIndex(where: { $0.id == id }), all[index].state != state else { return }
        all[index].state = state
    }
}

extension SpeechLanguages.Language {
    var isBusy: Bool { if case .downloading = state { true } else { false } }
}

/// Where the languages come from. Apple's in the app, made up in the tests.
protocol SpeechAssets {
    func catalog() async -> SpeechCatalog
    /// Reports the share that is done, and returns when the language is on the device.
    func install(_ model: SpeechModel, progress: @escaping (Double) -> Void) async throws
}

struct AppleSpeechAssets: SpeechAssets {
    func catalog() async -> SpeechCatalog { await .current() }

    func install(_ model: SpeechModel, progress: @escaping (Double) -> Void) async throws {
        // iOS keeps a language for an app that reserved it, and an app may hold only a few.
        let held = await AssetInventory.reservedLocales
        if held.count >= AssetInventory.maximumReservedLocales,
           let other = held.first(where: { SpeechCatalog.tag($0) != SpeechCatalog.tag(model.locale) }) {
            await AssetInventory.release(reservedLocale: other)
        }
        guard let request = try await AssetInventory.assetInstallationRequest(
            supporting: [SpeechListener(model).module]) else { return }
        let ticker = Task {
            while !Task.isCancelled {
                progress(request.progress.fractionCompleted)
                try? await Task.sleep(for: .milliseconds(200))
            }
        }
        defer { ticker.cancel() }
        try await request.downloadAndInstall()
    }
}
