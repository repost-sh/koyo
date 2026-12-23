@preconcurrency import AVFoundation

/// A piece of what was heard, handed on whole by the thread that filled it and only read since.
struct Heard: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer
}

/// How loud a piece of what was heard is, from 0, silence, to 1, and how long it lasts.
struct Level: Hashable, Sendable {
    let loudness: Double
    let seconds: TimeInterval
}

/// What a recording hears as it goes, each ending as it stops: the sound, for what writes it down;
/// how loud it is, for the screen; and each time something else takes the microphone, a call or a
/// headset coming on or off.
struct Recording: Sendable {
    let sound: AsyncStream<Heard>
    let levels: AsyncStream<Level>
    let taken: AsyncStream<Void>
}

/// What a dictation records with: the phone's microphone, `Microphone`.
protocol Ear: Sendable {
    /// Whether the person lets the app hear them.
    nonisolated var access: AVAudioApplication.recordPermission { get }
    /// Has the system ask the person for the microphone.
    func ask() async
    func listen() async throws -> Recording
    /// Hears nothing until `resume`, the recording going on.
    func pause() async
    func resume() async throws
    /// Ends the recording.
    func stop() async
}

/// What writes a dictation down: Apple's own dictation, `Scribe`.
protocol Writer: Sendable {
    /// What's said in `sound`, once it has ended. `fetching` hears whether what the person's
    /// language takes is being downloaded, as it is the first time.
    func text(
        of sound: AsyncStream<Heard>,
        fetching: @escaping @Sendable (Bool) async -> Void
    ) async throws -> String
}

/// Why nothing was written down of what was said.
enum DictationFailure: Error, Hashable, Sendable {
    /// The person doesn't let the app hear them.
    case microphoneOff
    /// Apple's dictation writes down none of the phone's languages.
    case noLanguage
    /// What the language takes couldn't be downloaded.
    case noDownload
    case failed
}
