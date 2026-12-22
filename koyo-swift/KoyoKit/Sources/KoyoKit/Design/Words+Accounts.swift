import Foundation
import KoyoWire

/// What the accounts' button and panel say, as the Mac's do (`accounts/words.rs`).
extension Words {
    static let accounts = "Accounts"
    static let notRead = "Not read yet"
    static let tapToSwitch = "Tap to switch"
    static let inUse = "In use"
    static let switchAccount = "Switches to this account"

    /// "72%", or "?" for an unknown: never 0%.
    static func percent(_ percent: Double?) -> String {
        percent.map { "\(Int($0.rounded()))%" } ?? "?"
    }

    /// How long until a window resets: "3d 7h", "2h 10m", "4m".
    static func countdown(_ left: TimeInterval) -> String {
        let minutes = max(0, Int(left)) / 60
        let (days, hours) = (minutes / 1440, minutes % 1440 / 60)
        if days > 0 { return "\(days)d \(hours)h" }
        return hours > 0 ? "\(hours)h \(minutes % 60)m" : "\(minutes)m"
    }

    /// An account's last line: how old its reading is at `now`.
    static func status(_ account: Account, at now: Date) -> String {
        guard let read = account.read else {
            return account.provider == .claude || account.inUse ? notRead : tapToSwitch
        }
        let minutes = max(0, Int(now.timeIntervalSince(read))) / 60
        return switch minutes {
        case 0: "Read just now"
        case ..<60: "Read \(minutes) min ago"
        case ..<1440: "Read \(minutes / 60) h ago"
        default: "Read \(minutes / 1440) days ago"
        }
    }

    /// What the button says aloud of the accounts in use: each one's name and how much of its
    /// week is used at `now`.
    static func usage(_ accounts: [Account], at now: Date) -> String {
        let said = accounts.map { account in
            guard let used = account.windows.first?.used(at: now) else { return account.name }
            return "\(account.name), \(percent(used)) used"
        }
        return said.formatted(.list(type: .and))
    }
}
