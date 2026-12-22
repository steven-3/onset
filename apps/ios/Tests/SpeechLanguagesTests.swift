import Foundation
import Testing
@testable import Onset

private func locales(_ tags: String...) -> [Locale] { tags.map(Locale.init(identifier:)) }

struct SpeechCatalogTests {
    @Test(arguments: [
        ("en-GB", "en-GB"), ("en_US@rg=dezzzz", "en-US"), ("en", "en-US"), ("en-DE", "en-US"),
        ("de-LU", "de-DE"), ("pt", "pt-BR"), ("zh-Hant-HK", "zh-HK"), ("zh-Hant", "zh-TW"),
        ("zh-Hans-SG", "zh-CN"), ("fr-SN", "fr-FR"),
    ])
    func aLanguageIsHeardInItsOwnRegionOrItsHome(_ wanted: String, _ expected: String) {
        let known = locales(
            "en-AU", "en-GB", "en-US", "de-AT", "de-DE", "pt-PT", "pt-BR", "zh-CN", "zh-HK", "zh-TW",
            "fr-CA", "fr-FR")
        let match = SpeechCatalog.match(Locale(identifier: wanted), in: known)
        #expect(match.map(SpeechCatalog.tag) == expected)
    }

    @Test func whatIsOnTheDeviceGoesBeforeABetterDownload() {
        let catalog = SpeechCatalog(
            transcriber: .init(supported: locales("en-US", "de-DE", "fr-FR"), installed: locales("en-US")),
            dictation: .init(supported: locales("en-US", "de-DE", "nl-NL"), installed: locales("en-US", "de-DE")))
        func answer(_ tag: String) -> String? {
            catalog.model(for: Locale(identifier: tag)).map {
                "\($0.model.kind) \(SpeechCatalog.tag($0.model.locale)) \($0.isInstalled)"
            }
        }
        #expect(answer("en-US") == "transcriber en-US true")
        #expect(answer("de-DE") == "dictation de-DE true")
        #expect(answer("fr-FR") == "transcriber fr-FR false")
        #expect(answer("nl-NL") == "dictation nl-NL false")
        #expect(answer("tlh") == nil)
        #expect(catalog.languages.count == 4)
    }
}

private final class FakeAssets: SpeechAssets {
    var now = SpeechCatalog(
        transcriber: .init(supported: locales("en-US", "de-DE"), installed: locales("en-US")),
        dictation: .init(supported: locales("nl-NL"), installed: []))
    var problem: (any Error)?
    var installs = 0
    var seen: [SpeechLanguages.State?] = []
    var look: () -> SpeechLanguages.State? = { nil }

    func catalog() async -> SpeechCatalog { now }
    func install(_ model: SpeechModel, progress: @escaping (Double) -> Void) async throws {
        installs += 1
        for share in [0.25, 0.5] {
            progress(share)
            seen.append(look())
            try await Task.sleep(for: .milliseconds(10))
        }
        if let problem { throw problem }
        now.transcriber.installed.append(model.locale)
    }
}

@MainActor
struct SpeechLanguagesTests {
    private let assets = FakeAssets()
    private let german = Locale(identifier: "de-DE")

    private func languages() async -> SpeechLanguages {
        let languages = SpeechLanguages(assets: assets)
        await languages.refresh()
        assets.look = { [german] in languages.language(for: german)?.state }
        return languages
    }

    @Test func saysWhatIsThereAndDownloadsTheRest() async {
        let languages = await languages()
        #expect(languages.all.map(\.id).sorted() == ["de-DE", "en-US", "nl-NL"])
        #expect(languages.language(for: Locale(identifier: "en"))?.state == .installed)
        #expect(languages.language(for: german)?.state == .available)
        #expect(languages.language(for: Locale(identifier: "tlh")) == nil)
        await languages.download(german)
        #expect(assets.seen == [.downloading(0.25), .downloading(0.5)])
        #expect(languages.language(for: german)?.state == .installed)
        await languages.refresh()
        #expect(languages.language(for: german)?.state == .installed)
    }

    @Test func aFailedDownloadSaysWhyAndCanBeTriedAgain() async {
        let languages = await languages()
        assets.problem = ListeningProblem.failed("offline")
        await languages.download(german)
        #expect(languages.language(for: german)?.state == .failed(.failed("offline")))
        assets.problem = nil
        await languages.download(german)
        #expect(languages.language(for: german)?.state == .installed)
    }

    @Test func askingTwiceDownloadsOnceAndLookingAgainKeepsTheProgress() async {
        let languages = await languages()
        async let first: Void = languages.download(german)
        async let second: Void = languages.download(german)
        try? await Task.sleep(for: .milliseconds(5))
        await languages.refresh()
        #expect(languages.language(for: german)?.isBusy == true)
        _ = await (first, second)
        #expect(assets.installs == 1)
    }
}
