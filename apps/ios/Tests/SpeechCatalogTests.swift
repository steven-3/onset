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
