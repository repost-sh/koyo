import AVFAudio
import CoreGraphics
import Foundation
import KoyoPhone
import Observation
import os

/// A message said rather than typed: what the person says is recorded, written down by the phone,
/// and put after what the composer holds, never sent. A finger on the mic records from the moment
/// it's down. Held, it writes what it heard as the finger lifts, drops it as the finger slides to
/// the leading side, and stays on once it has slid up to the lock, whether it lifts or not: the
/// recorder is locked, its own buttons then saying what's done. A finger that only taps the mic
/// locks it too.
@MainActor
@Observable
final class Dictation {
    enum Stage: Hashable, Sendable {
        case idle
        /// A finger came down on the mic, and may be a tap yet.
        case pressed
        /// A finger holds the mic.
        case held
        /// The finger that held the mic got to the lock, which shows it caught for a moment.
        case locking
        /// It records with no finger on it.
        case locked
        case paused
        /// It's over, and what was said is being written down.
        case writing

        /// Whether it has a recording that's not over.
        var records: Bool { self != .idle && self != .writing }

        /// Whether what a finger that holds the mic can do shows.
        var isHeld: Bool { self == .held || self == .locking }

        /// Whether the recorder's own buttons show.
        var isLocked: Bool { self == .locked || self == .paused }

        /// Whether the recorder shows in the place of what's written.
        var showsRecorder: Bool { isHeld || isLocked }
    }

    /// How long a finger is down before it holds the mic rather than taps it.
    static let tap: Duration = .milliseconds(200)
    /// How long the lock shows it caught before what a finger could do goes.
    static let catches: Duration = .milliseconds(350)
    /// How many of its levels are kept: more than the widest screen has room for.
    private static let shown = 256

    private(set) var stage = Stage.idle
    /// How far the finger that holds the mic slid, to the leading side and up; as it was left once
    /// it's off, for what goes along with it to go from there.
    private(set) var slid = CGSize.zero
    /// How loud what it heard last is, the newest last, as much as the widest screen shows, and for
    /// how long it has heard.
    private(set) var levels: [Level] = []
    private(set) var seconds: TimeInterval = 0
    /// Whether the phone downloads what the person's language takes, as it does the first time.
    private(set) var fetching = false
    /// Why nothing was written down the last time.
    var failure: DictationFailure?

    @ObservationIgnored private let ear: any Ear
    @ObservationIgnored private let writer: any Writer
    /// A wait of the given length from now, by the dictation's clock.
    @ObservationIgnored private let wait: (Duration) -> @Sendable () async throws -> Void
    /// Writes down what's recorded now, and once that's over puts it where `put` does.
    @ObservationIgnored private(set) var writing: Task<Void, Never>?
    @ObservationIgnored private var put: ((String) -> Void)?
    /// Takes the finger to hold the mic once it's down longer than a tap, and the recorder to be
    /// locked once the lock has shown it caught.
    @ObservationIgnored private(set) var turning: Task<Void, Never>?
    /// What was last asked of the microphone, which each next thing waits for.
    @ObservationIgnored private(set) var asked: Task<Void, Never>?

    init(ear: any Ear, writer: any Writer, clock: some Clock<Duration>) {
        self.ear = ear
        self.writer = writer
        wait = { duration in
            let deadline = clock.now.advanced(by: duration)
            return { try await clock.sleep(until: deadline, tolerance: nil) }
        }
    }

    /// One that records with the phone's microphone and is written down by Apple's dictation.
    convenience init() {
        self.init(ear: Microphone(), writer: Scribe(), clock: ContinuousClock())
    }

    /// A finger came down on the mic. The first time ever, the system asks for the microphone,
    /// which takes the finger off, and the next press records.
    func press() {
        guard stage == .idle else { return }
        switch ear.access {
        case .granted: begin()
        case .undetermined: then { [ear] in await ear.ask() }
        default: failure = .microphoneOff
        }
    }

    /// The finger on the mic slid `by` from where it came down.
    func slide(by: CGSize) {
        guard stage == .pressed || stage == .held else { return }
        slid = CGSize(width: min(0, by.width), height: min(0, by.height))
        if -slid.width >= Metrics.Recorder.cancel {
            discard()
        } else if -slid.height >= Metrics.Recorder.lock {
            slid = CGSize(width: 0, height: -Metrics.Recorder.lock)
            stage = .locking
            turns(from: .locking, after: Self.catches) { $0.lock() }
        }
    }

    /// Stays on with no finger on the mic.
    func lock() {
        guard stage == .pressed || stage.isHeld else { return }
        stage = .locked
    }

    func pause() {
        lock()
        guard stage == .locked else { return }
        stage = .paused
        then { [ear] in await ear.pause() }
    }

    func resume() {
        guard stage == .paused else { return }
        stage = .locked
        then { [self] in
            do { try await ear.resume() } catch { fail(error) }
        }
    }

    /// Drops what it recorded.
    func discard() {
        guard stage.records else { return }
        reset()
        end()
    }

    /// The person is done: what they said goes where `put` puts it, once it's written down.
    func finish(put: @escaping (String) -> Void) {
        guard stage.records else { return }
        stage = .writing
        self.put = put
        then { [ear] in await ear.stop() }
    }

    private func begin() {
        failure = nil
        slid = .zero
        levels = []
        seconds = 0
        stage = .pressed
        turns(from: .pressed, after: Self.tap) { $0.stage = .held }
        then { [self] in
            guard stage != .idle else { return }
            do {
                record(try await ear.listen())
            } catch {
                fail(error)
            }
        }
    }

    /// Has `recording` written down as it goes, and follows how loud it is and whether something
    /// takes the microphone, which it then waits for the person to go on with.
    private func record(_ recording: Recording) {
        writing = Task {
            do {
                let said = try await writer.text(of: recording.sound) {
                    await self.fetches($0)
                }
                guard !Task.isCancelled else { return }
                let put = put
                reset()
                put?(said)
            } catch {
                if !Task.isCancelled { fail(error) }
            }
        }
        Task { [weak self] in
            for await level in recording.levels { self?.hears(level) }
        }
        Task { [weak self] in
            for await _ in recording.taken { self?.pause() }
        }
    }

    /// Ends what's recorded now, with nothing written down.
    private func end() {
        then { [self] in
            writing?.cancel()
            await ear.stop()
        }
    }

    /// Does `next` once `duration` has passed, if it's still at `stage` then.
    private func turns(
        from stage: Stage,
        after duration: Duration,
        next: @escaping @MainActor (Dictation) -> Void
    ) {
        let passes = wait(duration)
        turning?.cancel()
        turning = Task { [weak self] in
            guard (try? await passes()) != nil, let self, self.stage == stage else { return }
            next(self)
        }
    }

    /// Does `next` once what was asked of the microphone before is done.
    private func then(_ next: @escaping @MainActor () async -> Void) {
        let before = asked
        asked = Task {
            await before?.value
            await next()
        }
    }

    private func hears(_ level: Level) {
        guard stage.records else { return }
        levels = levels.suffix(Self.shown - 1) + [level]
        seconds += level.seconds
    }

    private func fetches(_ now: Bool) {
        fetching = now
    }

    private func fail(_ error: any Error) {
        Self.log.error("a dictation: \(String(describing: error), privacy: .public)")
        reset()
        failure = error as? DictationFailure ?? .failed
        end()
    }

    private func reset() {
        stage = .idle
        fetching = false
        put = nil
    }

    private static let log = Diagnostics.logger("dictation")
}
