import AVFoundation
import Testing

@testable import KoyoKit

/// A message said rather than typed: what a finger on the mic does with what's heard, and what
/// comes of it.
@MainActor
struct DictationTests {
    private let clock = SteppedClock()

    /// A microphone that hears nothing of its own, which says whether it's on.
    private actor StandIn: Ear {
        nonisolated let access: AVAudioApplication.recordPermission
        private(set) var hears = false
        private(set) var asked = false
        private var sound: AsyncStream<Heard>.Continuation?
        private var taken: AsyncStream<Void>.Continuation?

        init(_ access: AVAudioApplication.recordPermission = .granted) {
            self.access = access
        }

        func ask() { asked = true }

        func listen() -> Recording {
            let (sound, toSound) = AsyncStream.makeStream(of: Heard.self)
            let (levels, toLevels) = AsyncStream.makeStream(of: Level.self)
            let (taken, toTaken) = AsyncStream.makeStream(of: Void.self)
            self.sound = toSound
            self.taken = toTaken
            toLevels.finish()
            hears = true
            return Recording(sound: sound, levels: levels, taken: taken)
        }

        /// Something else takes it, as a call does.
        func lose() { taken?.yield() }

        func pause() { hears = false }
        func resume() { hears = true }

        func stop() {
            hears = false
            sound?.finish()
            taken?.finish()
        }
    }

    /// Writes the same words down each time, once what it hears is over, or fails.
    private struct Clerk: Writer {
        var failure: DictationFailure?

        func text(
            of sound: AsyncStream<Heard>,
            fetching: @escaping @Sendable (Bool) async -> Void
        ) async throws -> String {
            if let failure { throw failure }
            for await _ in sound {}
            return "Run the tests."
        }
    }

    /// What was put in the message.
    private final class Message {
        var said: [String] = []
    }

    private let message = Message()

    private func dictation(_ ear: StandIn, _ clerk: Clerk = Clerk()) -> Dictation {
        Dictation(ear: ear, writer: clerk, clock: clock)
    }

    /// A finger down on the mic for longer than a tap.
    private func hold(_ dictation: Dictation) async {
        dictation.press()
        await dictation.asked?.value
        clock.advance(by: Dictation.tap)
        await dictation.turning?.value
    }

    /// Waits until what was said is written down, or dropped.
    private func over(_ dictation: Dictation) async {
        await dictation.asked?.value
        await dictation.writing?.value
    }

    @Test func aHeldMicWritesWhatWasSaidOnceItsOver() async {
        let ear = StandIn()
        let dictation = dictation(ear)
        await hold(dictation)
        #expect(dictation.stage == .held)
        #expect(await ear.hears)
        dictation.finish { message.said.append($0) }
        #expect(dictation.stage == .writing)
        await over(dictation)
        #expect(message.said == ["Run the tests."])
        #expect(dictation.stage == .idle)
        #expect(await !ear.hears)
    }

    @Test func slidToTheLeadingSideItDropsWhatWasSaid() async {
        let ear = StandIn()
        let dictation = dictation(ear)
        await hold(dictation)
        dictation.slide(by: CGSize(width: -Metrics.Recorder.cancel / 2, height: 0))
        #expect(dictation.stage == .held)
        dictation.slide(by: CGSize(width: -Metrics.Recorder.cancel, height: 0))
        #expect(dictation.stage == .idle)
        dictation.finish { message.said.append($0) }
        await over(dictation)
        #expect(message.said.isEmpty)
        #expect(await !ear.hears)
    }

    /// What's dropped is gone even when the next message is said right after it.
    @Test func aMessageDroppedIsntWrittenWithTheNext() async {
        let ear = StandIn()
        let dictation = dictation(ear)
        await hold(dictation)
        dictation.discard()
        await hold(dictation)
        #expect(dictation.stage == .held)
        dictation.finish { message.said.append($0) }
        await over(dictation)
        #expect(message.said == ["Run the tests."])
    }

    /// Slid up to the lock it's caught at once, the finger still down, and the lock shows so before
    /// the recorder's buttons come.
    @Test func slidToTheLockItStaysOnWithNoFingerAndPausesAndGoesOn() async {
        let ear = StandIn()
        let dictation = dictation(ear)
        await hold(dictation)
        dictation.slide(by: CGSize(width: 0, height: -Metrics.Recorder.lock))
        #expect(dictation.stage == .locking)
        clock.advance(by: Dictation.catches)
        await dictation.turning?.value
        #expect(dictation.stage == .locked)
        dictation.slide(by: CGSize(width: -Metrics.Recorder.cancel, height: 0))
        #expect(dictation.stage == .locked)
        dictation.pause()
        await dictation.asked?.value
        #expect(dictation.stage == .paused)
        #expect(await !ear.hears)
        dictation.resume()
        await dictation.asked?.value
        #expect(dictation.stage == .locked)
        #expect(await ear.hears)
        dictation.finish { message.said.append($0) }
        await over(dictation)
        #expect(message.said == ["Run the tests."])
    }

    /// A tap locks it, and the tap's moment passing later doesn't put a finger back on it.
    @Test func aTapLocksIt() async {
        let dictation = dictation(StandIn())
        dictation.press()
        dictation.lock()
        clock.advance(by: Dictation.tap)
        await dictation.turning?.value
        #expect(dictation.stage == .locked)
    }

    /// A call takes the microphone: the recording waits for the person to go on with it.
    @Test(.timeLimit(.minutes(1)))
    func aRecordingWaitsWhenTheMicrophoneIsTaken() async {
        let ear = StandIn()
        let dictation = dictation(ear)
        await hold(dictation)
        await ear.lose()
        while dictation.stage != .paused { await Task.yield() }
        await dictation.asked?.value
        #expect(await !ear.hears)
    }

    @Test func withoutTheMicrophoneItRecordsNothing() async {
        let unasked = StandIn(.undetermined)
        let first = dictation(unasked)
        first.press()
        await first.asked?.value
        #expect(first.stage == .idle && first.failure == nil)
        #expect(await unasked.asked)
        let denied = dictation(StandIn(.denied))
        denied.press()
        #expect(denied.stage == .idle && denied.failure == .microphoneOff)
    }

    /// What can't be written down is said while the person still talks, not once they're done.
    @Test func aLanguageItCantWriteStopsItAtOnce() async {
        let ear = StandIn()
        let dictation = dictation(ear, Clerk(failure: .noLanguage))
        dictation.press()
        await over(dictation)
        #expect(dictation.stage == .idle && dictation.failure == .noLanguage)
        await dictation.asked?.value
        #expect(await !ear.hears)
    }
}
