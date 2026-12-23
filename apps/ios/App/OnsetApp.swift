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
            Group {
                #if DEBUG
                if Stage.fromLaunch == .bar { BarGallery() } else { root }
                #else
                root
                #endif
            }
            // Blue is for switches and progress, which ask for it themselves.
            .tint(Palette.text)
        }
    }

    @ViewBuilder private var root: some View {
        if let routes {
            RootView().environment(model)
                .outside(routes, open: model.open, showDictation: model.showDictation)
        } else {
            RootView().environment(model)
        }
    }
}
