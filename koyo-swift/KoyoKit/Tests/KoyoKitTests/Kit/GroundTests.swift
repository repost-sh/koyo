import Foundation
import Metal
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The ground a terminal's screen stands on: its program's, where it paints the screen's sides, and
/// the terminal's own otherwise, held while the program paints the screen again; the renderer
/// drawing it around the grid and nowhere in it.
@MainActor
struct GroundTests {
    private nonisolated static let black = RGB(red: 0, green: 0, blue: 0)
    private nonisolated static let slate = RGB(red: 20, green: 40, blue: 60)
    private nonisolated static let red = RGB(red: 200, green: 0, blue: 0)

    private static func frame(
        _ rows: [String],
        painted: [RGB?],
        cols: Int = 3,
        flags: TerminalFrame.Flags = []
    ) throws -> TerminalFrame {
        try TerminalFrame(
            packed: RendererTests.packed(cols: cols, rows: rows, painted: painted, flags: flags)
        )
    }

    /// A screen of `rows` rows, `cols` wide, painted slate but for what its program hasn't come to
    /// since it was three by three; all bare when `cleared`.
    private static func program(
        cols: Int = 3,
        rows: Int = 3,
        repainted: Bool = true,
        cleared: Bool = false
    ) throws -> TerminalFrame {
        let text = String(repeating: " ", count: repainted ? cols : 3)
        let painted = (0..<rows).map { !cleared && (repainted || $0 < 3) ? slate : nil }
        return try frame(
            painted.map { _ in text },
            painted: painted,
            cols: cols,
            flags: .altScreen
        )
    }

    private let clock = SteppedClock()

    private func session(showing frame: TerminalFrame) -> TerminalSession {
        let phone = Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: clock
        )
        let session = TerminalSession(phone: phone, host: frame.host, terminal: frame.terminal)
        session.show(frame)
        return session
    }

    @Test func aGridThatGrewStandsOnItsProgramsColourUntilTheProgramPaintedItAgain() async throws {
        let session = session(showing: try Self.program())
        for (cols, rows) in [(6, 3), (6, 9), (3, 5)] {
            session.show(try Self.program(cols: cols, rows: rows, repainted: false))
            #expect(session.standing == TerminalGround(repainting: Self.slate), "\(cols)x\(rows)")
        }
        session.show(try Self.program(cols: 3, rows: 5, cleared: true))
        #expect(session.standing == TerminalGround(repainting: Self.slate), "cleared to be painted")
        let whole = try Self.program(cols: 3, rows: 5)
        session.show(whole)
        let repainting = session.repainting
        clock.advance(by: TerminalSession.repaint)
        await repainting?.value
        #expect(session.standing == TerminalGround(settled: whole) && session.ground == Self.slate)
    }

    @Test func aProgramThatStopsPaintingGivesTheGroundBackOnceItHadTheTimeTo() async throws {
        let session = session(showing: try Self.program())
        session.show(try Self.program(cleared: true))
        #expect(session.ground == Self.slate)
        let repainting = session.repainting
        clock.advance(by: TerminalSession.repaint)
        await repainting?.value
        #expect(session.ground == Self.black)
    }

    @Test func aProgramsScreenLeftForTheShellsGivesTheGroundBackAtOnce() throws {
        let session = session(showing: try Self.program())
        session.show(try Self.frame(["$  ", "   ", "   "], painted: []))
        #expect(session.ground == Self.black && session.repainting == nil)
    }

    @Test(
        arguments: [
            ([slate, slate, red], slate), ([slate, nil, nil], nil),
            ([slate, slate, nil, nil], nil),
            ([nil, nil, nil], nil),
        ] as [([RGB?], RGB?)]
    )
    func aScreenIsPaintedInTheColourOfMostOfItsSides(
        _ painted: [RGB?],
        _ color: RGB?
    ) throws {
        let rows = painted.map { _ in "   " }
        #expect(try Self.frame(rows, painted: painted).painted == color)
    }

    @Test func colourThatStopsShortOfTheSidesIsntTheGround() throws {
        let rows = [" ", " ", " "]
        let painted: [RGB?] = [Self.slate, Self.slate, Self.slate]
        #expect(try Self.frame(rows, painted: painted).painted == nil)
    }

    @Test func theGroundIsDrawnAroundTheGridAndARowNotPaintedInItKeepsTheTerminals() throws {
        let gpu = try #require(TerminalGPU.shared)
        let atlas = try #require(GlyphAtlas.of(pointSize: 13, scale: 3, device: gpu.device))
        let frame = try Self.frame(["   ", "   ", "   "], painted: [Self.slate, Self.slate, nil])
        let (width, height) = (atlas.metrics.widthPx, atlas.metrics.heightPx)
        let target = try RendererTests.drawn(frame, cols: 4, rows: 4, with: atlas, on: gpu)
        let green = { (col: Int, row: Int) in
            var pixel = [UInt8](repeating: 0, count: 4)
            let at = MTLRegionMake2D(col * width + width / 2, row * height + height / 2, 1, 1)
            target.getBytes(&pixel, bytesPerRow: 4, from: at, mipmapLevel: 0)
            return pixel[1]
        }
        #expect(green(0, 0) == 40, "a painted row")
        #expect(green(0, 2) == 0, "the row left on the terminal's own background")
        #expect(green(3, 2) == 40 && green(0, 3) == 40, "right of the grid and under it")
    }
}
