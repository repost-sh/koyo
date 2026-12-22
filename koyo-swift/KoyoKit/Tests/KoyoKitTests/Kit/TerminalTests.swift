import CoreGraphics
import CoreText
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The grid a terminal view holds, the scale of a grid another device leads, what each key of
/// the key bar asks the core, its modifiers held for the next key, and the wheel a drag turns and
/// how a flick glides on.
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

    @Test func aGridLedElsewhereIsDrawnInAQuarterPointSizeWhoseCellsFitTheViewsWidth() {
        let width: CGFloat = 393
        let cell = { (size: CGFloat) in
            CellMetrics(font: .monospacedSystemFont(ofSize: size, weight: .regular), scale: 3).width
        }
        let sizes = [40, 100, 160].map { cols in
            (cols, CellMetrics.pointSize(fitting: cols, in: width, from: 13, scale: 3))
        }
        for (cols, size) in sizes {
            #expect((size * 4).rounded() == size * 4)
            #expect(CGFloat(cols) * cell(size) <= width)
        }
        #expect(sizes.map(\.1) == sizes.map(\.1).sorted(by: >))
        #expect(CellMetrics.pointSize(fitting: 1000, in: width, from: 13, scale: 3) == 4)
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
        let metrics = CellMetrics(
            font: .monospacedSystemFont(ofSize: 13, weight: .regular),
            scale: 3
        )
        for points in [metrics.width, metrics.height, metrics.ascent] {
            #expect((points * 3).rounded() == points * 3)
        }
    }

    @Test func aDragTurnsTheWheelOverItsCellARowACellsHeightDownBeingUpKeepingTheRest() {
        var wheel = Wheel(over: CGPoint(x: 20, y: 40), cell: cell, cols: 80, rows: 24)
        #expect((wheel.col, wheel.row) == (2, 2))
        #expect(wheel.turn(40) == -2)
        #expect(wheel.turn(12) == -1)
        #expect(wheel.turn(-35) == 2)
        let past = Wheel(over: CGPoint(x: 1000, y: -5), cell: cell, cols: 80, rows: 24)
        #expect((past.col, past.row) == (79, 0))
    }

    @Test func theKeyBarsKeysAskTheCoreForKeysAndText() {
        let asked = AccessoryKey.allCases.compactMap { key in
            key.press.map { (key, $0.act(held: [])) }
        }
        #expect(
            asked.map(\.1) == [
                .key("esc"), .key("right"), .key("tab"), .type("~"), .type("|"), .type("/"),
                .type("-"), .key("backspace"),
            ]
        )
        #expect(AccessoryKey.allCases.filter { $0.press == nil } == [.ctrl, .alt, .shift, .paste])
        #expect(AccessoryKey.allCases.compactMap(\.holds) == [.ctrl, .alt, .shift])
    }

    @Test func shiftHeldShiftsTheNextKeyAndBackspaceTakesModifiers() {
        #expect(KeyPress.character("a").act(held: .shift) == .key("shift+a"))
        #expect(KeyPress.named(.tab).act(held: .shift) == .key("shift+tab"))
        #expect(KeyPress.character("a").act(held: [.ctrl, .shift]) == .key("ctrl+shift+a"))
        #expect(KeyPress.named(.backspace).act(held: []) == .key("backspace"))
        #expect(KeyPress.named(.backspace).act(held: .alt) == .key("alt+backspace"))
    }

    @Test func theDPadPressesTheArrowATouchLeansMostAndNoneNearItsMiddle() {
        #expect(Arrow(offset: CGVector(dx: 0, dy: -12), still: 5) == .up)
        #expect(Arrow(offset: CGVector(dx: 3, dy: 12), still: 5) == .down)
        #expect(Arrow(offset: CGVector(dx: -12, dy: 8), still: 5) == .left)
        #expect(Arrow(offset: CGVector(dx: 9, dy: -2), still: 5) == .right)
        #expect(Arrow(offset: CGVector(dx: 4, dy: -4), still: 5) == nil)
        #expect(
            Arrow.allCases.map { $0.press.act(held: []) } == [
                .key("up"), .key("down"), .key("left"), .key("right"),
            ]
        )
        #expect(Arrow.up.press.act(held: .shift) == .key("shift+up"))
    }

    @Test @MainActor func aTerminalOpensWithTheKeyboardDownAndAMoveWithItUpCarriesIt() {
        let input = TerminalInput()
        let host = DeviceKey(hex: String(repeating: "01", count: 32))
        let first = TerminalKey(host: host, terminal: "t1")
        let second = TerminalKey(host: host, terminal: "t2")
        input.activate(first)
        #expect(input.focus == first)
        #expect(!input.takesKeyboard(first), "a terminal opened takes the keys, not the keyboard")
        input.showKeyboard()
        input.activate(second)
        #expect(input.takesKeyboard(second), "moved to with the keyboard up, it takes it")
        input.putAway()
        #expect(!input.takesKeyboard(second), "a screen that left gives nothing the keyboard")
    }

    @Test @MainActor func theKeyboardComesBackWithTheScreenOnlyIfItWasUpAsItLeft() {
        let input = TerminalInput()
        let terminal = TerminalKey(
            host: DeviceKey(hex: String(repeating: "01", count: 32)),
            terminal: "t1"
        )
        input.activate(terminal)
        input.putAway()
        input.bringBack()
        #expect(!input.takesKeyboard(terminal), "down as the screen left, it stays down")
        input.showKeyboard()
        input.putAway()
        input.bringBack()
        #expect(input.takesKeyboard(terminal), "up as the screen left, it comes back up")
    }

    @Test @MainActor func theBarsModifiersAreHeldUntilTheNextKeyAndTappedAgainLetGo() {
        let input = TerminalInput()
        input.haptics = false
        input.tap(.ctrl)
        input.tap(.shift)
        #expect(input.held == [.ctrl, .shift])
        input.tap(.shift)
        #expect(input.held == .ctrl)
        input.tap(.esc)
        #expect(input.held.isEmpty)
        input.tap(.alt)
        input.tap(.up)
        #expect(input.held.isEmpty)
    }

    @Test func heldModifiersMakeTheNextKeyAChord() {
        #expect(KeyPress.character("c").act(held: .ctrl) == .key("ctrl+c"))
        #expect(KeyPress.character("b").act(held: .alt) == .key("alt+b"))
        #expect(KeyPress.character("-").act(held: [.ctrl, .alt]) == .key("ctrl+alt+-"))
        #expect(KeyPress.named(.up).act(held: .ctrl) == .key("ctrl+up"))
        #expect(KeyPress.named(.esc).act(held: []) == .key("esc"))
    }

    @Test func returnIsEnterAndTextIsTyped() {
        #expect(KeyPress.character("\n").act(held: []) == .key("enter"))
        #expect(KeyPress.character("\n").act(held: .ctrl) == .key("ctrl+enter"))
        #expect(KeyPress.character("ls").act(held: .ctrl) == .type("ls"))
        #expect(KeyPress.character("x").act(held: []) == .type("x"))
    }
}
