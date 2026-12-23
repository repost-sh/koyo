import SwiftUI

/// Where the composer's panel stands: its top a little under where the keyboard's is, by how iOS
/// draws a sheet that isn't pulled up. It floats over the screen's bottom, taller than it's asked to
/// be by the room the screen keeps clear for the home indicator, and on an iPhone held upright it's
/// drawn smaller, to fit between the screen's sides with the same room.
struct PanelPlace: Hashable {
    /// How far from the screen's edges iOS has such a sheet float.
    private static let float: CGFloat = 8

    /// How tall the keyboard stands.
    let keyboard: CGFloat
    let window: WindowRoom
    let sideways: Bool

    /// The height to ask for.
    var height: CGFloat {
        let drawn = keyboard - Metrics.Panel.gap - Self.float
        let scale = sideways ? 1 : (window.width - 2 * Self.float) / window.width
        return drawn / scale - window.indicator
    }
}

/// The window's width, and the room it keeps clear at its bottom for the home indicator, whether the
/// keyboard is up or not.
struct WindowRoom: Hashable {
    var width: CGFloat = 0
    var indicator: CGFloat = 0
}

extension EnvironmentValues {
    @Entry var windowRoom = WindowRoom()
}
