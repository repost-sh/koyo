import PhotosUI
import SwiftUI

/// A chat on a host (`docs/chat.md` 5): its timeline as the core lays it out, newest at the
/// bottom, and a composer that sends text and photos, stops a turn, and answers what the agent
/// asks in its rows. Followed while it shows. Close closes it on every device, asking first, as
/// the Mac does, when it's working; closed on any other device, the screen leaves by itself, as
/// the Mac's tab closes, and what's written in its composer is kept, as the Mac keeps a draft.
/// While its host isn't connected a line says so and nothing is sent, what's written staying.
struct ChatView: View {
    let phone: Phone
    let chat: ChatRef
    @State private var session: ChatSession
    @State private var asking = false
    @State private var closed = false
    @Environment(\.dismiss) private var dismiss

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
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if let view = session.view {
                    ForEach(view.rows) { row in
                        RowView(row: row, view: view, session: session)
                    }
                }
            }
            .padding()
        }
        .defaultScrollAnchor(.bottom)
        .safeAreaInset(edge: .top) {
            if let unlinked {
                Standing(words: unlinked, working: phone.device(session.key.host)?.state == .reconnecting)
                    .font(.callout)
                    .banner()
                    .accessibilityIdentifier("chat-link")
            }
        }
        .safeAreaInset(edge: .bottom) {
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
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(Words.close) {
                    if session.view?.isWorking == true { asking = true } else { close() }
                }
                .accessibilityIdentifier("close-chat")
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
        .onChange(of: session.view?.thread.tabOpen) { _, open in
            if open == false, !closed {
                closed = true
                dismiss()
            }
        }
        .onDisappear { Task { await session.leave() } }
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

/// What the person writes: text, photos from the library sent with it as attachments, Send,
/// and Stop while a turn works.
private struct Composer: View {
    let phone: Phone
    let session: ChatSession
    let provider: String
    /// Whether it takes the keyboard as it shows: a chat just made is for typing into.
    let typing: Bool
    /// Whether what's written may be sent: not while the host isn't connected.
    let sends: Bool
    @FocusState private var focused: Bool
    @State private var draft = ""
    @State private var picked: [PhotosPickerItem] = []
    @State private var photos: [FileToSend] = []
    @State private var sending = false
    @State private var taken = false

    /// What the box says while empty, as the Mac's says it for a chat of `provider`.
    private var placeholder: String {
        switch provider {
        case "antigravity": "Ask Antigravity"
        case "gemini": "Ask Gemini"
        default: "Ask Claude"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !photos.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(photos, id: \.path) { photo in
                            Label(photo.name, systemImage: "photo")
                                .font(.caption)
                                .padding(6)
                                .background(.quaternary, in: .capsule)
                        }
                    }
                }
            }
            HStack(alignment: .bottom, spacing: 10) {
                PhotosPicker(selection: $picked, matching: .images) {
                    Image(systemName: "photo.on.rectangle")
                        .font(.title2)
                }
                .accessibilityLabel("Attach images")
                TextField(placeholder, text: $draft, axis: .vertical)
                    .lineLimit(1...6)
                    .textFieldStyle(.roundedBorder)
                    .focused($focused)
                    .accessibilityIdentifier("composer")
                if session.view?.isWorking == true {
                    Button { Task { await session.stop() } } label: {
                        Image(systemName: "stop.circle.fill").font(.title)
                    }
                    .accessibilityLabel("Stop")
                }
                Button { send() } label: {
                    Image(systemName: "arrow.up.circle.fill").font(.title)
                }
                .accessibilityLabel("Send")
                .disabled(!sends || sending || (draft.isEmpty && photos.isEmpty))
            }
        }
        .padding()
        .background(.bar)
        .onChange(of: picked) { _, items in
            Task { await take(items) }
        }
        .onAppear {
            if !taken {
                taken = true
                let kept = phone.draft(for: session.key)
                draft = kept.text
                photos = kept.photos
            }
            if typing { focused = true }
        }
        .onChange(of: Draft(text: draft, photos: photos)) { _, written in
            phone.keep(written, for: session.key)
        }
    }

    private func send() {
        sending = true
        Task {
            if await session.send(draft, files: photos) {
                draft = ""
                Outbox.forget(photos)
                photos = []
            }
            sending = false
        }
    }

    /// Writes each photo picked to the outbox as a JPEG, the form every agent reads, for the
    /// core to send up in pieces.
    private func take(_ items: [PhotosPickerItem]) async {
        guard !items.isEmpty else { return }
        picked = []
        for item in items {
            guard let data = try? await item.loadTransferable(type: Data.self),
                  let file = Outbox.keep(data, number: photos.count + 1) else { continue }
            photos.append(file)
        }
    }
}

/// Where photos wait to be sent: the app's caches, emptied of each once its message is sent.
enum Outbox {
    private static var folder: URL {
        URL.cachesDirectory.appending(path: "outbox", directoryHint: .isDirectory)
    }

    /// `data`, an image, kept as a JPEG; nil when it doesn't read as an image.
    static func keep(_ data: Data, number: Int) -> FileToSend? {
        guard let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.9) else { return nil }
        let file = folder.appending(path: "\(UUID().uuidString).jpg")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try jpeg.write(to: file)
        } catch {
            return nil
        }
        return FileToSend(path: file.path, name: "photo-\(number).jpg", mime: "image/jpeg")
    }

    static func forget(_ files: [FileToSend]) {
        for file in files {
            try? FileManager.default.removeItem(atPath: file.path)
        }
    }
}
