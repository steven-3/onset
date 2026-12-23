import SwiftUI

/// The words while the user talks: large, growing upward, new ones fading in behind the caret.
/// Settled words are solid, words that may still change are softer.
struct TalkWords: View {
    let words: HeardWords
    /// Something is being heard, so the caret waits at the end.
    let isListening: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown = 0.0

    var body: some View {
        let length = Double(words.settled.count + words.open.count)
        Text("\(Text(words.settled))\(Text(words.open).foregroundStyle(Palette.muted))")
            .talkWords()
            .textRenderer(WordsRenderer(
                shown: reduceMotion ? length : shown, length: length,
                caret: isListening && length > 0 ? Palette.text : nil))
            .onChange(of: length, initial: true) { _, new in
                // Fewer characters than before is the recognizer thinking again: no replay.
                if new < shown { shown = new }
                withAnimation(Moves.grow(false)) { shown = new }
            }
            .accessibilityLabel("Live words")
            .accessibilityValue(words.text)
            .accessibilityRemoveTraits(.updatesFrequently)
    }
}

extension View {
    /// The words on the talk and result screens. They stop growing before a line holds only one word.
    func talkWords() -> some View {
        font(.liveWords)
            .dynamicTypeSize(...DynamicTypeSize.accessibility4)
            .foregroundStyle(Palette.text)
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension View {
    /// The words that scroll away fade out before they reach what stands above them.
    func fadesAtTop() -> some View {
        mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.clear, Palette.canvas], startPoint: .top, endPoint: .bottom)
                    .frame(height: Tokens.Space.section)
                Palette.canvas
            }
        }
    }
}

/// Draws the text with its last characters fading in, and the caret after them. At rest `shown` is
/// `length` and every glyph is solid, whatever number of glyphs the script needs for a character.
private struct WordsRenderer: TextRenderer {
    var shown: Double
    var length: Double
    var caret: Color?
    let caretWidth = Tokens.Space.bar

    nonisolated var animatableData: Double {
        get { shown }
        set { shown = newValue }
    }

    /// Room for the caret when a line is full.
    nonisolated var displayPadding: EdgeInsets { EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: caretWidth * 2) }

    nonisolated func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        let arriving = max(0, length - shown)
        var left = Double(layout.reduce(0) { $0 + $1.reduce(0) { $0 + $1.count } })
        for line in layout {
            let count = Double(line.reduce(0) { $0 + $1.count })
            if arriving == 0 || left - count >= arriving {
                context.draw(line)
                left -= count
                continue
            }
            for run in line {
                for glyph in run {
                    // Four characters are on their way at a time.
                    var faded = context
                    faded.opacity = min(1, max(0, (left - arriving) / 4 + 1))
                    faded.draw(glyph)
                    left -= 1
                }
            }
        }
        guard let caret, let last = layout.last else { return }
        let bounds = last.typographicBounds
        let height = (bounds.ascent + bounds.descent) * 0.89
        let box = CGRect(
            x: bounds.origin.x + bounds.width + caretWidth, y: bounds.origin.y - bounds.ascent + (bounds.ascent + bounds.descent - height) / 2,
            width: caretWidth, height: height)
        context.fill(Path(roundedRect: box, cornerRadius: caretWidth / 2), with: .color(caret))
    }
}
