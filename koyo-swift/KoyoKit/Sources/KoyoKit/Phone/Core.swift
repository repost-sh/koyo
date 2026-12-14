import Foundation
import KoyoPhoneCore
import os

/// What the core's feed thread hands the app, read there so the main thread only applies it.
enum Delivery: Sendable {
    case update(Update)
    /// The newest screen of each terminal that changed since the last delivery.
    case frames([TerminalFrame])
}

/// The phone's core as the app holds it (`koyo_phone.h`): started with the key's seed, asked
/// requests on a queue of its own, since each blocks on the network and the main thread must
/// not, and stopped once. Updates arrive on the core's feed thread; `Feed` reads them there and
/// hands them to the main queue in order, never calling into the library from the callback. A
/// request runs at the default quality of service, the core's own threads', which it waits on.
final class PhoneCore: Sendable {
    /// The core's handle. The header lets requests be asked from several threads at once; the
    /// queue's barrier keeps `koyo_phone_stop` from running beside any of them, and `stopped`
    /// keeps any asked after it from running at all.
    private struct Handle: @unchecked Sendable {
        let phone: OpaquePointer
        let feed: Unmanaged<Feed>
    }

    private let handle: Handle
    private let queue = DispatchQueue(label: "codes.koyo.phone.requests", attributes: .concurrent)
    private let stopped = OSAllocatedUnfairLock(initialState: false)

    /// The core couldn't start, and says why.
    struct StartFailure: Error, CustomStringConvertible {
        let description: String
    }

    /// Starts the core whose key `seed` makes, keeping its state in `folder`, called `name` on
    /// every device, of Koyo `release`; `deliver` runs on the main queue for each update.
    init(
        seed: Data,
        folder: URL,
        name: String,
        release: String,
        deliver: @escaping @MainActor @Sendable (Delivery) -> Void
    ) throws {
        let feed = Unmanaged.passRetained(Feed(deliver: deliver))
        var error: UnsafeMutablePointer<CChar>?
        let started = seed.withUnsafeBytes { seedBytes in
            koyo_phone_start(
                seedBytes.bindMemory(to: UInt8.self).baseAddress,
                folder.path,
                name,
                release,
                feedCallback,
                feed.toOpaque(),
                &error
            )
        }
        guard let started else {
            feed.release()
            let why = error.map { String(cString: $0) } ?? "the core didn't say why"
            koyo_phone_free(error)
            throw StartFailure(description: why)
        }
        handle = Handle(phone: started, feed: feed)
    }

    /// What `request` came to, asked off the main thread: the core's answer or its failure; nil
    /// when the core was stopped first and asked nothing, which is no failure.
    func request(_ request: PhoneRequest) async -> Result<Answer, PhoneFailure>? {
        let json: String
        do {
            json = String(decoding: try JSONEncoder.wire.encode(request), as: UTF8.self)
        } catch {
            return .failure(.unread(error))
        }
        let handle = handle
        let stopped = stopped
        let answered: Result<Data, PhoneFailure>? = await withCheckedContinuation { continuation in
            queue.async(qos: .default, flags: .enforceQoS) {
                guard !stopped.withLock({ $0 }) else {
                    continuation.resume(returning: nil)
                    return
                }
                guard let answer = json.withCString({ koyo_phone_request(handle.phone, $0) }) else {
                    let said = "the request held a zero byte"
                    continuation.resume(
                        returning: .failure(PhoneFailure(.request(said), says: said))
                    )
                    return
                }
                let bytes = Data(bytes: answer, count: strlen(answer))
                koyo_phone_free(answer)
                continuation.resume(returning: .success(bytes))
            }
        }
        return answered.map { read in
            read.flatMap { bytes in
                do {
                    return try JSONDecoder().decode(Outcome.self, from: bytes).result
                } catch {
                    return .failure(.unread(error))
                }
            }
        }
    }

    /// Stops the core once every request asked before has its answer: its connections close and
    /// no update comes after.
    func stop() async {
        let handle = handle
        let stopped = stopped
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            queue.async(flags: .barrier) {
                let first = stopped.withLock { already in
                    defer { already = true }
                    return !already
                }
                if first {
                    koyo_phone_stop(handle.phone)
                    handle.feed.release()
                }
                continuation.resume()
            }
        }
    }
}

extension JSONEncoder {
    /// How requests are written for the core: paths with their slashes as they are.
    static var wire: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .withoutEscapingSlashes
        return encoder
    }
}

/// Reads what the core hands the app on its feed thread and passes it to the main queue: each
/// JSON update in order, and of the screens that came since the main queue last took them, the
/// newest of each terminal, so a busy terminal never queues up more than one. Each screen is read
/// here as it comes, over the one before it, since a frame carries only the rows that changed.
final class Feed: Sendable {
    private struct Pending {
        var frames: [String: TerminalFrame] = [:]
        var order: [String] = []
        var scheduled = false
    }

    private let deliver: @MainActor @Sendable (Delivery) -> Void
    private let pending = OSAllocatedUnfairLock(initialState: Pending())
    /// Each terminal's screen as the frames so far read, by host and terminal.
    private let screens = OSAllocatedUnfairLock(initialState: [String: TerminalFrame]())
    private static let log = Logger(subsystem: "codes.koyo.phone", category: "feed")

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
                        screens[Self.key(host, terminal)]
                    }
                    screens[Self.key(frame.host, frame.terminal)] = frame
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

    private static func key(_ host: DeviceKey, _ terminal: String) -> String {
        "\(host.hex)/\(terminal)"
    }

    private func schedule(_ frame: TerminalFrame) {
        let key = Self.key(frame.host, frame.terminal)
        let first = pending.withLock { pending in
            if pending.frames.updateValue(frame, forKey: key) == nil { pending.order.append(key) }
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
private let feedCallback: koyo_phone_updated = { context, kind, bytes, len in
    guard let context, let bytes else { return }
    let feed = Unmanaged<Feed>.fromOpaque(context).takeUnretainedValue()
    feed.take(kind: kind, bytes: Data(bytes: bytes, count: len))
}
