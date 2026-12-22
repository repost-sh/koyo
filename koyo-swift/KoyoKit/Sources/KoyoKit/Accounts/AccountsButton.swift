import KoyoPhone
import KoyoWire
import SwiftUI

/// The accounts' button at the right of the home's bar, as at the foot of the Mac's sidebar
/// (`accounts/button.rs`): on a round glass button a ring of how much of its week the account in
/// use has used; with an account of both Claude's and Google's in use, on a glass capsule a ring
/// of each beside its provider's mark. It opens the accounts over it (`AccountsPanel`).
struct AccountsButton: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    /// The Mac whose accounts it shows.
    let mac: DeviceKey
    @State private var open = false

    /// The accounts in use among `accounts`, one of each provider's that has one, which the
    /// button shows.
    static func gauged(_ accounts: [Account]) -> [Account] {
        accounts.filter(\.inUse)
    }

    /// How wide the button stands for `accounts`.
    static func width(of accounts: [Account]) -> CGFloat {
        gauged(accounts).count > 1 ? Metrics.Home.barPill.width : Metrics.Home.barButton
    }

    var body: some View {
        let accounts = phone.accounts[mac] ?? []
        let gauged = Self.gauged(accounts)
        TimelineView(.everyMinute) { clock in
            Button {
                open = true
            } label: {
                HStack(spacing: Metrics.Accounts.gaugeGap) {
                    if gauged.count > 1 {
                        ForEach(gauged, id: \.pick) { account in
                            HStack(spacing: Metrics.Accounts.markGap) {
                                ProviderMark(
                                    provider: account.provider,
                                    size: Metrics.Accounts.gaugeMark,
                                    framed: false
                                )
                                ring(account, at: clock.date, side: Metrics.Accounts.gauge)
                            }
                        }
                    } else {
                        ring(gauged.first, at: clock.date, side: Metrics.Accounts.ring)
                    }
                }
                .frame(width: Self.width(of: accounts), height: Metrics.Home.barButton)
                .contentShape(.capsule)
                .glassCapsule(interactive: true)
            }
            .accessibilityLabel(Words.accounts)
            .accessibilityValue(Words.usage(gauged, at: clock.date))
            .accessibilityIdentifier("accounts")
        }
        .popover(isPresented: $open) {
            AccountsPanel(mac: mac)
                .presentationCompactAdaptation(.popover)
        }
    }

    /// The percent the ring of Google's usage is read against, as the Mac's is.
    private static let googleLine: Double = 95

    /// How near its end the week an account of `provider` has used `used` percent of is, as its
    /// ring says it.
    static func level(_ used: Double?, of provider: Provider?) -> UsageLevel {
        UsageLevel(used, of: provider == .antigravity ? googleLine : UsageLevel.line)
    }

    /// How much of its week `account` has used at `now`, round a ring `side` across.
    private func ring(_ account: Account?, at now: Date, side: CGFloat) -> some View {
        let used = account?.windows.first?.used(at: now)
        let level = Self.level(used, of: account?.provider)
        return RingGauge(
            share: (used ?? 0) / 100,
            color: level.color(in: palette, calm: palette.text),
            line: Metrics.Accounts.ringLine
        )
        .padding(Metrics.Accounts.ringLine / 2)
        .frame(width: side, height: side)
        .animation(.snappy, value: used)
    }
}
