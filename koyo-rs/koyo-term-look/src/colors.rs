//! A terminal's default colours, untinted, as every device starts from them: the ground cells
//! with no colour of their own are drawn on, and the text drawn with none. The Mac tints the dark
//! ground with its gradient theme's hue; the phone draws them as they are until it's told the
//! Mac's tint. The 256 colours a program picks from are the engine's own, on every device.

/// The default foreground and background, red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub foreground: [u8; 3],
    pub background: [u8; 3],
}

/// On a dark appearance: white on the Mac's card grey.
pub const DARK: Colors = Colors {
    foreground: [0xff, 0xff, 0xff],
    background: [0x1a, 0x1a, 0x1a],
};

/// On a light appearance: black on white.
pub const LIGHT: Colors = Colors {
    foreground: [0x00, 0x00, 0x00],
    background: [0xff, 0xff, 0xff],
};
