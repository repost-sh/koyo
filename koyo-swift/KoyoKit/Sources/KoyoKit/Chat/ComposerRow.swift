import KoyoPhone
import KoyoWire
import SwiftUI

/// The composer's row, whose field is one piece of glass that stays: the round buttons beside it
/// pull out of it and melt back into it. While the person writes, `+`, the camera until something's
/// written, and the last button leave the field the room between them. While a finger holds the mic
/// the others melt into the field, which says what the finger does; and once the recorder is locked
/// the field rises over the buttons that say what's done with what it heard: dropped, paused and
/// gone on with, or written down.
struct ComposerRow: View {
    @Bindable var session: ChatSession
    let dictation: Dictation
    let provider: Provider?
    let focused: FocusState<Bool>.Binding
    /// Whether the panel is open, whose place `+` then says the keyboard takes.
    let panelOpen: Bool
    let canSend: Bool
    /// Whether the message is on its way.
    let sending: Bool
    let block: Namespace.ID
    let togglePanel: () -> Void
    let takePhoto: () -> Void
    let send: () -> Void
    /// Has what was said written down.
    let write: () -> Void
    @Environment(\.palette) private var palette

    /// What the last button is for now.
    private enum Last: Hashable {
        case mic, insert, send, stop
    }

    private var last: Last {
        if dictation.stage.isLocked { return .insert }
        if dictation.stage != .idle { return .mic }
        if !session.draft.isEmpty { return .send }
        return session.isWorking ? .stop : .mic
    }

    var body: some View {
        let stage = dictation.stage
        let button = Metrics.Composer.control + Metrics.Composer.gap
        ZStack(alignment: .bottom) {
            ComposerField(
                session: session,
                dictation: dictation,
                says: says,
                sending: sending,
                focused: focused
            )
            .composerGlass(
                .field,
                in: block,
                shape: .rect(
                    cornerRadius: ComposerField.corners(stage),
                    style: .continuous
                )
            )
            .padding(.leading, stage.showsRecorder ? 0 : button)
            .padding(.trailing, stage.isLocked ? 0 : showsCamera ? 2 * button : button)
            .padding(
                .bottom,
                stage.isLocked ? Metrics.Composer.control + Metrics.Recorder.heardGap : 0
            )
            HStack(spacing: Metrics.Composer.gap) {
                if stage.isLocked {
                    discard
                    Spacer()
                    pause
                } else if !stage.isHeld {
                    plus
                }
                Spacer()
                if showsCamera { camera }
                lastButton
            }
        }
    }

    private var showsCamera: Bool {
        session.draft.isEmpty && !dictation.stage.showsRecorder
    }

    /// What the field says while nothing's written.
    private var says: String {
        guard dictation.stage == .writing else { return Words.ask(provider) }
        return dictation.fetching ? Words.fetchingLanguage : Words.transcribing
    }

    private var plus: some View {
        Button(action: togglePanel) {
            Image(systemName: panelOpen ? "keyboard" : "plus")
                .font(panelOpen ? Metrics.Composer.glyph : Metrics.Composer.plus)
                .contentTransition(.symbolEffect(.replace))
                .composerButton()
        }
        .buttonStyle(.plain)
        .composerGlass(.leading, in: block)
        .accessibilityLabel(panelOpen ? Words.showKeyboard : Words.panel)
        .accessibilityIdentifier("composer-plus")
    }

    private var camera: some View {
        Button(action: takePhoto) {
            Image(systemName: "camera")
                .font(Metrics.Composer.glyph)
                .composerButton()
        }
        .buttonStyle(.plain)
        .composerGlass(.camera, in: block)
        .disabled(!Attaching.camera.isOffered)
        .accessibilityLabel(Words.camera)
        .accessibilityIdentifier("composer-camera")
    }

    private var discard: some View {
        Button {
            dictation.discard()
        } label: {
            Image(systemName: "trash")
                .font(Metrics.Composer.glyph)
                .foregroundStyle(palette.failed)
                .composerButton()
        }
        .buttonStyle(.plain)
        .composerGlass(.leading, in: block, tint: palette.failed.opacity(0.25))
        .accessibilityLabel(Words.discardRecording)
        .accessibilityIdentifier("dictation-discard")
    }

    private var pause: some View {
        let paused = dictation.stage == .paused
        return Button {
            if paused { dictation.resume() } else { dictation.pause() }
        } label: {
            Image(systemName: paused ? "mic.fill" : "pause.fill")
                .font(Metrics.Composer.glyph)
                .foregroundStyle(paused ? palette.failed : palette.text)
                .contentTransition(.symbolEffect(.replace))
                .composerButton()
        }
        .buttonStyle(.plain)
        .composerGlass(.pause, in: block)
        .accessibilityLabel(paused ? Words.resumeRecording : Words.pauseRecording)
        .accessibilityIdentifier("dictation-pause")
    }

    /// What there is to do now: with something to send, send it, queued after the turn while one
    /// works; with nothing, stop the turn working, if one is, and else say a message, which is
    /// written down once the recorder is locked and the person done.
    private var lastButton: some View {
        let dimmed = dictation.stage.isHeld || last == .send && !canSend
        return Group {
            switch last {
            case .mic:
                MicButton(dictation: dictation, write: write)
            case .insert:
                filled("checkmark", says: Words.insertRecording, action: write)
                    .accessibilityIdentifier("dictation-insert")
            case .send:
                filled(
                    session.isWorking ? "text.line.last.and.arrowtriangle.forward" : "arrow.up",
                    font: session.isWorking ? Metrics.Composer.queue : Metrics.Composer.send,
                    says: Words.send,
                    action: send
                )
                .disabled(!canSend)
            case .stop:
                filled("stop.fill", says: Words.stop) {
                    Task { await session.stop() }
                }
            }
        }
        .composerGlass(.last, in: block, tint: palette.accent.opacity(dimmed ? 0.35 : 1))
        .overlay(alignment: .bottom) {
            if dictation.stage.isHeld {
                LockTrack(dictation: dictation, block: block)
            }
        }
    }

    /// A button for the row's last place, whose glass is the accent.
    private func filled(
        _ symbol: String,
        font: Font = Metrics.Composer.send,
        says: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(font)
                .foregroundStyle(palette.onAccent)
                .composerButton()
        }
        .buttonStyle(.plain)
        .accessibilityLabel(says)
    }
}
