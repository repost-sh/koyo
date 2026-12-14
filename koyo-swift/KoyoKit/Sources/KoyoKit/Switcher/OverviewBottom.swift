import KoyoWire
import SwiftUI

/// The overview's bottom: the host, which picks another or adds one, the page's worktree, and a
/// dot for each page.
struct OverviewBottom: View {
    let hosts: [Device]
    let host: Device
    let places: [Directory.Place]
    /// The page the space stands on.
    let shown: Directory.Place?
    let pick: (Device) -> Void
    let add: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            HostPicker(hosts: hosts, shown: host, pick: pick, add: add)
            if let shown {
                Text(shown.name)
                    .font(Metrics.Overview.worktree)
                    .padding(.top, Metrics.Overview.worktreeTop)
                    .accessibilityIdentifier("switcher-worktree")
            }
            PageDots(count: places.count, at: places.firstIndex { $0.id == shown?.id } ?? 0)
                .padding(.top, Metrics.Overview.dotTop)
        }
        .padding(.bottom, Metrics.Overview.chromeBottom)
    }
}
