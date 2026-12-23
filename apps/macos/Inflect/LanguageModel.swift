import SwiftUI

/// One quiet line where the user is anyway: what the language model is for, its download, and a way
/// to send the line away for good. `compact` stacks it for the menu.
struct LanguageModelOffer: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: Space.small) {
            if compact {
                words
                HStack { download; Spacer(); dismiss }
            } else {
                HStack(spacing: Space.inset) {
                    Image(systemName: "sparkles").muted().accessibilityHidden(true)
                    words
                    download
                    dismiss
                }
            }
            ModelDownloadStatus(model: model, bottom: Space.unit)
        }
        .padding(.horizontal, Space.gap).padding(.vertical, compact ? Space.inset : Space.small)
        .card()
    }

    private var words: some View {
        Text(CoreCopy.languageModelOffer).font(Type.body).foregroundStyle(Onset.secondary)
            .fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
    }
    private var download: some View { LanguageModelDownload(model: model, height: LayoutSize.target) }
    @ViewBuilder private var dismiss: some View {
        if !store.isDownloading(model.id) {
            Button("Don’t show this again", systemImage: "xmark") { store.dismissLanguageModelOffer() }
                .labelStyle(.iconOnly).buttonStyle(QuietButton()).muted().help("Don’t show this again")
        }
    }
}

/// The download as the one main action on the page. Cancel, while it runs, is not one.
private struct LanguageModelDownload: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    var height = LayoutSize.control

    var body: some View {
        ModelDownloadButton(model: model, title: "Download \(model.size)")
            .buttonStyle(ActionButton(primary: !store.isDownloading(model.id), height: height)).fixedSize()
    }
}

/// What happens without the language model, and its download.
struct LanguageModelMissing: View {
    @Environment(Store.self) private var store

    var body: some View {
        Text(CoreCopy.languageModelWithout).muted().lineSpacing(Space.bar).fixedSize(horizontal: false, vertical: true)
        if let model = store.missingLanguageModel {
            LanguageModelDownload(model: model)
            ModelDownloadStatus(model: model, bottom: 0)
        }
    }
}
