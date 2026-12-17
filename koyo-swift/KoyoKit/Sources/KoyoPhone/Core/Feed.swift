import Foundation
import KoyoPhoneCore
import KoyoWire
import Synchronization
import os

/// What the core's feed thread hands the app, read there so the main thread only applies it.
enum Delivery: Sendable {
    case update(Update)
    /// A full `Update.thread` decoded on the feed thread alongside its raw slim JSON bytes for
    /// zero-reencode disk caching.
    case thread(host: DeviceKey, view: ThreadView, raw: Data)
    /// The newest screen of each terminal that changed since the last delivery.
    case frames([TerminalFrame])
}

/// Reads what the core hands the app on its feed thread and passes it to the main queue: each
/// JSON update in order, the text streaming into open chats' items gathered as it comes until the
/// main queue takes it, and of the screens that came since the main queue last took them, the
/// newest of each terminal, so a busy answer or terminal never queues up more than one delivery.
/// Each screen is read here as it comes, over the one before it, since a frame carries only the
/// rows that changed.
final class Feed: Sendable {
    private struct Pending {
        var frames: [TerminalKey: TerminalFrame] = [:]
        var order: [TerminalKey] = []
        var scheduled = false
    }

    /// The text grown in open chats' items that the main queue is yet to take, in batches it
    /// takes whole, each in its turn among the other updates: text grows into the batch last
    /// handed on until another update comes after it, which closes it, so what grows after that
    /// goes in a batch behind the update, and nothing is ever taken ahead of what it grows.
    private struct Growing {
        var batches: [Int: [Appended]] = [:]
        /// The batch text grows into now, if one is open.
        var open: Int?
        var next = 0
    }

    private let deliver: @MainActor @Sendable (Delivery) -> Void
    private let pending = OSAllocatedUnfairLock(initialState: Pending())
    private let growing = OSAllocatedUnfairLock(initialState: Growing())
    /// Each terminal's screen as the frames so far read, by host and terminal.
    private let screens = Mutex<[TerminalKey: TerminalFrame]>([:])
    private static let log = Diagnostics.logger("feed")

    init(deliver: @escaping @MainActor @Sendable (Delivery) -> Void) {
        self.deliver = deliver
    }

    /// Takes what the core handed: `bytes` are good only during the call, so a screen is read
    /// where they are, and an update from a copy.
    func take(kind: UInt32, bytes: UnsafeRawBufferPointer) {
        switch Int32(kind) {
        case KOYO_PHONE_UPDATE_JSON:
            do {
                let data = Data(bytes)
                let update = try JSONDecoder().decode(Update.self, from: data)
                if case .threadAppended(let grown) = update {
                    grow(grown)
                } else if case .thread(let host, let view) = update {
                    hand(.thread(host: host, view: view, raw: data))
                } else {
                    hand(.update(update))
                }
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

    /// Hands `delivery` on after every update before it, closing the batch text was growing into.
    private func hand(_ delivery: Delivery) {
        growing.withLock { $0.open = nil }
        let deliver = deliver
        DispatchQueue.main.async { MainActor.assumeIsolated { deliver(delivery) } }
    }

    /// Hands on text grown in an item with what else grew since the main queue last took any,
    /// after every update before it: the batch open, or a new one the main queue takes in its
    /// turn. An item's text grown twice in one batch is handed on grown once by both.
    private func grow(_ grown: Appended) {
        let batch: Int? = growing.withLock { growing in
            if let open = growing.open {
                var batch = growing.batches[open] ?? []
                if let same = batch.firstIndex(where: { $0.grows(sameAs: grown) }) {
                    batch[same].text += grown.text
                } else {
                    batch.append(grown)
                }
                growing.batches[open] = batch
                return nil
            }
            let made = growing.next
            growing.next += 1
            growing.open = made
            growing.batches[made] = [grown]
            return made
        }
        guard let batch else { return }
        let deliver = deliver
        let growing = growing
        DispatchQueue.main.async {
            let taken = growing.withLock { growing in
                if growing.open == batch { growing.open = nil }
                return growing.batches.removeValue(forKey: batch) ?? []
            }
            MainActor.assumeIsolated {
                for grown in taken {
                    deliver(.update(.threadAppended(grown)))
                }
            }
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

/// The callback the core calls on its feed thread, with bytes good only during the call.
let feedCallback: koyo_phone_updated = { context, kind, bytes, len in
    guard let context, let bytes else { return }
    let feed = Unmanaged<Feed>.fromOpaque(context).takeUnretainedValue()
    feed.take(kind: kind, bytes: UnsafeRawBufferPointer(start: bytes, count: len))
}
