import SwiftUI

/// A chat on a host (`docs/chat.md` 5): its timeline as the core lays it out, newest at the
/// bottom, scrolling under the screen's floating glass alone, back on the left and the chat's
/// menu on the right, with no title and no bar; and over its bottom edge the composer, which
/// sends text, photos and files, stops a turn, and answers what the agent asks in its rows.
/// Followed while it shows. Close Chat closes it on every device, asking first, as the Mac does,
/// when it's working; closed on any other device, the screen leaves by itself, as the Mac's tab
/// closes, and what's written in its composer is kept, as the Mac keeps a draft. While its host
/// isn't connected a line says so and nothing is sent, what's written staying.
struct ChatView: View {
    let phone: Phone
    let chat: ChatRef
    @State private var session: ChatSession
    @State private var asking = false
    @State private var closed = false
    @Environment(\.dismiss) private var dismiss
    @Environment(Navigator.self) private var navigator

    init(phone: Phone, host: DeviceKey, chat: ChatRef) {
        self.phone = phone
        self.chat = chat
        _session = State(initialValue: ChatSession(phone: phone, host: host, thread: chat.id))
    }

    /// What the line over the chat says while its host isn't connected: the phone's words for
    /// its host being called again, out of reach once a call failed, or set up again; nil while
    /// it's connected.
    private var unlinked: String? {
        guard let host = phone.device(session.key.host) else { return nil }
        switch host.state {
        case .connected, .thisDevice, .notAHost: return nil
        case .offline, .setUpAgain: return Words.unreached(host)
        case .reconnecting, .behind: return Words.beside(host)
        }
    }

    private var title: String {
        let title = session.view?.thread.title ?? chat.title
        return title.isEmpty ? Words.untitledChat : title
    }

    var body: some View {
        let place = Directory(phone).place(of: .chat(session.key))
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if let view = session.view {
                    ForEach(view.rows) { row in
                        RowView(row: row, view: view, session: session)
                            .padding(.bottom, RowView.gap(after: row.kind))
                    }
                }
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
        }
        .defaultScrollAnchor(.bottom)
        .scrollEdgeEffectHidden(true, for: [.top, .bottom])
        .background(Palette.canvas)
        .safeAreaInset(edge: .top) {
            if let unlinked {
                Standing(
                    words: unlinked,
                    working: phone.device(session.key.host)?.state == .reconnecting
                )
                .font(.callout)
                .banner()
                .accessibilityIdentifier("chat-link")
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(
                phone: phone,
                session: session,
                provider: session.view?.thread.provider ?? "",
                typing: chat.made,
                sends: unlinked == nil
            )
        }
        .overlay(alignment: .top) {
            if let failure = session.failure, let host = phone.device(session.key.host) {
                Text(Words.failed(failure, host: host))
                    .banner()
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Section {
                        Button(Words.makeChat, systemImage: "plus") {
                            newChat(in: place?.place.worktree)
                        }
                        .disabled(place == nil)
                    }
                    Section {
                        if session.view?.isWorking == true {
                            Button(Words.stop, systemImage: "stop") {
                                Task { await session.stop() }
                            }
                        }
                        Button(Words.closeChat, systemImage: "xmark") {
                            if session.view?.isWorking == true { asking = true } else { close() }
                        }
                    }
                    Section {
                        Button(Words.settings, systemImage: "gear") { navigator.settings = true }
                    }
                } label: {
                    Label(Words.more, systemImage: "ellipsis")
                }
                .accessibilityIdentifier("session-menu")
            }
        }
        .confirmationDialog(
            Words.closeWorkingChat(title).question,
            isPresented: $asking,
            titleVisibility: .visible
        ) {
            Button(Words.close, role: .destructive) { close() }
        } message: {
            Text(Words.closeWorkingChat(title).detail)
        }
        .task { await session.open() }
        .onAppear { navigator.showing(.chat(session.key)) }
        .onChange(of: session.view?.thread.tabOpen) { _, open in
            if open == false, !closed {
                closed = true
                dismiss()
            }
        }
        .onDisappear { Task { await session.leave() } }
    }

    /// Opens a new chat in `worktree`, in this one's place.
    private func newChat(in worktree: Worktree?) {
        guard let worktree else { return }
        Task { session.failure = await navigator.makeChat(in: worktree) }
    }

    private func close() {
        Task {
            if await session.close(), !closed {
                closed = true
                dismiss()
            }
        }
    }
}
