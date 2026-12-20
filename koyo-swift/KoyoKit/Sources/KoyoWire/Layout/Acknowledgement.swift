import Foundation

/// Whose work some of the colour themes are (`koyo_phone::Acknowledgement`): its name, the themes
/// that come from it, where it's kept, its licence and the licence's text.
package struct Acknowledgement: Decodable, Hashable, Sendable, Identifiable {
    package let name: String
    package let themes: [String]
    package let repo: String
    package let licence: String
    package let text: String
    package let note: String

    package var id: String { repo }
}
