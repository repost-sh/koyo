import KoyoWire
import SwiftUI

extension Directory.Host {
    /// The page the switcher shows of the host: the worktree swiped to, else that of the session
    /// shown last, else the first.
    func page(_ swiped: String?, current: String?) -> Directory.Place? {
        places.first { $0.id == swiped } ?? places.first { $0.id == current } ?? places.first
    }
}

extension Directory {
    /// The host the switcher shows: the one picked, else that of the session shown last, else
    /// the first with sessions open, else the first.
    func shown(picked: DeviceKey?, current: DeviceKey?) -> Host? {
        hosts.first { $0.id == picked }
            ?? hosts.first { $0.id == current }
            ?? hosts.first { !$0.places.isEmpty }
            ?? hosts.first
    }
}

extension ScrollPosition {
    /// Standing on `place`'s page of the switcher, or on none until there's one.
    init(page place: Directory.Place?) {
        self = place.map { ScrollPosition(id: $0.id) } ?? ScrollPosition(idType: String.self)
    }
}
