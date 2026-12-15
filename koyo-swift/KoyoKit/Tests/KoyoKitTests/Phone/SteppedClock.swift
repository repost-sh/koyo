import Synchronization

/// A clock whose time moves only as a test steps it (`advance`), so what waits on it wakes when
/// the test says and never because the machine was slow: a sleep wakes once the time reaches its
/// deadline, at once when it already has, and ends cancelled when its task is.
final class SteppedClock: Clock {
    struct Instant: InstantProtocol {
        let offset: Duration

        func advanced(by duration: Duration) -> Instant {
            Instant(offset: offset + duration)
        }

        func duration(to other: Instant) -> Duration {
            other.offset - offset
        }

        static func < (left: Instant, right: Instant) -> Bool {
            left.offset < right.offset
        }
    }

    /// The time now, and each sleep waiting for its deadline, by the number it was given.
    private struct State {
        var now = Instant(offset: .zero)
        var sleeping: [Int: (deadline: Instant, wake: CheckedContinuation<Void, any Error>)] = [:]
        var cancelled: Set<Int> = []
        var next = 0
    }

    private let state = Mutex(State())

    var now: Instant { state.withLock { $0.now } }

    var minimumResolution: Duration { .zero }

    func sleep(until deadline: Instant, tolerance: Duration?) async throws {
        let sleep = state.withLock { state in
            state.next += 1
            return state.next
        }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { wake in
                let woken = state.withLock { state -> Result<Void, any Error>? in
                    if state.cancelled.remove(sleep) != nil { return .failure(CancellationError()) }
                    if deadline <= state.now { return .success(()) }
                    state.sleeping[sleep] = (deadline, wake)
                    return nil
                }
                if let woken { wake.resume(with: woken) }
            }
        } onCancel: {
            let waiting = state.withLock { state in
                guard let waiting = state.sleeping.removeValue(forKey: sleep) else {
                    state.cancelled.insert(sleep)
                    return CheckedContinuation<Void, any Error>?.none
                }
                return waiting.wake
            }
            waiting?.resume(throwing: CancellationError())
        }
    }

    /// Moves the time on by `duration`, waking every sleep whose deadline it reaches.
    func advance(by duration: Duration) {
        let woken = state.withLock { state in
            state.now = state.now.advanced(by: duration)
            let due = state.sleeping.filter { $0.value.deadline <= state.now }
            for sleep in due.keys { state.sleeping[sleep] = nil }
            return due.values.map(\.wake)
        }
        for wake in woken { wake.resume() }
    }
}
