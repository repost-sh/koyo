import SwiftUI

/// The key bar's arrows in one key: a touch presses the arrow the way it leans from the middle,
/// and pressed on, the arrow repeats, as a held key does, the way the finger leans now. Each
/// arrow is an action of its own to VoiceOver.
struct DPad: View {
    let input: TerminalInput
    @State private var pressed: Arrow?
    @State private var repeating: Task<Void, Never>?

    /// How far from the middle a touch leans no way.
    private static let still: CGFloat = 5
    private static let firstRepeat = Duration.milliseconds(400)
    private static let nextRepeat = Duration.milliseconds(70)

    var body: some View {
        KeyFace(
            symbol: pressed.map { "arrowtriangle.\($0.rawValue).circle.fill" }
                ?? "dot.arrowtriangles.up.right.down.left.circle",
            font: Metrics.Keys.dpad
        )
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { touch in
                    let middle = CGPoint(x: KeyFace.width / 2, y: KeyFace.height / 2)
                    lean(
                        Arrow(
                            offset: CGVector(
                                dx: touch.location.x - middle.x,
                                dy: touch.location.y - middle.y
                            ),
                            still: Self.still
                        )
                    )
                }
                .onEnded { _ in lean(nil) }
        )
        .accessibilityElement()
        .accessibilityLabel(Words.arrows)
        .accessibilityIdentifier("key-arrows")
        .accessibilityActions {
            ForEach(Arrow.allCases, id: \.self) { arrow in
                Button(arrow.accessibilityLabel) { input.tap(arrow) }
            }
        }
    }

    /// The finger leans `arrow`'s way now, or no way: a new way presses its arrow at once and
    /// repeats it while held.
    private func lean(_ arrow: Arrow?) {
        guard arrow != pressed else { return }
        pressed = arrow
        repeating?.cancel()
        guard let arrow else { return }
        input.tap(arrow)
        repeating = Task {
            try? await Task.sleep(for: Self.firstRepeat)
            while !Task.isCancelled {
                input.tap(arrow)
                try? await Task.sleep(for: Self.nextRepeat)
            }
        }
    }
}
