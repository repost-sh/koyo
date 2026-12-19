import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoWire

/// The packed frames read in Swift as the core's own reader reads them (`packed::unpack`), cell
/// for cell, each over the screen before it, on screens a real terminal drew; each on the ground a
/// page or a card stands on before its screen.
struct FrameTests {
    @Test(arguments: ["frame-echo", "frame-styles", "frame-led-elsewhere"])
    func aFrameReadsAsTheCoreReadsIt(_ name: String) throws {
        let frame = try Fixtures.screen(name)
        let core = try #require(try Fixtures.json("\(name).json") as? [String: Any])
        #expect(frame.host.hex == core["host"] as? String)
        #expect(frame.terminal == core["terminal"] as? String)
        #expect(frame.sequence == (core["sequence"] as? NSNumber)?.uint64Value)
        #expect(frame.cols == core["cols"] as? Int)
        #expect(frame.rows == core["rows"] as? Int)
        #expect(Int(frame.flags.rawValue) == core["flags"] as? Int)
        #expect(rgb(frame.foreground) == core["foreground"] as? [Int])
        #expect(rgb(frame.background) == core["background"] as? [Int])
        #expect(frame.cursorColor.map(rgb) == core["cursor_color"] as? [Int])
        #expect(frame.title == core["title"] as? String)
        #expect(frame.text == core["text"] as? String)
        let cursor = core["cursor"] as? [String: Int]
        #expect(
            frame.cursor.map { [$0.col, $0.row, Int($0.shape.rawValue), Int($0.flags)] }
                == cursor.map {
                    [$0["col"], $0["row"], $0["shape"], $0["flags"]].compactMap(\.self)
                }
        )
        let lines = try #require(core["lines"] as? [[String: Any]])
        #expect(frame.lines.map(reading) == lines.map(NSDictionary.init(dictionary:)))
    }

    @Test(arguments: ["frame-echo", "frame-styles"])
    func aTerminalTheCoreAttachedStandsOnKoyosOwnDarkGroundBeforeItsMacsThemeComes(
        _ name: String
    ) throws {
        #expect(try Fixtures.screen(name).background == RGB(red: 0x0B, green: 0x0E, blue: 0x14))
    }

    @Test func aStyledLineKeepsItsColorsUnderlineWideCharacterAndInverse() throws {
        let frame = try Fixtures.screen("frame-styles")
        let runs = try #require(
            frame.lines.first { row in
                row.runs.contains { $0.underline == .curly }
            }?.runs
        )
        #expect(runs.first { $0.attributes.contains(.bold) }?.foreground != nil)
        #expect(runs.contains { $0.background != nil })
        let wide = try #require(runs.first { $0.cells.contains(where: \.wide) })
        #expect(wide.cells.map(\.text) == ["漢", "", "字", ""])
        #expect(runs.contains { $0.attributes.contains(.inverse) })
    }

    @Test func aFrameLedElsewhereSaysSo() throws {
        let led = try Fixtures.screen("frame-led-elsewhere")
        let own = try Fixtures.screen("frame-styles")
        #expect(led.flags.contains(.leadsElsewhere))
        #expect(!own.flags.contains(.leadsElsewhere))
    }

    @Test func aFrameOfAnotherVersionCutShortOrTooLongDoesntRead() throws {
        let packed = try #require(try Fixtures.frames("frame-echo").first)
        var other = packed
        other[other.startIndex] = 1
        #expect(throws: TerminalFrame.ReadError.version(1)) { try TerminalFrame(packed: other) }
        #expect(throws: TerminalFrame.ReadError.self) {
            try TerminalFrame(packed: packed.dropLast())
        }
        #expect(throws: TerminalFrame.ReadError.trailing(1)) {
            try TerminalFrame(packed: packed + [0])
        }
    }

    @Test func aFrameOfSomeRowsReadsOnlyOverTheScreenBeforeIt() throws {
        let frames = try Fixtures.frames("frame-styles")
        let last = try #require(frames.last)
        var before: TerminalFrame?
        for frame in frames.dropLast() { before = try TerminalFrame(packed: frame, over: before) }
        let screen = try TerminalFrame(packed: last, over: before)
        let whole = try Fixtures.screen("frame-styles")
        #expect(screen.text == whole.text && screen.lines.map(\.runs) == whole.lines.map(\.runs))
        if screen.changed.count < screen.rows {
            #expect(
                throws: TerminalFrame.ReadError.noScreenBefore(
                    rows: screen.rows,
                    carried: screen.changed.count
                )
            ) {
                try TerminalFrame(packed: last)
            }
            let kept = Set(0..<screen.rows).subtracting(screen.changed)
            #expect(kept.allSatisfy { screen.lines[$0].stamp == before?.lines[$0].stamp })
        }
    }

    private func rgb(_ color: RGB) -> [Int] {
        [Int(color.red), Int(color.green), Int(color.blue)]
    }

    /// A row as the core's reading writes it, to compare as Foundation compares JSON.
    private func reading(_ row: TerminalFrame.Row) -> NSDictionary {
        let runs: [[String: Any]] = row.runs.map { run in
            [
                "first": run.first,
                "foreground": run.foreground.map(rgb) ?? NSNull(),
                "background": run.background.map(rgb) ?? NSNull(),
                "underline_color": run.underlineColor.map(rgb) ?? NSNull(),
                "underline": Int(run.underline.rawValue),
                "attributes": Int(run.attributes.rawValue),
                "cells": run.cells.map { ["wide": $0.wide, "text": $0.text] as [String: Any] },
            ]
        }
        return ["flags": Int(row.flags), "runs": runs]
    }
}
