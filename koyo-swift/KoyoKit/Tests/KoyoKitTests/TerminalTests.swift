import CoreGraphics
import CoreText
import UIKit
import Testing
@testable import KoyoKit

/// The grid a terminal view holds, the scale of a grid another device leads, and what each
/// key of the key bar asks the core, its modifiers held for the next key.
struct TerminalTests {
    private let cell = CellMetrics(width: 8, height: 17, ascent: 13)

    @Test func aViewHoldsTheWholeCellsThatFitAndSaysTheirPixels() {
        let grid = cell.grid(fitting: CGSize(width: 393, height: 600), scale: 3)
        #expect(grid == Grid(cols: 49, rows: 35, cellWidthPx: 24, cellHeightPx: 51))
    }

    @Test func aViewTooSmallForACellStillHoldsOne() {
        let grid = cell.grid(fitting: CGSize(width: 3, height: 3), scale: 2)
        #expect((grid.cols, grid.rows) == (1, 1))
    }

    @Test func aGridLedElsewhereFillsTheViewsWidthAndOurOwnIsDrawnAsItIs() {
        #expect(cell.scale(cols: 100, leadsElsewhere: true, viewWidth: 400) == 0.5)
        #expect(cell.scale(cols: 25, leadsElsewhere: true, viewWidth: 400) == 2)
        #expect(cell.scale(cols: 100, leadsElsewhere: false, viewWidth: 400) == 1)
    }

    @Test func aCellIsAsTallAsTheMacsForTheSameFontWithNoLeading() {
        let font = UIFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        let metrics = CellMetrics(font: font, scale: 3)
        let (ascent, descent) = (CTFontGetAscent(font as CTFont), CTFontGetDescent(font as CTFont))
        #expect(abs(metrics.height - (ascent + descent) * 1.2) <= 0.5 / 3)
        let above = metrics.ascent - ascent
        let below = metrics.height - metrics.ascent - descent
        #expect(abs(above - below) <= 1 / 3)
    }

    @Test func aCellsSizeIsWholePixels() {
        let metrics = CellMetrics(font: .monospacedSystemFont(ofSize: 13, weight: .regular), scale: 3)
        for points in [metrics.width, metrics.height, metrics.ascent] {
            #expect((points * 3).rounded() == points * 3)
        }
    }

    @Test func theAccessoryRowsKeysAskTheCoreForKeysAndText() {
        let asked = AccessoryKey.allCases.compactMap { key in key.press.map { (key, $0.act(held: [])) } }
        #expect(asked.map(\.1) == [
            .key("esc"), .key("tab"), .key("left"), .key("down"), .key("up"), .key("right"),
            .type("|"), .type("~"), .type("/"), .type("-"),
        ])
        #expect(AccessoryKey.allCases.filter { $0.press == nil } == [.ctrl, .alt, .paste])
    }

    @Test func heldModifiersMakeTheNextKeyAChord() {
        #expect(KeyPress.character("c").act(held: .ctrl) == .key("ctrl+c"))
        #expect(KeyPress.character("b").act(held: .alt) == .key("alt+b"))
        #expect(KeyPress.character("-").act(held: [.ctrl, .alt]) == .key("ctrl+alt+-"))
        #expect(KeyPress.named("up").act(held: .ctrl) == .key("ctrl+up"))
        #expect(KeyPress.named("esc").act(held: []) == .key("esc"))
    }

    @Test func returnIsEnterAndTextIsTyped() {
        #expect(KeyPress.character("\n").act(held: []) == .key("enter"))
        #expect(KeyPress.character("\n").act(held: .ctrl) == .key("ctrl+enter"))
        #expect(KeyPress.character("ls").act(held: .ctrl) == .type("ls"))
        #expect(KeyPress.character("x").act(held: []) == .type("x"))
    }
}
