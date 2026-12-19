import KoyoPhone
import KoyoWire
import SwiftUI

/// The layouts the phone follows (`Phone.layouts`): of each worktree with sessions open, from the
/// Mac where its project lives, so the page of a session a tab of it shows draws the tab's panes
/// as it opens; each let go of once its worktree has none open. The core keeps one followed as
/// the Mac's app comes and goes; one that couldn't be asked for is asked again as a host's state
/// changes.
struct LayoutFollowing: ViewModifier {
    let phone: Phone
    @State private var followed: Set<LayoutKey> = []

    func body(content: Content) -> some View {
        let open = Directory(unordered: phone).repos.flatMap(\.places).map {
            LayoutKey(host: $0.worktree.host, worktree: $0.worktree.id)
        }
        content.task(id: Asked(open: Set(open), states: phone.hosts.map(\.state))) {
            await follow(Set(open))
        }
    }

    /// Follows the layouts of `open`, and lets go of the others followed.
    private func follow(_ open: Set<LayoutKey>) async {
        for key in followed.subtracting(open) {
            _ = await phone.perform(.leaveLayout(host: key.host, worktree: key.worktree))
            followed.remove(key)
        }
        for key in open.subtracting(followed) {
            if await phone.perform(.layout(host: key.host, worktree: key.worktree)) == nil {
                followed.insert(key)
            }
        }
    }

    /// What the layouts are asked for again on: the worktrees with sessions open, and the hosts'
    /// states.
    private struct Asked: Equatable {
        let open: Set<LayoutKey>
        let states: [DeviceState]
    }
}

extension View {
    /// Follows the layout of each worktree with sessions open on `phone`.
    func followingLayouts(of phone: Phone) -> some View {
        modifier(LayoutFollowing(phone: phone))
    }
}
