import CoreGraphics
import Testing

@testable import KoyoKit

/// The room a chat's composer leaves under it for the panel it opens in the keyboard's place.
@MainActor
struct ComposerPanelTests {
    private let panel = ComposerPanel()
    private let keyboard: CGFloat = 336
    private let indicator: CGFloat = 34

    /// How far up the composer's foot is on a page that keeps `bottom` clear.
    private func room(over bottom: CGFloat) -> CGFloat {
        ComposerRoom(height: 46, panel: panel.room(within: keyboard)).foot(over: bottom)
    }

    @Test func theComposerRidesOnThePanelUpToTheKeyboardsPlace() {
        panel.show(over: 0)
        #expect(room(over: indicator) == indicator)
        panel.reaches(200)
        #expect(room(over: indicator) == 200 + Metrics.Panel.gap)
        panel.reaches(800)
        #expect(room(over: indicator) == keyboard)
        panel.close()
        panel.reaches(0)
        #expect(room(over: indicator) == indicator)
    }

    /// The keyboard goes as the panel comes: its room is kept until the panel fills it, and then
    /// follows the panel down.
    @Test func thePanelTakesTheKeyboardsPlaceWithTheComposerStill() {
        panel.show(over: keyboard)
        #expect(room(over: indicator) == keyboard)
        panel.reaches(120)
        #expect(room(over: indicator) == keyboard)
        panel.reaches(keyboard - Metrics.Panel.gap)
        panel.reaches(120)
        #expect(room(over: indicator) == 120 + Metrics.Panel.gap)
    }

    @Test func theKeyboardTakesThePanelsPlaceWithTheComposerStill() {
        panel.show(over: 0)
        panel.reaches(keyboard - Metrics.Panel.gap)
        panel.close()
        panel.reaches(120)
        #expect(room(over: keyboard) == keyboard)
    }

    /// iOS draws a sheet asked to be 302 tall 330.63 up a window 402 wide, held upright, and one of
    /// the same height 344 up when it's held sideways, over 34 kept clear.
    @Test func thePanelStandsUnderTheKeyboardsTopHoweverIOSDrawsIt() {
        let upright = PanelPlace(
            keyboard: 330.63 + Metrics.Panel.gap,
            window: WindowRoom(width: 402, indicator: 34),
            sideways: false
        )
        #expect(abs(upright.height - 302) < 0.01)
        let sideways = PanelPlace(
            keyboard: 344 + Metrics.Panel.gap,
            window: WindowRoom(width: 874, indicator: 34),
            sideways: true
        )
        #expect(sideways.height == 302)
    }
}
