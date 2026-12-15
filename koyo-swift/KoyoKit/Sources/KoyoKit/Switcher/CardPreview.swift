import KoyoPhone
import KoyoWire
import SwiftUI

/// What a terminal's card shows of it while it isn't the tab's live page, drawn at the size of a
/// session's page, `page`, its content under the header's bottom, `top`, for the card to scale
/// down to its size, as the page itself is: its screen as its page draws it, by the same renderer,
/// watched while `live` and shown, so it streams as the terminal goes on, else the last it showed
/// on this phone, else the last line its host listed, in the page's font and insets, on the
/// terminal's own ground, a picture said nothing of aloud.
struct CardPreview: View {
    let key: TerminalKey
    let preview: String
    let page: CGSize
    let top: CGFloat
    let live: Bool
    @Environment(Phone.self) private var phone
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    /// Whether the core watches it for this card now.
    @State private var watching = false

    var body: some View {
        let screen = phone.screens[key]
        Group {
            if let screen {
                FrameThumbnail(frame: screen, fontSize: fontSize)
            } else {
                Text(preview)
                    .font(.system(size: fontSize, design: .monospaced))
                    .foregroundStyle(.white.opacity(0.75))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .padding(.horizontal, Metrics.Page.side)
        .padding(.top, top + Metrics.Page.top)
        .background((screen?.background ?? .terminalGround).color)
        .accessibilityHidden(true)
        .onAppear { watch(live) }
        .onChange(of: live) { _, now in watch(now) }
        .onDisappear { watch(false) }
        .frame(width: page.width, height: page.height, alignment: .topLeading)
    }

    /// Has the core watch the terminal from now on, or stop.
    private func watch(_ now: Bool) {
        guard now != watching else { return }
        watching = now
        if now { phone.watch(key) } else { phone.unwatch(key) }
    }
}
