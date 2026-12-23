import KoyoPhone
import KoyoWire
import SwiftUI

/// The composer's field: the photos and files attached, while there are any, and under them the
/// text, one line that grows with what's written up to eight, then scrolls. While a message is said
/// instead, what's heard of it stands in its place (`HoldBar`, `HeardBar`), and the text stays
/// under it, unseen, for the field to keep the keyboard. The light of a chat at work goes round its
/// edge.
struct ComposerField: View {
    @Bindable var session: ChatSession
    let dictation: Dictation
    /// What it says while nothing's written.
    let says: String
    let focused: FocusState<Bool>.Binding

    var body: some View {
        let stage = dictation.stage
        let writes = !stage.showsRecorder
        ZStack {
            written
                .frame(height: writes ? nil : Metrics.Composer.control, alignment: .bottom)
                .opacity(writes ? 1 : 0)
                .accessibilityHidden(!writes)
            if stage.isHeld {
                HoldBar(dictation: dictation)
            } else if stage.isLocked {
                HeardBar(dictation: dictation)
            }
        }
        .contentShape(.rect)
        .onTapGesture { if writes { focused.wrappedValue = true } }
        .overlay {
            ComposerActivity(
                working: session.atWork,
                cornerRadius: Self.corners(stage)
            )
        }
    }

    /// How round it is: as a line of text, or what's heard, is at its ends.
    static func corners(_ stage: Dictation.Stage) -> CGFloat {
        (stage.isLocked ? Metrics.Recorder.heard : Metrics.Composer.control) / 2
    }

    private var written: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !session.draft.photos.isEmpty {
                AttachedFiles(files: session.draft.photos)
                    .padding(.top, Metrics.Composer.textEdge)
            }
            TextField(says, text: $session.draft.text, axis: .vertical)
                .lineLimit(1...8)
                .focused(focused)
                .padding(.vertical, Metrics.Composer.textEdge)
                .padding(.horizontal, Metrics.Composer.textSide)
                .accessibilityIdentifier("composer")
        }
        .frame(minHeight: Metrics.Composer.control)
    }
}

/// What's attached to the message, a capsule each, side by side.
private struct AttachedFiles: View {
    let files: [FileToSend]
    @Environment(\.palette) private var palette

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(files, id: \.path) { file in
                    Label(file.name, systemImage: file.symbol)
                        .font(.caption)
                        .fixedSize()
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(palette.text.opacity(0.1), in: .capsule)
                }
            }
            .padding(.horizontal, Metrics.Composer.textEdge)
        }
        .scrollIndicators(.hidden)
    }
}
