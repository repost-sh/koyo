import KoyoPhone
import KoyoWire
import SwiftUI

extension View {
    /// Follows the checkout of the worktree `place` names on `phone` (`Phone.checkouts`) `shown`.
    func followingCheckout(
        of place: LayoutKey?,
        on phone: Phone,
        while shown: Bool
    ) -> some View {
        modifier(CheckoutFollowing(phone: phone, place: shown ? place : nil))
    }
}

/// Follows one checkout at a time, and lets it go as another takes its place or none does; one
/// whose host couldn't be asked is asked for again as the host's state changes.
private struct CheckoutFollowing: ViewModifier {
    let phone: Phone
    let place: LayoutKey?
    @State private var follow = Follow()

    func body(content: Content) -> some View {
        content
            .onChange(of: Asked(place: place, state: state), initial: true) { _, asked in
                follow.turn(to: asked.place, on: phone)
            }
            .onDisappear { follow.turn(to: nil, on: phone) }
    }

    private var state: DeviceState? {
        place.flatMap { phone.device($0.host)?.state }
    }

    /// What the checkout is asked for again on.
    private struct Asked: Equatable {
        let place: LayoutKey?
        let state: DeviceState?
    }

    /// The checkout followed on the core, taken toward the one wanted one request at a time, so
    /// letting go and following again never reach it out of order.
    @MainActor
    private final class Follow {
        private var wanted: LayoutKey?
        private var followed: LayoutKey?
        private var turning: Task<Void, Never>?

        func turn(to place: LayoutKey?, on phone: Phone) {
            wanted = place
            guard turning == nil, followed != wanted else { return }
            turning = Task {
                defer { turning = nil }
                while followed != wanted {
                    if let held = followed {
                        _ = await phone.perform(
                            .leaveCheckout(host: held.host, worktree: held.worktree)
                        )
                        followed = nil
                    } else if let next = wanted {
                        let asked = PhoneRequest.checkout(host: next.host, worktree: next.worktree)
                        guard await phone.perform(asked) == nil else { return }
                        followed = next
                    }
                }
            }
        }
    }
}
