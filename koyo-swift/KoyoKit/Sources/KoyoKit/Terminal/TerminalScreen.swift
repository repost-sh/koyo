import SwiftUI

/// A terminal on a host, attached while its screen shows: the grid, the keyboard and its row of
/// keys, and what stops it from working. While its connection is down a line above the grid says
/// the host is being reconnected to, or can't be reached once a call to it failed, and keys go
/// nowhere. Close ends it on every device, asking first, as the Mac does, when its program is
/// busy; closed on any other device, the screen leaves by itself, as the Mac's tab closes.
struct TerminalScreen: View {
    let phone: Phone
    let record: TerminalRecord
    @State private var session: TerminalSession
    @State private var failure: PhoneFailure?
    @State private var busy: TerminalRecord?
    @State private var linked = true
    @Environment(\.dismiss) private var dismiss

    init(phone: Phone, host: DeviceKey, record: TerminalRecord) {
        self.phone = phone
        self.record = record
        _session = State(initialValue: TerminalSession(phone: phone, host: host, terminal: record.handle))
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

    var body: some View {
        VStack(spacing: 0) {
            if !linked {
                Standing(words: unlinked, working: calling)
                    .font(.callout)
                    .banner()
                    .accessibilityIdentifier("terminal-link")
            }
            TerminalRepresentable(session: session, name: record.shown) { failure = $0 }
        }
        .overlay(alignment: .top) {
            if let failure, let host = phone.device(session.key.host) {
                Text(Words.failed(failure, host: host))
                    .banner()
            }
        }
        .navigationTitle(record.shown)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(Words.close) { Task { await askToClose() } }
                    .accessibilityIdentifier("close-terminal")
            }
        }
        .confirmationDialog(
            busy.map { Words.closeBusyTerminal($0.name, doing: $0.doing).question } ?? "",
            isPresented: Binding(get: { busy != nil }, set: { if !$0 { busy = nil } }),
            titleVisibility: .visible,
            presenting: busy
        ) { _ in
            Button(Words.close, role: .destructive) { Task { await close() } }
                .accessibilityIdentifier("confirm-close")
        } message: { busy in
            Text(Words.closeBusyTerminal(busy.name, doing: busy.doing).detail)
        }
        .onAppear {
            session.linkChanged = { linked = $0 }
            session.ended = { dismiss() }
        }
        .onDisappear { session.detach() }
    }

    /// Asks first when the terminal's program is busy, as it stands on the host now; else
    /// closes it.
    private func askToClose() async {
        switch await phone.ask(.terminals(host: session.key.host, worktree: nil)) {
        case .success(.terminals(let listed)):
            let now = listed.map(\.record).first { $0.handle == record.handle }
            if let now, now.busy {
                busy = now
            } else {
                await close()
            }
        case .failure(let failed):
            failure = failed
        case .success, nil:
            break
        }
    }

    private func close() async {
        if await session.close() {
            dismiss()
        }
    }
}

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    var busy: Bool {
        switch status {
        case "exited": false
        case "idle": statusReason != "prompt"
        default: true
        }
    }

    /// What its program is doing, as the Mac's question says it: the daemon's word for its
    /// status (`Status::words`), then why it stands so.
    var doing: String {
        let words = switch status {
        case "running": "running"
        case "idle": "idle"
        case "needs_input": "needs input"
        case "exited": "exited"
        default: "starting"
        }
        return statusReason.isEmpty ? words : "\(words), \(statusReason)"
    }
}

private struct TerminalRepresentable: UIViewRepresentable {
    let session: TerminalSession
    let name: String
    let failed: (PhoneFailure?) -> Void

    func makeUIView(context: Context) -> TerminalView {
        session.failed = failed
        return TerminalView(session: session, name: name)
    }

    func updateUIView(_ view: TerminalView, context: Context) {}
}
