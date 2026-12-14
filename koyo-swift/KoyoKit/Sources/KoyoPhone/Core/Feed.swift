import Foundation
import KoyoPhoneCore
import KoyoWire
import os

/// What the core's feed thread hands the app, read there so the main thread only applies it.
enum Delivery: Sendable {
    case update(Update)
    /// The newest screen of each terminal that changed since the last delivery.
    case frames([TerminalFrame])
}

/// Reads what the core hands the app on its feed thread and passes it to the main queue: each
/// JSON update in order, and of the screens that came since the main queue last took them, the
/// newest of each terminal, so a busy terminal never queues up more than one. Each screen is read
/// here as it comes, over the one before it, since a frame carries only the rows that changed.
final class Feed: Sendable {
    private struct Pending {
        var frames: [TerminalKey: TerminalFrame] = [:]
        var order: [TerminalKey] = []
        var scheduled = false
    }

    private let deliver: @MainActor @Sendable (Delivery) -> Void
    private let pending = OSAllocatedUnfairLock(initialState: Pending())
    /// Each terminal's screen as the frames so far read, by host and terminal.
    private let screens = OSAllocatedUnfairLock(initialState: [TerminalKey: TerminalFrame]())
    private static let log = Diagnostics.logger("feed")

    init(deliver: @escaping @MainActor @Sendable (Delivery) -> Void) {
        self.deliver = deliver
    }

    func take(kind: UInt32, bytes: Data) {
        switch Int32(kind) {
        case KOYO_PHONE_UPDATE_JSON:
            do {
                let update = try JSONDecoder().decode(Update.self, from: bytes)
                let deliver = deliver
                DispatchQueue.main.async { MainActor.assumeIsolated { deliver(.update(update)) } }
            } catch {
                Self.log.error(
                    "an update didn't read: \(String(describing: error), privacy: .public)"
                )
            }
        case KOYO_PHONE_UPDATE_FRAME:
            do {
                let frame = try screens.withLock { screens in
                    let frame = try TerminalFrame(packed: bytes) { host, terminal in
                        screens[TerminalKey(host: host, terminal: terminal)]
                    }
                    screens[frame.key] = frame
                    return frame
                }
                TerminalSignposts.arrived(frame, bytes: bytes.count)
                schedule(frame)
            } catch {
                Self.log.error(
                    "a screen didn't read: \(String(describing: error), privacy: .public)"
                )
            }
        default:
            Self.log.error("an update of kind \(kind) this build doesn't know")
        }
    }

    private func schedule(_ frame: TerminalFrame) {
        let first = pending.withLock { pending in
            if pending.frames.updateValue(frame, forKey: frame.key) == nil {
                pending.order.append(frame.key)
            }
            defer { pending.scheduled = true }
            return !pending.scheduled
        }
        guard first else { return }
        let deliver = deliver
        let pending = pending
        DispatchQueue.main.async {
            let frames = pending.withLock { pending in
                defer { pending = Pending() }
                return pending.order.compactMap { pending.frames[$0] }
            }
            MainActor.assumeIsolated { deliver(.frames(frames)) }
        }
    }
}

/// The callback the core calls on its feed thread: the bytes are good only during the call,
/// so they're copied before anything else.
let feedCallback: koyo_phone_updated = { context, kind, bytes, len in
    guard let context, let bytes else { return }
    let feed = Unmanaged<Feed>.fromOpaque(context).takeUnretainedValue()
    feed.take(kind: kind, bytes: Data(bytes: bytes, count: len))
}
