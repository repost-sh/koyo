import SwiftUI

/// A pane of the terminal's screen: while its connection is down a line above its grid says the
/// host is being reconnected to, or can't be reached once a call to it failed; then its grid, in
/// the font size Settings gives.
struct PaneView: View {
    let phone: Phone
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let failed: (PhoneFailure?) -> Void
    @State private var linked = true

    var body: some View {
        VStack(spacing: 0) {
            if !linked {
                Standing(words: unlinked, working: calling)
                    .font(.callout)
                    .banner()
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

    /// What the line above the grid says while the connection is down: the phone's words for
    /// its host being called again, or for its host out of reach once a call failed or set up
    /// again.
    private var unlinked: String {
        guard let host = phone.device(session.key.host), !calling else { return Words.reconnecting }
        return Words.unreached(host)
    }

    /// Whether the phone is still calling the host, so the line says so beside a spinner.
    private var calling: Bool {
        guard let host = phone.device(session.key.host) else { return true }
        return host.state != .offline && host.state != .setUpAgain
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
