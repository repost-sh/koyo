import KoyoWire

/// What a terminal's screen stands on: the colour drawn around its grid, and the one its cells no
/// program painted are drawn in.
package struct TerminalGround: Equatable {
    package let color: RGB
    package let bare: RGB

    /// What `frame` stands on once its program is done painting: the colour the program paints its
    /// sides in, else the terminal's own background, which its bare cells are in either way.
    package init(settled frame: TerminalFrame) {
        color = frame.painted ?? frame.background
        bare = frame.background
    }

    /// What a screen stands on while its program, which paints in `color`, paints it again: that
    /// colour everywhere, as the cells it hasn't come to yet will be in it.
    init(repainting color: RGB) {
        self.color = color
        bare = color
    }
}
