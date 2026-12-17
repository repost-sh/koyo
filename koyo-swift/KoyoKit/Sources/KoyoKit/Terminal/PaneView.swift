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
    var focused = true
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
                focused: focused,
                visible: visible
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

/// A pane's grid: its session's view, in the font size Settings gives, at the zoom it's drawn at,
/// told when the zoom changes in an animation, which its view lets end before it sizes its
/// drawable for the zoom it came to.
private struct TerminalPane: UIViewRepresentable {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let active: Bool
    let focused: Bool
    let visible: Bool
    @Environment(\.terminalZoom) private var zoom

    private var engagement: TerminalSession.Engagement {
        if !active { return .inactive }
        return focused ? .focused : .background
    }

    func makeUIView(context: Context) -> TerminalView {
        TerminalView(
            session: session,
            input: input,
            name: name,
            pointSize: fontSize,
            zoom: zoom,
            engagement: engagement,
            visible: visible
        )
    }

    func updateUIView(_ view: TerminalView, context: Context) {
        view.accessibilityLabel = name
        view.size(fontSize)
        view.setVisible(visible)
        view.setEngagement(engagement)
        if context.transaction.animation != nil, view.zoom != zoom {
            let finish = view.beginZoomAnimation(to: zoom)
            context.animate {
            } completion: {
                finish()
            }
        } else {
            view.setZoom(zoom)
        }
    }
}
