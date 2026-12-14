import KoyoPhone
import KoyoWire
import SwiftUI

/// What a card shows of its session, drawn at the size of a session's page, `page`, its content
/// under the header's bottom, `top`, for the overview to scale down to its card, as the page itself
/// is: a terminal's last screen on this phone, as its page draws it, else the last line its host
/// listed, in the page's font and insets, on the terminal's own ground, a picture said nothing
/// of aloud; or a chat's timeline as its page draws it, in the system's appearance, `scheme`,
/// its last rows ending `seen` down the page, at the card's bottom, followed while `live`.
struct CardPreview: View {
    let session: Session
    let screen: TerminalFrame?
    let page: CGSize
    let top: CGFloat
    let seen: CGFloat
    let live: Bool
    let scheme: ColorScheme
    @Environment(Phone.self) private var phone
    @AppStorage(Preferences.fontSize) private var fontSize: Double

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
                .accessibilityHidden(true)
            case .chat(let host, let thread):
                ChatCard(
                    chat: phone.chat(ChatKey(host: host, thread: thread.id)),
                    page: page,
                    seen: seen,
                    live: live
                )
                .environment(\.colorScheme, scheme)
            }
        }
        .frame(width: page.width, height: page.height, alignment: .topLeading)
    }
}
