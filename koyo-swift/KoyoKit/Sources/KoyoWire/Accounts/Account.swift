import Foundation

/// An account a Mac's chats may run as (`koyo_app_api::accounts::PickableAccount`): Claude's or
/// Google Antigravity's, whether it's the one in use, and its usage as last read.
package struct Account: Decodable, Hashable, Sendable {
    /// What a pick names it by among its provider's.
    package let id: String
    package let provider: Provider
    /// Its email, or its profile's label when that's not known.
    package let name: String
    /// Whether it's the one its provider's chats run as.
    package let inUse: Bool
    /// Its subscription, where its provider says.
    package let plan: String?
    /// The 7 days first, then the 5 hours, then each limit of some models alone; none until its
    /// usage is read.
    package let windows: [Window]
    /// When its usage was last read, in milliseconds since the epoch.
    package let readAt: UInt64?

    package init(
        id: String,
        provider: Provider,
        name: String,
        inUse: Bool,
        plan: String? = nil,
        windows: [Window] = [],
        readAt: UInt64? = nil
    ) {
        self.id = id
        self.provider = provider
        self.name = name
        self.inUse = inUse
        self.plan = plan
        self.windows = windows
        self.readAt = readAt
    }

    /// When its usage was last read.
    package var read: Date? { readAt.map(Date.init(milliseconds:)) }

    /// What picks it.
    package var pick: AccountPick { AccountPick(provider: provider.id, id: id) }

    /// One window of its usage.
    package struct Window: Decodable, Hashable, Sendable {
        /// "7 days", "5 hours", or the models a limit of some alone counts.
        package let name: String
        /// Percent used, as last read; nil when the reading didn't say.
        package let percent: Double?
        /// When it resets, in milliseconds since the epoch.
        package let resetsAt: UInt64?

        package init(name: String, percent: Double?, resetsAt: UInt64?) {
            self.name = name
            self.percent = percent
            self.resetsAt = resetsAt
        }

        /// When it resets, while that's to come at `now`.
        package func resets(after now: Date) -> Date? {
            resetsAt.map(Date.init(milliseconds:)).flatMap { $0 > now ? $0 : nil }
        }

        /// The percent used at `now`: none of it once its reset has passed.
        package func used(at now: Date) -> Double? {
            resetsAt != nil && resets(after: now) == nil ? 0 : percent
        }
    }
}

/// The account a pick makes the one in use, by its provider and its id there.
package struct AccountPick: Encodable, Hashable, Sendable {
    package let provider: String
    package let id: String
}

extension Date {
    fileprivate init(milliseconds: UInt64) {
        self.init(timeIntervalSince1970: Double(milliseconds) / 1000)
    }
}
