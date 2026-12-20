import KoyoWire
import os

/// The colour themes of the pool's Macs, which the screens are drawn in and the core draws their
/// terminals in, for the appearance the phone shows.
extension Phone {
    /// Follows the colour theme of the Mac `host`, then as it changes there (`take`). Its failure,
    /// if it failed.
    package func followLook(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.look(host: host))
    }

    /// Follows the settings of the Mac `host`, the themes it picked among them, then as they
    /// change there (`take`). Its failure, if it failed.
    package func followSettings(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.settings(host: host))
    }

    /// The colour themes a Mac can be set to, the dark ones first; none before the core starts.
    package func themeChoices() async -> [ThemeChoice] {
        guard case .success(.themes(let choices))? = await ask(.themes) else { return [] }
        return choices
    }

    /// Whose work the colour themes are; none before the core starts.
    package func acknowledgements() async -> [Acknowledgement] {
        guard case .success(.acknowledgements(let credits))? = await ask(.acknowledgements) else {
            return []
        }
        return credits
    }

    /// Sets the Mac `host` to the theme `id` names, for the appearance it's a theme of: its look
    /// and its settings then say it, here and on every phone. Its failure, if it failed.
    package func pickTheme(_ id: String, on host: DeviceKey) async -> PhoneFailure? {
        await perform(.pickTheme(host: host, theme: id))
    }

    /// The theme the screens are drawn in: that of the Mac `picked`, else of the first Mac, in the
    /// order of their keys, whose theme is followed, else Koyo's own; nil before the core starts.
    package func theme(near picked: DeviceKey?) -> MacTheme? {
        if let picked, let look = looks[picked] { return look }
        return looks.min { $0.key.hex < $1.key.hex }?.value ?? ownTheme
    }

    /// The theme the terminals of `host` are drawn in: its Mac's, else Koyo's own.
    package func theme(of host: DeviceKey) -> MacTheme? {
        looks[host] ?? ownTheme
    }

    private static let looksLog = Diagnostics.logger("looks")

    /// The colours the terminals of `host` are drawn in, in the appearance the phone shows: those
    /// the core gives their engines, so a terminal with no screen yet stands on what its screen
    /// will.
    package func terminalColors(of host: DeviceKey) -> ThemeColors? {
        theme(of: host)?.scheme(dark: dark).colors
    }

    /// Tells the core the appearance the phone shows; with no core yet, it's told as it starts.
    func tellAppearance() {
        let dark = dark
        Task {
            if case .failure(let failed)? = await ask(.appearance(dark: dark)) {
                Self.looksLog.warning("the appearance: \(failed.says, privacy: .public)")
            }
        }
    }
}
