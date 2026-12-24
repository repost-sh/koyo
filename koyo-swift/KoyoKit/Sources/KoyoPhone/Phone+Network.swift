import KoyoWire
import Network
import os

/// The phone's hosts reached again as what the core knew of the network no longer holds: iOS stops
/// the app with its connections while it's out of sight, and the phone goes from one network to
/// another, neither of which the core is told by the network itself.
extension Phone {
    private static let networkLog = Diagnostics.logger("network")

    /// Has the core reach every host again at once: a connection gone without a word is replaced,
    /// one that still answers stays, and a host out of reach is dialed.
    package func reconnect() async {
        if case .failure(let failed)? = await ask(.reconnect) {
            Self.networkLog.warning("reaching the hosts again: \(failed.says, privacy: .public)")
        }
    }

    /// Notes whether the phone is on Tailscale, and reaches every host again, each time the network
    /// the phone is on changes to one that carries, for as long as the task it's called in runs.
    package func followNetwork() async {
        var last: NWPath?
        for await path in NWPathMonitor() {
            let changed = last.map { $0 != path } ?? false
            last = path
            lookForTailscale()
            if changed, path.status == .satisfied { await reconnect() }
        }
    }
}
