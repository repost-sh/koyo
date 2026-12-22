import SwiftUI

/// The font size a pinch comes to, on a glass capsule in the middle of the terminal it's of, its
/// digits rolling from one size to the next.
struct FontSizeOverlay: View {
    let size: Double

    var body: some View {
        Text(Words.points(size))
            .font(Metrics.FontSize.value)
            .monospacedDigit()
            .contentTransition(.numericText(value: size))
            .animation(.snappy(duration: 0.18), value: size)
            .frame(minWidth: Metrics.FontSize.width)
            .padding(Metrics.FontSize.padding)
            .glassCapsule()
            .allowsHitTesting(false)
            .transition(.scale(scale: 0.86).combined(with: .opacity))
            .accessibilityIdentifier("terminal-font-size")
    }
}
