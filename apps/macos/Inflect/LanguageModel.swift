import InflectCore
import SwiftUI

extension ModelSpec {
    /// When to pick it, in a few words. Nothing when it is best at nothing.
    var bestFor: String? { modelBestFor(id: id.value) }
    var rewritingGuide: String? {
        kind == .llm ? rewritingModelAbout(id: id.value, size: size) : nil
    }
}

/// One quiet line where the user is anyway: what the language model is for, its download, and a way
/// to send the line away for good. `compact` stacks it for the menu.
struct LanguageModelOffer: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    var compact = false

    var body: some View {
        if compact {
            VStack(alignment: .leading, spacing: Space.small) {
                Text(CoreCopy.languageModelOffer).font(Type.body).foregroundStyle(Onset.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                HStack {
                    download
                    Spacer()
                    if let dismiss {
                        Button(dismiss.name, systemImage: "xmark", action: dismiss.act).buttonStyle(.icon).help(dismiss.name).rowEnd()
                    }
                }
                ModelDownloadStatus(model: model)
            }.padding(Space.gap).card()
        } else {
            Notice("arrow.down.circle", CoreCopy.languageModelOffer, dismiss: dismiss) { download } more: {
                ModelDownloadStatus(model: model)
            }
        }
    }

    private var download: some View { ModelDownloadButton(model: model, title: "Download \(model.size)").fixedSize() }
    private var dismiss: (name: String, act: () -> Void)? {
        store.isDownloading(model.id) ? nil : ("Don’t show this again", { store.dismissLanguageModelOffer() })
    }
}

/// What happens without the language model, and its download.
struct LanguageModelMissing: View {
    @Environment(Store.self) private var store

    var body: some View {
        Text(CoreCopy.languageModelWithout).muted().fixedSize(horizontal: false, vertical: true)
        if let model = store.missingLanguageModel {
            ModelDownloadButton(model: model, title: "Download \(model.size)").fixedSize()
            ModelDownloadStatus(model: model)
        }
    }
}
