//! A key event as the VT thread encodes it, in the engine's terms: owned, so it crosses to the
//! thread from whatever reads the keyboard, GPUI's keystrokes on the Mac (`koyo-term`'s
//! `keys`) or a phone's.

use koyo_term_engine::{Key, KeyAction, KeyInput, Mods};

/// A key event to encode, owned so it can cross to the VT thread.
#[derive(Clone, Debug)]
pub struct OwnedKey {
    pub key: Key,
    pub action: KeyAction,
    pub mods: Mods,
    pub consumed_mods: Mods,
    pub text: Option<String>,
    pub unshifted: Option<char>,
}

impl OwnedKey {
    pub fn as_input(&self) -> KeyInput<'_> {
        KeyInput {
            key: self.key,
            action: self.action,
            mods: self.mods,
            consumed_mods: self.consumed_mods,
            text: self.text.as_deref(),
            unshifted: self.unshifted,
            composing: false,
        }
    }
}
