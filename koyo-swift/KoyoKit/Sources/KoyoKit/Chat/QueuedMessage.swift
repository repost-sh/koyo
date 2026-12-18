import KoyoPhone
import KoyoWire
import SwiftUI

/// A message waiting its turn, as the Mac's timeline shows it (`chat/queued.rs`): its bubble
/// dashed, as it hasn't been said yet. A long touch on it opens what can be done with it, which
/// the Mac writes under it: steered into the turn that works, or sent now while none does,
/// changed, or taken off the queue. It's changed where it shows, leaving what's being written in
/// the composer alone, the keyboard its own while it is, with Cancel and Save under it.
struct QueuedMessage: View {
    let run: Run
    let session: ChatSession
    @FocusState private var writing: Bool

    /// The change being made to it, while one is.
    private var edit: QueuedEdit? {
        session.queuedEdit.flatMap { $0.run == run.id ? $0 : nil }
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 0) {
            MessageBubble(attachments: run.prompt.attachments, waits: true) {
                if edit != nil {
                    TextField(
                        "",
                        text: Binding {
                            session.queuedEdit?.text ?? ""
                        } set: {
                            session.write(queued: $0)
                        },
                        axis: .vertical
                    )
                    .lineLimit(1...12)
                    .focused($writing)
                    .accessibilityLabel(Words.edit)
                    .accessibilityIdentifier("queued-edit")
                } else if !run.prompt.text.isEmpty {
                    Text(run.prompt.text).foregroundStyle(Palette.muted)
                }
            }
            .contentShape(.contextMenuPreview, .messageBubble)
            .contextMenu {
                if edit == nil {
                    Button(
                        session.isWorking ? Words.steer : Words.sendNow,
                        systemImage: "arrow.up"
                    ) {
                        Task { await session.sendNow(queued: run) }
                    }
                    Button(Words.edit, systemImage: "pencil") { session.edit(queued: run) }
                    Button(Words.remove, systemImage: "trash", role: .destructive) {
                        Task { await session.remove(queued: run) }
                    }
                }
            }
            .messagePlaced()
            if let edit {
                HStack(spacing: 0) {
                    word(Words.cancel) { session.cancelQueuedEdit() }
                    word(Words.save) { Task { await session.saveQueuedEdit() } }
                        .disabled(!edit.canSave)
                }
                .padding(.trailing, -Metrics.Chat.wordReach)
            }
        }
        .onChange(of: edit != nil) { _, changing in
            writing = changing
        }
    }

    /// A word under the message that does something, with room around it for a finger.
    private func word(_ says: String, does: @escaping () -> Void) -> some View {
        Button(action: does) {
            Text(says)
                .font(.footnote)
                .foregroundStyle(Palette.muted)
                .padding(Metrics.Chat.wordReach)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}
