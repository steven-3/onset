import SwiftUI
import WidgetKit
@main struct OnsetWidgets: WidgetBundle { var body: some Widget { Placeholder() } }
struct Placeholder: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "placeholder", provider: Provider()) { _ in Text("Onset") }
    }
    struct Provider: TimelineProvider {
        struct Entry: TimelineEntry { let date = Date() }
        func placeholder(in context: Context) -> Entry { Entry() }
        func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) { completion(Entry()) }
        func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
            completion(Timeline(entries: [Entry()], policy: .never))
        }
    }
}
