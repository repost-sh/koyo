import Foundation

/// A colour theme a Mac can be set to (`koyo_phone::ThemeChoice`): what a pick names it by, what
/// the person reads, the family a menu groups it under and its own name there, and whether it's
/// for the dark appearance or the light.
package struct ThemeChoice: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let name: String
    package let family: String
    package let variant: String
    package let dark: Bool
}

/// The colour themes a Mac picked, by their ids, for the dark appearance and the light.
package struct PickedThemes: Decodable, Hashable, Sendable {
    package let dark: String
    package let light: String

    /// The id picked for the dark appearance when `dark`, else the light.
    package func picked(dark: Bool) -> String {
        dark ? self.dark : light
    }
}
