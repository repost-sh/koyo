import SwiftUI

/// What a card shows of its session, drawn at the size of a session's page, `page`, its content
/// under the header's bottom, `top`, for the overview to scale down to its card, as the page itself
/// is: a terminal's last screen on this phone, as its page draws it, else the last line its host
/// listed, in the page's font and insets, on the terminal's own ground; or a chat's title and
/// what was said in it last.
struct CardPreview: View {
    let session: Session
    let screen: TerminalFrame?
    let page: CGSize
    let top: CGFloat
    @AppStorage(Preferences.fontSize) private var fontSize = Preferences.defaultFontSize

    var body: some View {
        Group {
            switch session {
            case .terminal(_, let terminal):
                Group {
                    if let screen {
                        FrameThumbnail(frame: screen, fontSize: fontSize)
                    } else {
                        Text(terminal.preview)
                            .font(.system(size: fontSize, design: .monospaced))
                            .foregroundStyle(.white.opacity(0.75))
                            .frame(
                                maxWidth: .infinity,
                                maxHeight: .infinity,
                                alignment: .topLeading
                            )
                    }
                }
                .padding(.horizontal, Metrics.Page.side)
                .padding(.top, top + Metrics.Page.top)
                .background((screen?.background ?? .terminalGround).color)
            case .chat(_, let thread):
                VStack(alignment: .leading, spacing: 14) {
                    Text(session.title)
                        .font(.headline)
                    if let said = thread.said {
                        Text(said)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(Metrics.Page.side)
                .padding(.top, top)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .background(Palette.canvas)
            }
        }
        .frame(width: page.width, height: page.height, alignment: .topLeading)
    }
}

extension Session {
    /// What closing it is called in a menu.
    var closing: String {
        switch self {
        case .chat: Words.closeChat
        case .terminal: Words.closeTab
        }
    }
}
