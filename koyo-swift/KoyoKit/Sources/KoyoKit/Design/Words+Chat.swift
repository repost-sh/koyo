import Foundation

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
    /// Which of a chat's pictures the one open is.
    static func picture(_ at: Int, of count: Int) -> String { "\(at) of \(count)" }
    /// When a message was said: its time of day, as the phone's clock says it.
    static func said(at time: Date) -> String {
        time.formatted(date: .omitted, time: .shortened)
    }
    static let media = "Media"
    static let share = "Share"
    /// Has a picture join the message being written.
    static let includeInMessage = "Include in Message"
    /// When a picture was made, as Photos says it: its day and time, with the year of another one.
    static func pictureTime(_ kept: Date) -> String {
        let now = Calendar.current.isDate(kept, equalTo: .now, toGranularity: .year)
        let day = Date.FormatStyle().day().month(.wide)
        return
            "\(kept.formatted(now ? day : day.year()))  \(said(at: kept))"
    }
    static let noPictures = "No images yet"
    /// What stands in the place of a picture that can't be read from its host.
    static let pictureUnread = "This picture couldn't be read"
    /// A task of a list in an agent's markdown, whose box isn't ticked.
    static let notDone = "Not done"
    /// Settings' chat section, and its verbosity, with what the Mac says of it.
    static let chat = "Chat"
    static let verbosity = "Verbosity"
    static let verbosityAbout =
        "How much of the agent's work shows in a chat. Normal shows it as Claude Code does: each change's diff, the end of what each command printed, the to-dos. What the agent said always shows, and a touch opens or closes any step."

    /// What's done with one message waiting in a chat's queue, in its bubble's menu as the Mac
    /// says it under its own: sent into the turn that works, or sent now while none does, or
    /// changed, which Save keeps.
    static let steer = "Steer"
    static let sendNow = "Send now"
    static let edit = "Edit"
    static let save = "Save"
    /// What takes the messages a chat's queue holds off it.
    static let clear = "Clear"
    /// What the Send that lets them go says aloud, which the composer's own Send doesn't.
    static let sendQueued = "Send queued messages"

    /// How a command that failed ended.
    static func exited(_ code: Int) -> String {
        "Exited with \(code)"
    }

    /// How long what a live run works on has taken, after its line: "· 41s", "· 1m 3s".
    static func taken(seconds: Int) -> String {
        let taken = Duration.seconds(seconds).formatted(
            .units(allowed: [.hours, .minutes, .seconds], width: .narrow, maximumUnitCount: 2)
        )
        return "· \(taken)"
    }
}
