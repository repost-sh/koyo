import Foundation

/// What the app does to a chat's queue (`koyo_phone::QueueAct`), the messages sent while a turn
/// was on, each waiting for a turn of its own.
package enum QueueAct: Encodable, Hashable, Sendable {
    /// Lets it go on, which a stop, a failure or a restart held for a person.
    case resume
    /// Takes every message that waits off it.
    case clear
    /// Sends the message the run `run` waits to send now, whether the queue is held: into the
    /// turn that's on, where its agent takes one, or as a turn of its own with none on.
    case sendNow(run: String)
    /// Takes the message the run `run` waits to send off it.
    case remove(run: String)
    /// The message the run `run` waits to send says `text` now, with the files it sends.
    case edit(run: String, text: String)

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .resume: try encoder.variant("resume")
        case .clear: try encoder.variant("clear")
        case .sendNow(let run): try encoder.variant("send_now", ["run": run])
        case .remove(let run): try encoder.variant("remove", ["run": run])
        case .edit(let run, let text): try encoder.variant("edit", ["run": run, "text": text])
        }
    }
}
