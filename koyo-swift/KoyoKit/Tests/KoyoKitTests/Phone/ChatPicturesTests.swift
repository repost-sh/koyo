import Foundation
import Testing

@testable import KoyoPhone
@testable import KoyoWire

/// A chat's pictures read from their host: the small ones together, those read ahead before the
/// larger ones, and each once.
@MainActor
struct ChatPicturesTests {
    private let host = DeviceKey(hex: String(repeating: "07", count: 32))

    private func pictures(_ count: Int) throws -> [KoyoWire.Attachment] {
        let listed = (1...count).map {
            #"{"file":"\#($0).png","name":"\#($0).png","mime":"image/png"}"#
        }
        let json = "[\(listed.joined(separator: ","))]"
        return try JSONDecoder().decode([KoyoWire.Attachment].self, from: Data(json.utf8))
    }

    /// What a host was asked for, in its order, each time what it was asked for together.
    @MainActor
    private final class Asked {
        var small: [[String]] = []
        var larger: [String] = []
        var smallBeforeLarger = 0
        var running = 0
        var most = 0

        func reader() -> ChatPictures.Reader {
            ChatPictures.Reader { picture, folder in
                self.larger.append(picture.file)
                await self.takeTime()
                return folder.appending(path: picture.file)
            } small: { _, files, folder in
                self.small.append(files)
                if self.larger.isEmpty { self.smallBeforeLarger += 1 }
                await self.takeTime()
                return Dictionary(
                    uniqueKeysWithValues: files.map { ($0, folder.appending(path: $0)) }
                )
            }
        }

        private func takeTime() async {
            running += 1
            most = max(most, running)
            try? await Task.sleep(for: .milliseconds(5))
            running -= 1
        }
    }

    @Test func smallCopiesAreReadAheadTogetherBeforeLargerOnesAndEachOnce() async throws {
        let asked = Asked()
        let kept = ChatPictures(reader: asked.reader())
        let all = try pictures(200)
        kept.readAhead(all, on: host, as: .thumbnail)
        kept.readAhead(Array(all.prefix(6)), on: host, as: .screen)
        while asked.larger.count < 6 || asked.running > 0 {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(asked.small.flatMap(\.self) == all.map(\.file), "in the order asked, each once")
        #expect(asked.small.count == 9 && asked.small.allSatisfy { $0.count <= 24 })
        #expect(asked.smallBeforeLarger == 9)
        #expect(asked.most == 4)

        kept.readAhead(all, on: host, as: .thumbnail)
        try await Task.sleep(for: .milliseconds(30))
        #expect(asked.small.count == 9, "what's read isn't read ahead again")
    }

    @Test func thoseAScreenAsksForAtOnceAreReadInOneGo() async throws {
        let asked = Asked()
        let kept = ChatPictures(reader: asked.reader())
        let all = try pictures(12)
        let reads = (all + all).map { picture in
            Task { await kept.url(of: picture, on: host, as: .thumbnail) }
        }
        for read in reads { #expect(await read.value != nil) }
        #expect(asked.small.count == 1)
        #expect(Set(asked.small.first ?? []) == Set(all.map(\.file)))
    }
}
