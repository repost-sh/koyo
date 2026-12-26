import KoyoPhone
import KoyoWire
import SwiftUI

/// A message waiting its turn, as the Mac's timeline shows it (`chat/queued.rs`): its bubble
/// dashed, as it hasn't been said yet. A long touch on it opens, where it stands, what can be done
/// with it, which the Mac writes under it: steered into the turn that works, or sent now while
/// none does, changed, or taken off the queue. The menu leaves the keyboard and the timeline as
/// they are, so nothing moves under the finger on its way to an action; a tap on it is the
/// timeline's, as anywhere on it. It's changed where it shows, leaving what's being written in the
/// composer alone, the keyboard its own while it is, with Cancel and Save under it.
struct QueuedMessage: View {
    @Environment(\.palette) private var palette
    let run: Run
    let session: ChatSession
    @FocusState private var writing: Bool

    /// The change being made to it, while one is.
    private var edit: QueuedEdit? {
        session.queuedEdit.flatMap { $0.run == run.id ? $0 : nil }
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 0) {
            Group {
                if edit != nil {
                    bubble
                } else {
                    Menu {
                        actions
                    } label: {
                        bubble
                    } primaryAction: {
                    }
                    .menuStyle(.button)
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("queued-message")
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

    /// Its bubble: what it says, or, while it's changed, the field it's changed in.
    private var bubble: some View {
        MessageBubble(
            attachments: run.prompt.attachments,
            session: session,
            waits: true,
            tail: false
        ) {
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
                Text(run.prompt.text).foregroundStyle(palette.muted)
            }
        }
    }

    /// What can be done with it: steered or sent now, changed, or taken off the queue.
    @ViewBuilder private var actions: some View {
        Button(session.isWorking ? Words.steer : Words.sendNow, systemImage: "arrow.up") {
            Task { await session.queue(.sendNow(run: run.id)) }
        }
        Button(Words.edit, systemImage: "pencil") { session.edit(queued: run) }
        Button(Words.remove, systemImage: "trash", role: .destructive) {
            Task { await session.queue(.remove(run: run.id)) }
        }
    }
}
