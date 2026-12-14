import KoyoPhone
import KoyoWire
import SwiftUI

/// A pane of a tab of a Mac's layout other than the terminal live on its page, as the page draws
/// it among its panes: a terminal its host lists as its last screen on this phone, else the last
/// line its host listed, on its own ground, as its card in the overview draws it, until it's
/// settled on and goes live; anything else as what it holds, its glyph, its title and under them
/// a page's address or a file's path, else what it is: a chat its host lists with a button that
/// opens the chat, anything else shown on the Mac.
struct PaneCard: View {
    let info: PaneInfo
    let host: DeviceKey
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    var body: some View {
        if let terminal {
            still(terminal)
        } else {
            card
        }
    }

    /// The terminal it holds, as its host lists it; nil for anything else.
    private var terminal: TerminalSummary? {
        info.terminal.flatMap { handle in
            phone.terminalLists[host]?.first { $0.record.handle == handle }
        }
    }

    /// The chat it holds, as its host lists it; nil for anything else.
    private var chat: ThreadSummary? {
        info.chat.flatMap { thread in phone.threads[host]?.first { $0.id == thread } }
    }

    private func still(_ terminal: TerminalSummary) -> some View {
        let screen = phone.screens[TerminalKey(host: host, terminal: terminal.record.handle)]
        return Group {
            if let screen {
                FrameThumbnail(frame: screen, fontSize: fontSize)
            } else {
                Text(terminal.preview)
                    .font(.system(size: fontSize, design: .monospaced))
                    .foregroundStyle(.white.opacity(0.75))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .padding(.horizontal, Metrics.Page.side)
        .padding(.top, Metrics.Page.top)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background((screen?.background ?? .terminalGround).color)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(terminal.record.name)
    }

    private var card: some View {
        VStack(spacing: 12) {
            PaneGlyph(kind: info.kind)
                .font(.title2)
                .imageScale(.large)
                .foregroundStyle(Palette.muted)
            Text(chat.map { Words.chatTitle($0.title) } ?? info.title)
                .font(.headline)
                .multilineTextAlignment(.center)
            Text(detail)
                .font(.subheadline)
                .foregroundStyle(Palette.muted)
                .multilineTextAlignment(.center)
                .lineLimit(3)
            if let chat {
                Button(Words.openChat) {
                    navigator.open(.chat(host, ChatRef(id: chat.id, made: false)))
                }
                .buttonStyle(.glass)
                .accessibilityIdentifier("open-chat-\(chat.id)")
            }
        }
        .padding(Metrics.Page.side * 2)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.canvas)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pane-\(info.pane)")
    }

    /// What's said under its title: a page's address, a file's path; else what it is, and for
    /// anything but a chat its host lists, that the Mac shows it.
    private var detail: String {
        let kind = Words.paneKind(info.kind)
        return info.url ?? info.file ?? (chat == nil ? "\(kind) · \(Words.shownOnTheMac)" : kind)
    }
}
