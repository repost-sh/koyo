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
    var active = true
    var visible = true
    @Environment(Phone.self) private var phone

    var body: some View {
        VStack(spacing: 0) {
            if !session.linked {
                HostLine(words: hostLine.words, calling: hostLine.calling)
                    .accessibilityIdentifier("terminal-link")
            }
            TerminalPane(
                session: session,
                input: input,
                name: name,
                fontSize: fontSize,
                active: active,
                visible: visible,
                colors: phone.terminalColors(of: session.key.host)
            )
            .padding(.horizontal, Metrics.Page.side)
            .padding(.top, Metrics.Page.top)
        }
    }

    /// What the line above the grid says while the connection is down: what the line over a
    /// chat says of its host, and while that has nothing to say, as the pool lists the host
    /// connected or not at all, that it's being called again.
    private var hostLine: (words: String, calling: Bool) {
        phone.device(session.key.host).flatMap(Words.hostLine) ?? (Words.reconnecting, true)
    }
}

/// A pane's grid: its session's view, in the font size Settings gives, engaged while it's the
/// pane shown.
private struct TerminalPane: UIViewRepresentable {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let active: Bool
    let visible: Bool
    /// The theme's colours its Mac draws it in, for the phone's appearance.
    let colors: ThemeColors?

    private var engagement: TerminalSession.Engagement {
        active ? .focused : .inactive
    }

    func makeUIView(context: Context) -> TerminalView {
        let view = TerminalView(
            session: session,
            input: input,
            name: name,
            pointSize: fontSize,
            engagement: engagement,
            visible: visible
        )
        view.paint(colors)
        return view
    }

    func updateUIView(_ view: TerminalView, context: Context) {
        view.accessibilityLabel = name
        view.size(fontSize)
        view.setVisible(visible)
        view.setEngagement(engagement)
        view.paint(colors)
    }
}
