import KoyoWire

/// The spaces of the pool's Macs, which the home lists the projects in, as the Mac's sidebar
/// does.
extension Phone {
    /// Follows the spaces of the Mac `host`'s sidebar, then as they change there (`take`). Its
    /// failure, if it failed.
    package func followSidebar(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.sidebar(host: host))
    }

    /// The spaces the home lists the projects in: those of the Mac `picked`, else of the first
    /// Mac, in the order of their keys, whose spaces are followed; nil with none.
    package func sidebar(near picked: DeviceKey?) -> MacSidebar? {
        if let picked, let sidebar = sidebars[picked] { return sidebar }
        return sidebars.min { $0.key.hex < $1.key.hex }?.value
    }
}
