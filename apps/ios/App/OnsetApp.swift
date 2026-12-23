import SwiftUI

@main
struct OnsetApp: App {
    @State private var model: AppModel
    @State private var routes: OutsideRoutes?

    init() {
        #if DEBUG
        SpeechScript.share()
        if let stage = Stage.fromLaunch {
            _model = State(initialValue: stage.model())
            return
        }
        #endif
        // Before any window: iOS may start the app only to run an intent.
        let live = Live()
        _model = State(initialValue: live.model)
        _routes = State(initialValue: live.routes)
    }

    var body: some Scene {
        WindowGroup {
            if let routes {
                RootView().environment(model)
                    .outside(routes, open: model.open, showDictation: model.showDictation)
            } else {
                RootView().environment(model)
            }
        }
    }
}
