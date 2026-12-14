import SwiftUI

/// A dot for each page, the one shown bright.
struct PageDots: View {
    let count: Int
    let at: Int

    var body: some View {
        HStack(spacing: 8) {
            ForEach(0..<count, id: \.self) { index in
                Circle()
                    .fill(
                        index == at
                            ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(0.35))
                    )
                    .frame(width: Metrics.Overview.dot, height: Metrics.Overview.dot)
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Words.page(at + 1, of: count))
    }
}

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
