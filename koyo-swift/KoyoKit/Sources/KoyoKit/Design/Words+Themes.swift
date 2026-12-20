import Foundation

/// What Settings says of a Mac's colour themes.
extension Words {
    static let darkTheme = "Dark theme"
    static let lightTheme = "Light theme"

    /// The heading over the themes of the Mac `mac`.
    static func theme(of mac: String) -> String {
        "Theme of \(mac)"
    }

    static let acknowledgements = "Acknowledgements"
    static let acknowledgementsAbout =
        "Koyo's colour themes are their authors' work, each used under the licence it names."

    /// What's said under them: the Mac draws in them, and so does this phone, its terminals too.
    static let themeAbout =
        "The Mac draws in these, and so does this phone, its terminals too, in the appearance each shows."
}
