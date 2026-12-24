import KoyoPhone
import KoyoWire
import SwiftUI

/// What the person writes, floating over the chat's bottom edge: the field, one line that grows
/// with what's written, and the round buttons beside it (`ComposerRow`): `+`, which opens in the
/// keyboard's place what's attached and what the chat is set to (`PanelSheet`) and then brings the
/// keyboard back; the camera; and last the one thing to do now, send, stop, or say a message
/// (`Dictation`), which is written after what's there and never sent. Over them, the messages the
/// chat's queue holds for a person, while it holds any (`HeldQueue`). They all stand on one block
/// of glass, and pull out of it and melt back as they come and go (`ComposerPart`). What's written
/// is the chat's draft (`ChatSession.draft`), kept as it's written, and written to the folder at
/// once as the app leaves the screen or the composer goes.
struct Composer: View {
    @Bindable var session: ChatSession
    /// The agent the chat runs; nil until it opens.
    let provider: Provider?
    /// Whether its page is the one shown.
    let active: Bool
    /// Whether it takes the keyboard as it shows: a chat just made is for typing into.
    let typing: Bool
    /// Whether what's written may be sent: not while the host isn't connected.
    let sends: Bool
    /// Whether the keyboard is the prompt's, which the chat it floats over lets go of on a touch.
    let focused: FocusState<Bool>.Binding
    @Bindable var panel: ComposerPanel
    /// How tall the keyboard stands, whose place the panel takes.
    let keyboard: CGFloat
    /// Called once a message is sent so the timeline scrolls to the bottom to show it.
    var onSend: () -> Void = {}
    @Environment(Phone.self) private var phone
    @Environment(\.palette) private var palette
    @Environment(\.scenePhase) private var scenePhase
    @State private var dictation = Dictation()
    @State private var attaching: Attaching?
    @State private var sending = false
    /// The glass every part of it stands on.
    @Namespace private var block

    /// How it takes another shape: as it grows with what's written, and as what's in it changes.
    static let grows = Animation.snappy(duration: 0.4)

    private var canSend: Bool { sends && !sending && !session.draft.isEmpty }

    var body: some View {
        GlassEffectContainer(
            spacing: dictation.stage.isLocked
                ? Metrics.Recorder.heardGap : Metrics.Composer.gap
        ) {
            VStack(spacing: Metrics.Composer.gap) {
                if let held = session.heldQueue {
                    HeldQueue(says: held) {
                        Task { await session.queue(.clear) }
                    } send: {
                        Task { await session.queue(.resume) }
                    }
                    .composerGlass(.queue, in: block)
                    .disabled(!sends)
                }
                row
            }
        }
        .animation(Self.grows, value: dictation.stage)
        .animation(Self.grows, value: session.draft)
        .animation(Self.grows, value: session.isWorking)
        .animation(Self.grows, value: session.heldQueue)
        .padding(.horizontal, Metrics.Composer.side)
        .padding(.bottom, Metrics.Composer.bottom)
        .attaches(from: $attaching, to: $session.draft.photos)
        .sheet(isPresented: $panel.open) {
            PanelSheet(session: session, provider: provider, panel: panel, keyboard: keyboard)
                .attaches(from: $panel.attaching, to: $session.draft.photos) { panel.close() }
        }
        .dictationFelt(dictation.stage)
        .dictationFailed($dictation.failure)
        .onChange(of: focused.wrappedValue) { _, typing in
            if typing { panel.close() }
        }
        .onChange(of: active) { _, active in
            if !active { leave() }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { phone.writeDrafts() }
            if phase == .background { dictation.pause() }
        }
        .onAppear {
            if typing { focused.wrappedValue = true }
        }
        .onDisappear {
            leave()
            phone.writeDrafts()
        }
    }

    private var row: some View {
        ComposerRow(
            session: session,
            dictation: dictation,
            provider: provider,
            focused: focused,
            panelOpen: panel.open,
            canSend: canSend,
            sending: sending,
            block: block,
            togglePanel: togglePanel,
            takePhoto: {
                if panel.open { panel.attaching = .camera } else { attaching = .camera }
            },
            send: send,
            write: write
        )
    }

    /// Opens the panel in the keyboard's place, or brings the keyboard back in the panel's.
    private func togglePanel() {
        if panel.open {
            focused.wrappedValue = true
        } else {
            panel.show(over: focused.wrappedValue ? keyboard : 0)
            focused.wrappedValue = false
        }
    }

    private func send() {
        sending = true
        let written = session.draft
        Task {
            if await session.send(written.text, files: written.photos) {
                session.draft = Draft()
                Outbox.forget(written.photos)
                onSend()
            }
            sending = false
        }
    }

    /// Has what was said written after what's there.
    private func write() {
        let session = session
        dictation.finish { session.draft.say($0) }
    }

    /// Its page isn't shown any more: the panel goes, and what was said so far is written down.
    private func leave() {
        panel.close()
        write()
    }
}
