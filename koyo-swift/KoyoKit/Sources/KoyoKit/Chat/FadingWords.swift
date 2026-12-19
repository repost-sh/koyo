import SwiftUI

/// The words of the block an answer is revealed into, `text`, as `MarkdownRenderer` draws them,
/// what came in lately fading in at the display's clock, `clock`, which this alone reads: a frame
/// of the fade draws these words again, and lays nothing out.
struct FadingWords: View {
    let text: Text
    let em: CGFloat
    let clock: AnswerReveal
    @Environment(\.palette) private var palette

    var body: some View {
        text.textRenderer(MarkdownRenderer(em: em, palette: palette, now: clock.now))
    }
}

/// When the words of the last block of an answer that came lately show (`fade`), and the reveal
/// whose clock they fade in at.
struct TailWords: Equatable {
    let fade: TailFade
    let clock: AnswerReveal

    nonisolated static func == (lhs: TailWords, rhs: TailWords) -> Bool {
        lhs.fade == rhs.fade && lhs.clock === rhs.clock
    }
}
