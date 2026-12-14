import Foundation
import KoyoWire

/// What a chat's timeline and its settings say, as the Mac's say it (`chat/work.rs`,
/// `chat/message.rs`, `koyo_agent_wire::verbosity`).
extension Words {
    /// What a thought's line says once what it thought shows under it.
    static let thought = "Thought"
    static let declined = "Declined"
    /// What marks a group of work one step of which failed.
    static let failedStep = "A step failed"
    /// A message cut to a few lines, opened and closed again.
    static let showMore = "Show more"
    static let showLess = "Show less"
    /// What takes a chat scrolled away from its end back to it.
    static let scrollToEnd = "Scroll to Bottom"
    /// A task of a list in an agent's markdown, whose box isn't ticked.
    static let notDone = "Not done"
    /// Settings' chat section, and its verbosity, with what the Mac says of it.
    static let chat = "Chat"
    static let verbosity = "Verbosity"
    static let verbosityAbout =
        "How much of the agent's work shows in a chat. Normal shows it as Claude Code does: each change's diff, the end of what each command printed, the to-dos. What the agent said always shows, and a touch opens or closes any step."

    /// How a command that failed ended.
    static func exited(_ code: Int) -> String {
        "Exited with \(code)"
    }

    /// The word that opens the lines of what a tool printed that a preview leaves out.
    static func moreLines(_ hidden: Int) -> String {
        "\(hidden) more lines"
    }

    /// How long what a live run works on has taken, after its line: "· 41s", "· 1m 3s".
    static func taken(seconds: Int) -> String {
        let taken = Duration.seconds(seconds).formatted(
            .units(allowed: [.hours, .minutes, .seconds], width: .narrow, maximumUnitCount: 2)
        )
        return "· \(taken)"
    }

    /// What a verbosity is called, as the Mac's menu calls it.
    static func verbosity(_ preset: VerbosityPreset) -> String {
        switch preset {
        case .quiet: "Quiet"
        case .normal: "Normal"
        case .verbose: "Verbose"
        }
    }
}
