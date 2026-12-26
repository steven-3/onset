import ActivityKit
import SwiftUI
import WidgetKit

/// A dictation that began outside the app, in the Island and on the Lock Screen.
struct DictationLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: DictationActivity.self) { context in
            LockScreenGlance(glance: context.state, said: context.attributes.said, isStale: context.isStale)
                .widgetURL(link(context.state, isStale: context.isStale))
        } dynamicIsland: { context in
            let glance = context.state
            let said = context.attributes.said
            let isStale = context.isStale
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    GlanceTitle(glance: glance, said: said, isStale: isStale)
                        .padding(.leading, Tokens.Space.small)
                        // While it runs there are words and buttons below, and no height to spare.
                        .dynamicIsland(verticalPlacement: glance.isOver || isStale ? .belowIfTooWide : .default)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    GlanceClock(glance: glance, isStale: isStale).padding(.trailing, Tokens.Space.small)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    GlanceDetail(glance: glance, isStale: isStale)
                }
            } compactLeading: {
                GlanceMark(glance: glance, size: Tokens.Size.glanceMark).padding(.leading, Tokens.Space.optical)
            } compactTrailing: {
                GlanceStatus(glance: glance, said: said, isStale: isStale)
            } minimal: {
                GlanceMark(glance: glance, size: Tokens.Size.glanceMark)
            }
            .keylineTint(Palette.barEdge)
            .widgetURL(link(glance, isStale: isStale))
        }
    }

    private func link(_ glance: Glance, isStale: Bool) -> URL {
        (glance.stage == .copyFailed ? OutsideLink.copy : .show).url
    }
}
