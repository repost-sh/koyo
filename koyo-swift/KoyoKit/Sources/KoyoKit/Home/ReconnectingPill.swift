import KoyoPhone
import KoyoWire
import SwiftUI

/// One capsule of glass in or over the middle of the home's bar while this phone calls hosts again, as
/// Mail's bar says it's updating: a spinner and "Reconnecting", the hosts' names said aloud. It's
/// said once for the whole list, not under each repository a host holds (`RepoTitle`), and the
/// rows of a host out of reach say whose they are, their badges dimmed (`HostBadge`). Nothing
/// while every host is connected.
struct ReconnectingPill: View {
    @Environment(Phone.self) private var phone

    var body: some View {
        let calling = phone.hosts.filter { $0.state == .reconnecting }
        ZStack {
            if !calling.isEmpty {
                Standing(words: Words.reconnecting, working: true)
                    .font(.footnote.weight(.semibold))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .glassCapsule()
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Words.reconnecting(to: calling))
                    .accessibilityIdentifier("reconnecting")
                    .transition(.scale(scale: 0.8).combined(with: .opacity))
            }
        }
        .animation(.snappy, value: calling.isEmpty)
    }
}
