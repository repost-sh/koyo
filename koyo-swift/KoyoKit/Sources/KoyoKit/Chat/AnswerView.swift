import SwiftUI

/// An answer of the agent's in a chat's timeline, its markdown (`MarkdownView`), laid out as it
/// came: while it `streams` and what's drawn here moves (`liveAnimations`), what streams in is
/// revealed word by word as the display refreshes, by drawing alone (`AnswerReveal`), so the row
/// stands as tall as what came, as the timeline measures it; else it's shown as it came. Its
/// reveal starts from what shows as it's drawn, so an answer scrolled to, or a pane swiped to,
/// mid-stream shows what came and reveals only what comes after.
struct AnswerView: View {
    let text: String
    let streams: Bool
    @State private var reveal = AnswerReveal()
    @Environment(\.liveAnimations) private var live

    var body: some View {
        MarkdownView(text: text, fills: false, reveal: reveal.revealing ? reveal : nil)
            .equatable()
            .onAppear { reveal.take(streams: streams && live) }
            .onChange(of: streams) { _, now in
                if live { reveal.take(streams: now) }
            }
            .onChange(of: live) { _, now in
                if now { reveal.take(streams: streams) } else { reveal.finish() }
            }
            .onDisappear { reveal.finish() }
    }
}
