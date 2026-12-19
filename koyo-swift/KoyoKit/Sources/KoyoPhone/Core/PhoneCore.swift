import Foundation
import KoyoPhoneCore
import KoyoWire
import os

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
    private let queue = DispatchQueue(
        label: "\(Diagnostics.subsystem).requests",
        attributes: .concurrent
    )
    private let stopped = OSAllocatedUnfairLock(initialState: false)

    /// The core couldn't start, and says why.
    struct StartFailure: Error, CustomStringConvertible {
        let description: String
    }

    /// Starts the core whose key `seed` makes, keeping its state in `folder`, called `name` on
    /// every device, of the build of Koyo `release` made from `commit`; `deliver` runs on the main
    /// queue for each update.
    init(
        seed: Data,
        folder: URL,
        name: String,
        release: String,
        commit: String,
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
                commit,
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

    /// Koyo's own theme, as the core gives it (`koyo_phone_own_look`): the one every Mac starts on.
    static func ownTheme() throws -> MacTheme {
        guard let given = koyo_phone_own_look() else {
            throw StartFailure(description: "no own look")
        }
        defer { koyo_phone_free(given) }
        return try JSONDecoder().decode(
            MacTheme.self,
            from: Data(bytes: given, count: strlen(given))
        )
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
    package static var wire: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .withoutEscapingSlashes
        return encoder
    }
}
