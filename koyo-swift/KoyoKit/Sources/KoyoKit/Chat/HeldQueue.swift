import SwiftUI

/// The messages a chat's queue holds for a person, as the Mac's composer says them in the
/// drawer over what's written (`chat/composer/turn.rs`): `says`, how many wait since a stop, a
/// failure or a restart kept them from going on their own, in the Mac's words as the core sends
/// them, and the two things to do about them, take them all off, or let them go, the oldest now
/// and each after it as its turn comes.
struct HeldQueue: View {
    let says: String
    let clear: () -> Void
    let send: () -> Void
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: 8) {
            Label(says, systemImage: "text.line.last.and.arrowtriangle.forward")
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(Words.clear, action: clear)
                .buttonStyle(.bordered)
                .tint(palette.text)
            Button(Words.send, action: send)
                .buttonStyle(.borderedProminent)
                .foregroundStyle(palette.onAccent)
                .accessibilityLabel(Words.sendQueued)
                .accessibilityIdentifier("queue-send")
        }
        .buttonBorderShape(.capsule)
        .controlSize(.small)
        .padding(.leading, Metrics.Composer.textSide)
        .padding(.trailing, Metrics.Composer.gap)
        .frame(minHeight: Metrics.Composer.control)
    }
}
