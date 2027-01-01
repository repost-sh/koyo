import Foundation

/// What a chat's composer says: its buttons, its recorder's, and the panel's its `+` opens.
extension Words {
    /// The `+`, which opens what's attached and what the chat is set to.
    static let panel = "Attachments and model"
    static let fast = "Fast"
    static let contextWindow = "Context"
    static let permissions = "Permissions"
    /// What a chat's effort is while it's left to its agent.
    static let agentsChoice = "Default"

    /// A context window size as a person reads it: "256K", "500K", "1M".
    static func contextWindow(_ tokens: Int) -> String {
        if tokens >= 1_000_000, tokens.isMultiple(of: 1_000_000) {
            return "\(tokens / 1_000_000)M"
        }
        if tokens >= 1_000 {
            return "\(tokens / 1_000)K"
        }
        return "\(tokens)"
    }

    static let dictate = "Dictate"
    static let dictateHint = "Hold to record, or tap to record without holding"
    static let slideToCancel = "Slide to cancel"
    static let discardRecording = "Discard recording"
    static let pauseRecording = "Pause recording"
    static let resumeRecording = "Resume recording"
    static let insertRecording = "Insert as text"
    /// What the field says while what was said is written down, and the first time, while the
    /// phone downloads what its language takes.
    static let transcribing = "Transcribing"
    static let fetchingLanguage = "Downloading your language"

    static let openSettings = "Open Settings"

    /// How long a recording has gone on: "0:07", "12:40".
    static func recorded(_ seconds: TimeInterval) -> String {
        Duration.seconds(seconds.rounded(.down)).formatted(.time(pattern: .minuteSecond))
    }

    /// What's said when nothing was written down, and what the person can do about it.
    static func failed(_ failure: DictationFailure) -> Confirmation {
        switch failure {
        case .microphoneOff:
            Confirmation(
                question: "Koyo can't hear you",
                detail: "Turn on Microphone for Koyo in Settings to dictate a message."
            )
        case .noLanguage:
            Confirmation(
                question: "Your language can't be dictated",
                detail: "iOS has no dictation for any of this iPhone's languages."
            )
        case .noDownload:
            Confirmation(
                question: "Your language wasn't downloaded",
                detail:
                    "The first dictation downloads your language. Connect to the internet and try again."
            )
        case .failed:
            Confirmation(
                question: "Nothing was transcribed",
                detail: "The recording couldn't be turned into text. Try again."
            )
        }
    }

    static let cameraOff = Confirmation(
        question: "Koyo can't use the camera",
        detail: "Turn on Camera for Koyo in Settings to take a photo."
    )
}
