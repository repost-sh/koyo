import KoyoWire
import SwiftUI

/// The machine a worktree lives on, beside its name: its host's glyph, small and quiet, a laptop
/// for a Mac and a server for a Linux host, fainter while the host isn't connected; said aloud as
/// the host's name, and how it stands while it isn't connected.
struct HostBadge: View {
    @Environment(\.palette) private var palette
    let host: Device

    var body: some View {
        Image(systemName: host.glyph)
            .font(Metrics.Home.hostBadge)
            .foregroundStyle(palette.muted)
            .opacity(Words.beside(host) == nil ? 1 : 0.5)
            .accessibilityElement()
            .accessibilityLabel(Words.named(host))
            .accessibilityIdentifier("badge-\(host.name)")
    }
}
