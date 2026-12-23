import SwiftUI

extension View {
    /// The large title of a tab, in the row of the toolbar's buttons. By itself iOS puts it under that
    /// row, and a page with one button or none then opens with an empty band.
    func tabTitle(_ title: String) -> some View {
        navigationTitle(title).toolbarTitleDisplayMode(.inlineLarge)
    }
}
