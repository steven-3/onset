import SwiftUI

/// What text is for, on the text styles of iOS, so that all of it follows Dynamic Type. A label in a
/// list and a navigation title need no role: the system sets them.
extension Font {
    /// The title of a page without a navigation bar.
    static let pageTitle = Font.largeTitle.bold()
    /// Words while they are being said, alone on the screen.
    static let liveWords = Font.title.weight(.medium)
    /// Words the user said, in a list or a card.
    static let words = Font.body
    /// The name of a thing in a list, over a quieter line.
    static let name = Font.body.weight(.medium)
    static let button = Font.subheadline.weight(.medium)
    /// Help, time, app and mode, in `muted`.
    static let help = Font.footnote
}
