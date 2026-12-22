import SwiftUI

@main
struct OnsetApp: App {
    @State private var model: AppModel = {
        #if DEBUG
        if let stage = Stage.fromLaunch { return stage.model() }
        #endif
        return .live()
    }()

    var body: some Scene {
        WindowGroup {
            RootView().environment(model)
        }
    }
}
