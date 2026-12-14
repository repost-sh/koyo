import KoyoPhone
import KoyoWire
import SwiftUI

/// A pane of the terminal's screen: while its connection is down a line above its grid says the
/// host is being reconnected to, or can't be reached once a call to it failed; then its grid, in
/// the font size Settings gives.
struct PaneView: View {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let failed: (PhoneFailure?) -> Void
    @State private var linked = true
    @Environment(Phone.self) private var phone

    var body: some View {
        VStack(spacing: 0) {
            if !linked {
                HostLine(words: hostLine.words, calling: hostLine.calling)
                    .accessibilityIdentifier("terminal-link")
            }
            TerminalPane(
                session: session,
                input: input,
                name: name,
                fontSize: fontSize,
                failed: failed
            )
            .padding(.horizontal, Metrics.Page.side)
            .padding(.top, Metrics.Page.top)
        }
        .onAppear { session.linkChanged = { linked = $0 } }
    }

    /// What the line above the grid says while the connection is down: what the line over a
    /// chat says of its host, and while that has nothing to say, as the pool lists the host
    /// connected or not at all, that it's being called again.
    private var hostLine: (words: String, calling: Bool) {
        phone.device(session.key.host).flatMap(Words.hostLine) ?? (Words.reconnecting, true)
    }
}

/// A pane's grid: its session's view, in the font size Settings gives.
private struct TerminalPane: UIViewRepresentable {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let failed: (PhoneFailure?) -> Void
    @Environment(\.terminalZoom) private var zoom

    func makeUIView(context: Context) -> TerminalView {
        session.failed = failed
        return TerminalView(session: session, input: input, name: name, pointSize: fontSize)
    }

    func updateUIView(_ view: TerminalView, context: Context) {
        view.accessibilityLabel = name
        view.size(fontSize)
        view.zoom = zoom
    }
}
