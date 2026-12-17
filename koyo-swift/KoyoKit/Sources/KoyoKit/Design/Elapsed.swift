import KoyoWire
import SwiftUI

/// How long something has gone on, counting on each second while it does and what's drawn here
/// moves (`liveAnimations`), as `words` says a length of time; nothing in its first second.
struct Elapsed: View {
    let timed: Timed
    let words: (TimeInterval) -> String
    @Environment(\.liveAnimations) private var live

    var body: some View {
        if let until = timed.until {
            said(at: until)
        } else if live {
            TimelineView(.periodic(from: timed.from, by: 1)) { said(at: $0.date) }
        } else {
            said(at: .now)
        }
    }

    @ViewBuilder
    private func said(at date: Date) -> some View {
        let length = date.timeIntervalSince(timed.from)
        if length >= 1 {
            Text(words(length))
                .monospacedDigit()
                .fixedSize()
        }
    }
}
