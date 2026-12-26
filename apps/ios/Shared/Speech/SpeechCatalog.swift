import Foundation
import Speech

/// One of Apple's two recognizers, for one language.
nonisolated struct SpeechModel: Equatable, Sendable {
    enum Kind: Sendable {
        /// `SpeechTranscriber`: better text, newer iPhones, fewer languages.
        case transcriber
        /// `DictationTranscriber`: the recognizer behind the system keyboard's microphone.
        case dictation
    }

    var kind: Kind
    var locale: Locale
}

extension SpeechModel {
    /// Downloads it from Apple. Reports the share that is done, and returns when it is on the device.
    func install(progress: @escaping (Double) -> Void) async throws {
        // iOS keeps a language for an app that reserved it, and an app may hold only a few.
        let held = await AssetInventory.reservedLocales
        if held.count >= AssetInventory.maximumReservedLocales,
           let other = held.first(where: { SpeechCatalog.tag($0) != SpeechCatalog.tag(locale) }) {
            await AssetInventory.release(reservedLocale: other)
        }
        guard let request = try await AssetInventory.assetInstallationRequest(
            supporting: [SpeechListener(self).module]) else { return }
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

/// The languages this device can recognize, and those it already has.
nonisolated struct SpeechCatalog: Equatable, Sendable {
    struct Languages: Equatable, Sendable {
        var supported: [Locale] = []
        var installed: [Locale] = []
    }

    var transcriber = Languages()
    var dictation = Languages()

    static func current() async -> SpeechCatalog {
        async let transcriber = SpeechTranscriber.isAvailable
            ? Languages(supported: SpeechTranscriber.supportedLocales,
                        installed: SpeechTranscriber.installedLocales)
            : Languages()
        async let dictation = Languages(
            supported: DictationTranscriber.supportedLocales,
            installed: DictationTranscriber.installedLocales)
        return await SpeechCatalog(transcriber: transcriber, dictation: dictation)
    }

    /// What to listen with. A recognizer that is on the device goes before a better one that would
    /// have to be downloaded first.
    func model(for language: Locale) -> (model: SpeechModel, isInstalled: Bool)? {
        let ways: [([Locale], SpeechModel.Kind, Bool)] = [
            (transcriber.installed, .transcriber, true),
            (dictation.installed, .dictation, true),
            (transcriber.supported, .transcriber, false),
            (dictation.supported, .dictation, false),
        ]
        guard let wanted = Self.match(language, in: transcriber.supported)
            ?? Self.match(language, in: dictation.supported) else { return nil }
        for (locales, kind, isInstalled) in ways {
            if let locale = locales.first(where: { Self.tag($0) == Self.tag(wanted) }) {
                return (SpeechModel(kind: kind, locale: locale), isInstalled)
            }
        }
        return nil
    }

    /// Every language either recognizer knows, once.
    var languages: [Locale] {
        var seen = Set<String>()
        return (transcriber.supported + dictation.supported).filter { seen.insert(Self.tag($0)).inserted }
    }

    /// The same language in the same region, or else in the region it is most at home in. Apple's
    /// own `supportedLocale(equivalentTo:)` answers with a different region from call to call.
    static func match(_ wanted: Locale, in locales: [Locale]) -> Locale? {
        let same = locales.filter { written($0) == written(wanted) }
        let home = Locale.Language(identifier: written(wanted)).maximalIdentifier
        return same.first { $0.language.region == wanted.language.region }
            ?? same.first { $0.language.maximalIdentifier == home }
            ?? same.min { tag($0) < tag($1) }
    }

    static func tag(_ locale: Locale) -> String { locale.identifier(.bcp47) }

    /// Language and script, such as `zh-Hant`, without the region.
    private static func written(_ locale: Locale) -> String {
        let full = Locale.Language(identifier: locale.language.maximalIdentifier)
        return [full.languageCode?.identifier, full.script?.identifier]
            .compactMap(\.self).joined(separator: "-")
    }
}
