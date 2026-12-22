import Foundation
import Testing
@testable import Onset

@MainActor
struct OutsideLinkTests {
    @Test(arguments: [OutsideLink.listen(mode: "casual"), .listen(mode: nil), .listen(mode: "my mode & more"), .show, .copy])
    func anAddressLeadsWhereItSays(_ link: OutsideLink) { #expect(OutsideLink(link.url) == link) }

    @Test func theKeyboardsAddressIsTheOneInTheSpec() {
        #expect(OutsideLink(URL(string: "onset://listen")!) == .listen(mode: nil))
        #expect(OutsideLink(URL(string: "onset://listen?mode=")!) == .listen(mode: nil))
    }

    @Test(arguments: ["https://listen", "onset://", "onset://delete", "onset:listen"])
    func otherAddressesAreLeftAlone(_ address: String) { #expect(OutsideLink(URL(string: address)!) == nil) }

    @Test func theControlKnowsWhetherTheAppListens() async {
        let world = LinkWorld()
        #expect(!world.folder.appIsListening)
        let app = world.launchApp()
        app.start(.app, mode: "casual")
        await world.says("hello", in: app)
        #expect(world.folder.appIsListening)
        await app.finish()
        #expect(!world.folder.appIsListening)
    }
}
