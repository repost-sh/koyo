import KoyoPhone
import KoyoWire
import SwiftUI

/// A pane of the terminal's screen: while its connection is down the home's pill says over its grid
/// that the host is called again or out of reach, or a line above it that it was set up again; then
/// its grid, in the font size the person pinched it to, else the one Settings gives, which shows
/// over it while they pinch.
struct PaneView: View {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    /// The ground the grid stands on.
    let ground: Color
    var active = true
    var visible = true
    @State private var sizing = FontSizing()
    @Environment(Phone.self) private var phone

    var body: some View {
        let fontSize = session.fontSize ?? fontSize
        VStack(spacing: 0) {
            if let hostLine {
                HostLine(words: hostLine)
                    .accessibilityIdentifier("terminal-link")
            }
            TerminalPane(
                session: session,
                input: input,
                name: name,
                fontSize: fontSize,
                sizing: sizing,
                active: active,
                visible: visible,
                colors: phone.terminalColors(of: session.key.host)
            )
            .overlay {
                if sizing.shown { FontSizeOverlay(size: fontSize) }
            }
            .padding([.horizontal, .top], Metrics.Page.margin)
        }
        .overlay(alignment: .top) {
            ConnectionPill(connection: connection, ground: ground)
                .padding(.top, Metrics.Page.margin)
        }
    }

    /// The terminal's host, as the pool lists it.
    private var host: Device? { phone.device(session.key.host) }

    /// What the line above the grid says while the connection is down and the host was set up again.
    private var hostLine: String? {
        session.linked ? nil : host.flatMap(Words.hostLine)
    }

    /// What there is to say of the connection to the host, which is called again while the terminal's
    /// is down: one the pool lists connected too, as its terminal is still to be attached again, and
    /// none by name when it lists it no more.
    private var connection: Connection? {
        let hosts = [host].compactMap(\.self)
        return phone.connection(
            to: hosts,
            calling: session.linked || hostLine != nil ? nil : hosts
        )
    }
}

/// A pane's grid: its session's view, in its font size, engaged while it's the pane shown.
private struct TerminalPane: UIViewRepresentable {
    let session: TerminalSession
    let input: TerminalInput
    let name: String
    let fontSize: Double
    let sizing: FontSizing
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
            sizing: sizing,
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
