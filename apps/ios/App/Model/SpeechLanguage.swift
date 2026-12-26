import Foundation
import Observation

/// The language Onset listens in, and Apple’s one-time download for it.
@Observable
final class SpeechLanguage {
    struct Service {
        var supported: () async -> [Locale]
        var isInstalled: (Locale) async -> Bool
        var install: (Locale, @escaping (Double) -> Void) async throws -> Void
        /// The phone's languages, in the user's order.
        var preferred: () -> [Locale] = { Locale.preferredLanguages.map(Locale.init(identifier:)) }
    }

    enum State: Equatable {
        case checking
        case ready
        case missing
        case downloading(Double)
        case failed
        /// Apple’s recognizer does not know the chosen language.
        case unsupported
    }

    private(set) var state = State.checking
    private(set) var languages: [Locale] = []

    @ObservationIgnored private let service: Service
    @ObservationIgnored private let settings: AppSettings
    @ObservationIgnored private var download: Task<Void, Never>?

    init(_ service: Service, settings: AppSettings) {
        (self.service, self.settings) = (service, settings)
    }

    var chosen: Locale { settings.language }

    /// “English”, or “English (United Kingdom)” where the region tells two apart.
    static func name(_ locale: Locale, withRegion: Bool = true) -> String {
        let code = withRegion ? locale.identifier : locale.language.languageCode?.identifier ?? locale.identifier
        let name = Locale.current.localizedString(forIdentifier: code) ?? code
        return name.prefix(1).localizedUppercase + name.dropFirst()
    }

    func check() async {
        if case .downloading = state { return }
        languages = await service.supported().sorted {
            Self.name($0).localizedStandardCompare(Self.name($1)) == .orderedAscending
        }
        let wanted = settings.hasLanguage ? [settings.language] : service.preferred()
        guard let match = wanted.lazy.compactMap({ Self.match($0, in: self.languages) }).first else {
            state = .unsupported
            return
        }
        // The recognizer gets a language it knows by name: “German (Germany)” for a phone that
        // says “German (Luxembourg)”.
        if match.identifier(.bcp47) != settings.language.identifier(.bcp47) { settings.language = match }
        let isInstalled = await service.isInstalled(match)
        if case .downloading = state { return }
        state = isInstalled ? .ready : .missing
    }

    func choose(_ locale: Locale) async {
        download?.cancel()
        download = nil
        settings.language = locale
        state = .checking
        await check()
    }

    func startDownload() {
        if case .downloading = state { return }
        let locale = settings.language
        state = .downloading(0)
        download = Task {
            do {
                try await service.install(locale) { [self] done in
                    guard settings.language == locale, case .downloading = state else { return }
                    state = .downloading(min(1, max(0, done)))
                }
                if !Task.isCancelled { state = .ready }
            } catch {
                if !Task.isCancelled { state = .failed }
            }
        }
    }

    /// The same language and region, else the language as the user’s script writes it, else the language.
    static func match(_ wanted: Locale, in supported: [Locale]) -> Locale? {
        let (code, region) = (wanted.language.languageCode, wanted.region)
        let sameLanguage = supported.filter { $0.language.languageCode == code }
        return sameLanguage.first { $0.region == region && $0.language.script == wanted.language.script }
            ?? sameLanguage.first { $0.region == region }
            ?? sameLanguage.first { $0.region == wanted.language.maximalRegion }
            ?? sameLanguage.first
    }
}

private extension Locale.Language {
    /// Where the language is mostly spoken: the United States for plain English.
    var maximalRegion: Locale.Region? {
        languageCode.flatMap { Locale.Language(identifier: Locale.Language(identifier: $0.identifier).maximalIdentifier).region }
    }
}
