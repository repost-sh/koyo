import KoyoWire

extension Collection where Element == DeviceKey {
    /// The Mac of these the person picked, `picked`, while it's one of them, else the first, in the
    /// order of their keys; nil of none.
    func near(_ picked: DeviceKey?) -> DeviceKey? {
        if let picked, contains(picked) { return picked }
        return self.min { $0.hex < $1.hex }
    }
}
