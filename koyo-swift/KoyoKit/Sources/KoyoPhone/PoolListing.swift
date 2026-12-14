import KoyoWire

/// The pool's devices as a member state lists them, with the count of this phone's own joins
/// they came under: what the next state is compared with.
struct PoolListing {
    let devices: [Device]
    let joins: UInt64

    /// What `state` lists; nil in no pool.
    init?(_ state: PhoneState) {
        guard case .member(let devices, let joins) = state else { return nil }
        self.devices = devices
        self.joins = joins
    }

    /// The devices that joined since `before`, derived as the Mac derives them (10.1): those this
    /// lists that `before` didn't, under the same count of this phone's own joins. None when there
    /// was no `before`, none under another count, which lists the pool this phone's own join
    /// brought, and never this phone.
    func joined(since before: PoolListing?) -> [Device] {
        guard let before, before.joins == joins else { return [] }
        let listed = Set(before.devices.map(\.key))
        return devices.filter { $0.state != .thisDevice && !listed.contains($0.key) }
    }
}
