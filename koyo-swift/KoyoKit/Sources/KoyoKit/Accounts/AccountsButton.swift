import KoyoPhone
import KoyoWire
import SwiftUI

/// The accounts' button at the right of the home's bar, matching the Mac sidebar foot
/// (`accounts/button.rs`): always a round glass button carrying a single usage gauge icon whose
/// fill and needle reflect the highest utilization across all active providers. Tapping opens the
/// unified Accounts panel (`AccountsPanel`).
struct AccountsButton: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    /// The Mac whose accounts it shows.
    let mac: DeviceKey
    @State private var open = false

    /// The accounts in use among `accounts`, one of each provider's that has one.
    static func gauged(_ accounts: [Account]) -> [Account] {
        accounts.filter(\.inUse)
    }

    var body: some View {
        let accounts = phone.accounts[mac] ?? []
        let gauged = Self.gauged(accounts)
        TimelineView(.everyMinute) { clock in
            let peak = Self.peak(gauged, at: clock.date)
            let level = Self.level(peak.used, of: peak.provider)
            Button {
                open = true
            } label: {
                UsageGauge(
                    share: (peak.used ?? 0) / 100,
                    color: level.color(in: palette, calm: palette.text),
                    line: Metrics.Accounts.gaugeLine
                )
                .frame(width: Metrics.Accounts.ring, height: Metrics.Accounts.ring)
                .animation(.snappy, value: peak.used)
                .frame(width: Metrics.Home.barButton, height: Metrics.Home.barButton)
                .contentShape(.circle)
                .glassCircle(side: Metrics.Home.barButton)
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

    /// The percent the gauge of Google's usage is read against, as the Mac's is.
    private static let googleLine: Double = 95

    /// How near its end the week an account of `provider` has used `used` percent of is.
    static func level(_ used: Double?, of provider: Provider?) -> UsageLevel {
        UsageLevel(used, of: provider == .antigravity ? googleLine : UsageLevel.line)
    }

    /// Picks the most urgent reading across active providers (highest severity, then highest
    /// percentage).
    private static func peak(
        _ accounts: [Account],
        at now: Date
    ) -> (provider: Provider?, used: Double?) {
        var best: (provider: Provider?, used: Double?) = (nil, nil)
        var bestRank: (UsageLevel, Double) = (.unknown, -1.0)
        for account in accounts {
            let used = account.windows.first?.used(at: now)
            let rank = (level(used, of: account.provider), used ?? -1.0)
            if rank > bestRank {
                best = (account.provider, used)
                bestRank = rank
            }
        }
        return best
    }
}
