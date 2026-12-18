import KoyoPhone
import KoyoWire
import PhotosUI
import SwiftUI

/// What the person writes, in one glass shape floating over the chat's bottom edge, which grows
/// with what's written: over a hairline, the messages the chat's queue holds for a person, while
/// it holds any (`HeldQueue`), then the photos and files attached, the text, and under it the
/// Mac's footer as far as this phone can work it (`chat/composer/footer.rs`): attach, then what
/// the chat is set to once its agent says what it offers, then how full the conversation is,
/// then the button that sends, queues while a turn works, or stops the turn when there's nothing
/// to send. What's written is kept as the chat's draft as it's written (`Phone.keep`), and
/// written to the folder at once as the app leaves the screen or the composer goes.
struct Composer: View {
    let session: ChatSession
    /// The agent the chat runs; nil until it opens.
    let provider: Provider?
    /// Whether it takes the keyboard as it shows: a chat just made is for typing into.
    let typing: Bool
    /// Whether what's written may be sent: not while the host isn't connected.
    let sends: Bool
    /// Whether the keyboard is the prompt's, which the chat it floats over lets go of on a touch.
    let focused: FocusState<Bool>.Binding
    /// Called once a message is sent so the timeline scrolls to the bottom to show it.
    var onSend: () -> Void = {}
    @Environment(Phone.self) private var phone
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.colorScheme) private var colorScheme
    @State private var draft = ""
    @State private var picked: [PhotosPickerItem] = []
    @State private var attached: [FileToSend] = []
    @State private var choosingPhotos = false
    @State private var choosingFiles = false
    @State private var sending = false
    @State private var taken = false

    private var working: Bool { session.isWorking }
    private var canSend: Bool { sends && !sending && !(draft.isEmpty && attached.isEmpty) }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let held = session.heldQueue {
                HeldQueue(says: held) {
                    Task { await session.clearQueue() }
                } send: {
                    Task { await session.resumeQueue() }
                }
                .disabled(!sends)
                Divider()
            }
            if !attached.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        ForEach(attached, id: \.path) { file in
                            Label(file.name, systemImage: file.symbol)
                                .font(.caption)
                                .fixedSize()
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .glassEffect(.regular, in: .capsule)
                        }
                    }
                }
                .scrollIndicators(.hidden)
            }
            TextField(Words.ask(provider), text: $draft, axis: .vertical)
                .lineLimit(1...8)
                .focused(focused)
                .padding(.horizontal, 6)
                .accessibilityIdentifier("composer")
            HStack(spacing: 10) {
                Menu {
                    Button(Words.photos, systemImage: "photo.on.rectangle") {
                        choosingPhotos = true
                    }
                    Button(Words.files, systemImage: "folder") { choosingFiles = true }
                } label: {
                    Image(systemName: "plus")
                        .font(.body.weight(.medium))
                        .glassCircle(side: 34)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Words.attach)
                if let settings = session.settings, let catalog = session.catalog {
                    ChatControls(provider: provider, catalog: catalog, settings: settings) {
                        chosen in
                        Task { await session.change(to: chosen) }
                    }
                }
                Spacer()
                if let context = session.info?.context {
                    ContextRing(context: context)
                }
                sendOrStop
            }
        }
        .padding(12)
        .glassEffect(.regular, in: .rect(cornerRadius: 28, style: .continuous))
        .overlay {
            ComposerActivity(working: session.atWork, cornerRadius: 28)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .photosPicker(isPresented: $choosingPhotos, selection: $picked, matching: .images)
        .fileImporter(
            isPresented: $choosingFiles,
            allowedContentTypes: [.item],
            allowsMultipleSelection: true
        ) { chosen in
            if case .success(let files) = chosen {
                attached += files.compactMap(Outbox.keep(file:))
            }
        }
        .onChange(of: picked) { _, items in
            Task { await take(items) }
        }
        .onAppear {
            if !taken {
                taken = true
                let kept = phone.draft(for: session.key)
                draft = kept.text
                attached = kept.photos
            }
            if typing { focused.wrappedValue = true }
        }
        .onChange(of: Draft(text: draft, photos: attached)) { _, written in
            phone.keep(written, for: session.key)
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { phone.writeDrafts() }
        }
        .onDisappear { phone.writeDrafts() }
    }

    /// The footer's last button: with something to send it sends, queued after the turn while
    /// one works; with nothing, it stops the turn working, if one is. Uses explicit plain white on
    /// dark and plain black on light (avoiding semantic `.primary` so Liquid Glass vibrancy never
    /// washes it out).
    @ViewBuilder
    private var sendOrStop: some View {
        let fill = colorScheme == .dark ? Color.white : Color.black
        let glyph = colorScheme == .dark ? Color.black : Color.white
        if canSend || !working {
            Button {
                send()
            } label: {
                Image(systemName: working ? "text.line.last.and.arrowtriangle.forward" : "arrow.up")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(canSend ? glyph : fill.opacity(0.45))
                    .frame(width: 34, height: 34)
                    .background(
                        canSend ? fill : fill.opacity(0.16),
                        in: .circle
                    )
            }
            .buttonStyle(.plain)
            .disabled(!canSend)
            .accessibilityLabel(Words.send)
        } else {
            Button {
                Task { await session.stop() }
            } label: {
                RoundedRectangle(cornerRadius: 2.5)
                    .fill(glyph)
                    .frame(width: 11, height: 11)
                    .frame(width: 34, height: 34)
                    .background(fill, in: .circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Words.stop)
        }
    }

    private func send() {
        sending = true
        Task {
            if await session.send(draft, files: attached) {
                draft = ""
                Outbox.forget(attached)
                attached = []
                onSend()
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
                let file = Outbox.keep(data, number: attached.count + 1)
            else { continue }
            attached.append(file)
        }
    }
}

/// How full the conversation is, as the Mac's composer shows it: a ring filled that far, red
/// once it's nearly full, which says the numbers when touched.
private struct ContextRing: View {
    let context: ChatInfo.Context
    @State private var told = false

    var body: some View {
        Button {
            told = true
        } label: {
            ZStack {
                Circle().stroke(.quaternary, lineWidth: 3)
                Circle()
                    .trim(from: 0, to: CGFloat(context.percent) / 100)
                    .stroke(
                        context.nearlyFull ? Palette.failed : Palette.muted,
                        style: StrokeStyle(lineWidth: 3, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
            }
            .frame(width: 18, height: 18)
            .frame(width: 34, height: 34)
            .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(context.says)
        .popover(isPresented: $told) {
            Text(context.says)
                .font(.footnote)
                .foregroundStyle(Palette.muted)
                .padding()
                .presentationCompactAdaptation(.popover)
        }
    }
}
