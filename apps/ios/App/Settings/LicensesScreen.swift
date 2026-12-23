import SwiftUI

/// Onset’s own license, and the notices of what it is built with.
struct LicensesScreen: View {
    @State private var parts: [NoticePart] = []

    var body: some View {
        CardList {
            ForEach(parts) { part in
                Section {
                    ForEach(part.lines) { line in
                        switch line.kind {
                        case .words(let words): Text(words).font(.help).foregroundStyle(Palette.text)
                        case .legal(let words): Text(words).font(.help).foregroundStyle(Palette.muted)
                        case .item(let name, let about):
                            VStack(alignment: .leading, spacing: Tokens.Space.optical) {
                                Text(name).font(.words)
                                Text(about).font(.help).foregroundStyle(Palette.muted)
                            }
                        }
                    }
                } header: {
                    CardTitle(part.title)
                }
            }
        }
        .tint(Palette.link)
        .textSelection(.enabled)
        .navigationTitle("Licenses")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let read = { (name: String) in
                Bundle.main.url(forResource: name, withExtension: nil)
                    .flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
            }
            parts = NoticePart.read("# Onset\n\n" + read("LICENSE")) + NoticePart.read(read("THIRD_PARTY.md"))
        }
    }
}

/// A heading of the notices and what stands under it. Reads as much Markdown as those files use.
struct NoticePart: Identifiable {
    struct Line: Identifiable {
        enum Kind { case words(AttributedString), legal(AttributedString), item(AttributedString, AttributedString) }
        let id: Int
        let kind: Kind
    }

    let title: String
    var lines: [Line] = []
    var id: String { title }

    static func read(_ text: String) -> [NoticePart] {
        var parts: [NoticePart] = []
        for block in text.components(separatedBy: "\n\n") {
            let rows = block.split(separator: "\n").map(String.init)
            guard let first = rows.first else { continue }
            if first.hasPrefix("#") {
                parts.append(NoticePart(title: plain(first.trimmingCharacters(in: ["#", " "]))))
                continue
            }
            guard let last = parts.indices.last else { continue }
            let kinds: [Line.Kind] = if first.hasPrefix("|") {
                rows.dropFirst(2).map(item)
            } else if first.hasPrefix(">") {
                rows.map { $0.trimmingCharacters(in: [">", " "]) }.split(separator: "")
                    .map { .legal(inline($0.joined(separator: " "))) }
            } else {
                [.words(inline(rows.joined(separator: " ")))]
            }
            for kind in kinds { parts[last].lines.append(Line(id: parts[last].lines.count, kind: kind)) }
        }
        return parts.filter { !$0.lines.isEmpty }
    }

    /// A row of a table: the first cell names the thing, the others say more about it.
    private static func item(_ row: String) -> Line.Kind {
        let cells = row.split(separator: "|").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        return .item(inline(cells.first ?? ""), inline(cells.dropFirst().joined(separator: " · ")))
    }

    private static func plain(_ text: String) -> String { text.replacing("`", with: "") }

    private static func inline(_ text: String) -> AttributedString {
        var words = (try? AttributedString(markdown: plain(text))) ?? AttributedString(text)
        // A link to a file of the repository leads nowhere on a phone.
        for run in words.runs where run.link != nil && run.link?.scheme == nil { words[run.range].link = nil }
        return words
    }
}
