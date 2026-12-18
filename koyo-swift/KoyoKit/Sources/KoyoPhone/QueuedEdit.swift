import KoyoWire

/// A message waiting its turn, being changed where it shows, as the Mac changes one
/// (`chat/queued.rs`): what's being written in the composer stays as it is.
package struct QueuedEdit: Hashable, Sendable {
    /// The run that waits to send it.
    package let run: String
    /// What it says and sends until this is saved.
    let said: Prompt
    /// What it's being changed to say.
    package var text: String

    init(_ run: Run) {
        self.run = run.id
        said = run.prompt
        text = run.prompt.text
    }

    /// Whether what's written is something to say: without words a message only goes if it
    /// sends files.
    package var canSave: Bool { !text.isEmpty || !said.attachments.isEmpty }

    /// Whether it's written to say something else than it says.
    var isChanged: Bool { text != said.text }
}
