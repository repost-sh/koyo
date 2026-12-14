import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat on a host (`docs/chat.md` 5): its timeline as the core lays it out, newest at the
/// bottom, scrolling under the screen's floating glass and the system's blur at its top and
/// bottom edges, back on the left and the chat's menu on the right, with no title and no bar;
/// and over its bottom edge the composer, which sends text, photos and files, stops a turn, and
/// answers what the agent asks in its rows.
/// Followed while it shows. Close Chat closes it on every device, asking first, as the Mac does,
/// when it's working; closed on any other device, the screen leaves by itself, as the Mac's tab
/// closes, and what's written in its composer is kept, as the Mac keeps a draft. While its host
/// isn't connected a line says so and nothing is sent, what's written staying.
struct ChatView: View {
    let phone: Phone
    let chat: ChatRef
    @State private var session: ChatSession
    /// The chat while the question before closing it is asked.
    @State private var closing: ChatRef?
    @State private var closed = false
    @Environment(\.dismiss) private var dismiss
    @Environment(Navigator.self) private var navigator
    /// Whether the prompt has the keyboard: a touch on the chat, or a drag down it, lets it go.
    @FocusState private var typing: Bool

    init(phone: Phone, host: DeviceKey, chat: ChatRef) {
        self.phone = phone
        self.chat = chat
        _session = State(initialValue: ChatSession(phone: phone, host: host, thread: chat.id))
    }

    /// What the line over the chat says while its host isn't connected; nil while it's
    /// connected, or the pool doesn't list it.
    private var hostLine: (words: String, calling: Bool)? {
        phone.device(session.key.host).flatMap(Words.hostLine)
    }

    private var title: String {
        Words.chatTitle(session.view?.thread.title ?? chat.title)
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
        .scrollDismissesKeyboard(.interactively)
        .simultaneousGesture(TapGesture().onEnded { typing = false })
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .background(Palette.canvas)
        .safeAreaBar(edge: .top) {
            if let hostLine {
                HostLine(words: hostLine.words, calling: hostLine.calling)
                    .accessibilityIdentifier("chat-link")
            }
        }
        .safeAreaBar(edge: .bottom, spacing: 0) {
            Composer(
                session: session,
                provider: session.view?.thread.provider,
                typing: chat.made,
                sends: hostLine == nil,
                focused: $typing
            )
        }
        .overlay(alignment: .top) {
            FailureBanner(failure: session.failure, host: phone.device(session.key.host))
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            SessionMenu {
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
                        if session.view?.isWorking == true { closing = chat } else { close() }
                    }
                }
                SettingsMenuSection()
            }
        }
        .confirmation(
            about: $closing,
            asked: { _ in Words.closeWorkingChat(title) },
            answer: Words.close,
            answerID: "confirm-close",
            act: { _ in close() }
        )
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
