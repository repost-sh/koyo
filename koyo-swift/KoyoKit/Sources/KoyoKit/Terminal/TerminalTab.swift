import SwiftUI

/// A terminal shown as a tab, open on its host: its session, attached while its page shows, what
/// it's typed into through, and what the page says: what failed, the question before closing it
/// when its program is busy, its own background, and whether Compose shows. Its session starts on
/// the last screen it showed on this phone, so its page first draws what its card drew.
@MainActor
@Observable
final class TerminalTab {
    let record: TerminalRecord
    let session: TerminalSession
    let input = TerminalInput()
    var failure: PhoneFailure?
    /// The terminal as it stands now, while the Mac's question before closing it is asked.
    var busy: TerminalRecord?
    /// The terminal's ground: its screen's, once it has one here.
    var background: RGB
    var composing = false

    @ObservationIgnored private let phone: Phone

    init(phone: Phone, host: DeviceKey, record: TerminalRecord) {
        self.phone = phone
        self.record = record
        let key = TerminalKey(host: host, terminal: record.handle)
        session = TerminalSession(
            phone: phone,
            host: host,
            terminal: record.handle,
            showing: phone.screens[key]
        )
        background = session.frame?.background ?? .terminalGround
        session.backgroundChanged = { [weak self] in self?.background = $0 }
    }

    /// Asks first when its program is busy, as it stands on the host now; else closes it on
    /// every device, and its session ends.
    func askToClose() async {
        switch await phone.ask(.terminals(host: session.key.host, worktree: nil)) {
        case .success(.terminals(let listed)):
            let now = listed.map(\.record).first { $0.handle == record.handle }
            if let now, now.busy {
                busy = now
            } else {
                await session.close()
            }
        case .failure(let failed):
            failure = failed
        case .success, nil:
            break
        }
    }
}

/// A terminal tab's page, the whole screen: its grid edge to edge in its own background under the
/// header, which floats over its top, `insets` the header's bottom and what it keeps clear at its
/// bottom edge, the keyboard while it's up; and over its bottom edge, while the keyboard is up,
/// the key bar above it, with a `+` over the bar that opens another terminal in the same
/// worktree, or holds the other sessions it can make; with the keyboard away, the `+` alone at
/// the bottom, which the page's card, as it shrinks, keeps at its own bottom, `lift` higher, and
/// fades (`strip`). Its chrome reads light or dark on its background.
struct TerminalPage: View {
    let phone: Phone
    let tab: TerminalTab
    let title: String
    let worktree: Worktree?
    let insets: EdgeInsets
    var lift: CGFloat = 0
    var strip: Double = 1
    @AppStorage(Preferences.fontSize) private var fontSize = Preferences.defaultFontSize
    @AppStorage(Preferences.haptics) private var haptics = true
    @AppStorage(Preferences.keys) private var keys = KeyBarKeys.all.stored
    @Environment(Navigator.self) private var navigator

    var body: some View {
        @Bindable var tab = tab
        PaneView(
            phone: phone,
            session: tab.session,
            input: tab.input,
            name: title,
            fontSize: fontSize
        ) { tab.failure = $0 }
        .overlay(alignment: .top) {
            if let failure = tab.failure, let host = phone.device(tab.session.key.host) {
                Text(Words.failed(failure, host: host))
                    .banner()
            }
        }
        .padding(.top, insets.top)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if tab.input.keyboard {
                VStack(spacing: 6) {
                    more
                    KeyBar(
                        input: tab.input,
                        keys: KeyBarKeys(stored: keys).shown,
                        compose: { tab.composing = true }
                    ) {
                        ShortcutsMenu(input: tab.input)
                    }
                }
                .padding(.bottom, insets.bottom)
            } else {
                more
                    .opacity(strip)
                    .offset(y: -lift)
                    .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
            }
        }
        .background(tab.background.color)
        .environment(\.colorScheme, tab.background.isDark ? .dark : .light)
        .sheet(isPresented: $tab.composing) {
            ComposeSheet(input: tab.input)
        }
        .confirmationDialog(
            tab.busy.map { Words.closeBusyTerminal($0.name, doing: $0.doing).question } ?? "",
            isPresented: Binding(get: { tab.busy != nil }, set: { if !$0 { tab.busy = nil } }),
            titleVisibility: .visible,
            presenting: tab.busy
        ) { _ in
            Button(Words.close, role: .destructive) { Task { await tab.session.close() } }
                .accessibilityIdentifier("confirm-close")
        } message: { busy in
            Text(Words.closeBusyTerminal(busy.name, doing: busy.doing).detail)
        }
        .onAppear { tab.input.haptics = haptics }
        .onChange(of: haptics) { _, haptics in tab.input.haptics = haptics }
    }

    /// The `+` over the key bar: another terminal in the worktree at a touch, and held, the other
    /// sessions it can make there.
    private var more: some View {
        Menu {
            Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                guard let worktree else { return }
                Task { tab.failure = await navigator.makeChat(in: worktree) }
            }
        } label: {
            Image(systemName: "plus")
                .font(Metrics.Keys.plusGlyph)
                .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                .glassEffect(.regular.interactive(), in: .capsule)
        } primaryAction: {
            guard let worktree else { return }
            Task { tab.failure = await navigator.makeTerminal(in: worktree) }
        }
        .buttonStyle(.plain)
        .disabled(worktree == nil)
        .accessibilityLabel(Words.newTab)
        .accessibilityIdentifier("new-tab")
    }
}
