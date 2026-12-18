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
            .contextMenu {
                if edit == nil {
                    Button(
                        session.isWorking ? Words.steer : Words.sendNow,
                        systemImage: "arrow.up"
                    ) {
                        Task { await session.queue(.sendNow(run: run.id)) }
                    }
                    Button(Words.edit, systemImage: "pencil") { session.edit(queued: run) }
                    Button(Words.remove, systemImage: "trash", role: .destructive) {
                        Task { await session.queue(.remove(run: run.id)) }
                    }
                }
            }
            .messagePlaced()
            if let edit {
                HStack {
                    Button(Words.cancel) { session.cancelQueuedEdit() }
                        .buttonStyle(.glass)
                    Button(Words.save) { Task { await session.saveQueuedEdit() } }
                        .buttonStyle(.glassProminent)
                        .disabled(!edit.canSave)
                }
                .controlSize(.small)
                .padding(.top, 8)
            }
        }
        .onChange(of: edit != nil) { _, changing in
            writing = changing
        }
    }
}
