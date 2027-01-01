import KoyoPhone
import KoyoWire
import SwiftUI

/// The accounts of the Mac `mac`, as its own panel lists them (`accounts/panel.rs`): each
/// provider's under its mark; an account its name, a dot beside the one in use, its plan, then a
/// line for each window of its usage, its name, a bar, the percent and how long until it resets,
/// and how old the reading is. A tap on another makes it the one in use, a Claude account for
/// every device of the pool: a spinner stands for its dot until the Mac says so, and why it
/// wasn't, when it wasn't, under them all. More than the screen holds scroll.
struct AccountsPanel: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    let mac: DeviceKey
    /// The columns of a window's name, its percent and its countdown, as the text's size sets them.
    @ScaledMetric(relativeTo: .footnote) private var nameWidth = Metrics.Accounts.nameWidth
    @ScaledMetric(relativeTo: .footnote) private var percentWidth = Metrics.Accounts.percentWidth
    @ScaledMetric(relativeTo: .footnote) private var leftWidth = Metrics.Accounts.leftWidth
    @State private var switching: AccountPick?
    @State private var failure: PhoneFailure?

    var body: some View {
        ViewThatFits(in: .vertical) {
            list
            ScrollView { list }
        }
        .frame(width: Metrics.Accounts.width)
    }

    private var list: some View {
        let accounts = phone.accounts[mac] ?? []
        return TimelineView(.everyMinute) { clock in
            VStack(alignment: .leading, spacing: 0) {
                ForEach([Provider.claude, .antigravity, .grok], id: \.id) { provider in
                    let theirs = accounts.filter { $0.provider == provider }
                    if !theirs.isEmpty {
                        ProviderMark(
                            provider: provider,
                            size: Metrics.Accounts.heading,
                            framed: false
                        )
                        .padding(.leading, Metrics.Accounts.indent)
                        .padding(.top, Metrics.Accounts.rowInset)
                        ForEach(theirs, id: \.pick) { account in
                            row(account, at: clock.date)
                        }
                    }
                }
                if let failure {
                    Text(Words.failed(failure, host: phone.device(mac)))
                        .font(.footnote)
                        .foregroundStyle(palette.failed)
                        .padding(.leading, Metrics.Accounts.indent)
                        .padding(.vertical, Metrics.Accounts.rowInset)
                        .accessibilityIdentifier("accounts-failure")
                }
            }
        }
        .buttonStyle(.plain)
        .padding(Metrics.Accounts.inset)
    }

    /// `account` at `now`: a button that makes it the one in use while it isn't.
    private func row(_ account: Account, at now: Date) -> some View {
        Group {
            if account.inUse {
                block(account, at: now)
            } else {
                Button {
                    pick(account)
                } label: {
                    block(account, at: now)
                }
                .accessibilityHint(Words.switchAccount)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityValue(account.inUse ? Words.inUse : "")
        .accessibilityIdentifier("account-\(account.id)")
    }

    /// `account`'s name and plan, its usage and how old the reading of it is at `now`.
    private func block(_ account: Account, at now: Date) -> some View {
        VStack(alignment: .leading, spacing: Metrics.Accounts.lineGap) {
            HStack(spacing: 0) {
                ZStack { dot(account) }
                    .frame(width: Metrics.Accounts.indent, alignment: .leading)
                Text(account.name)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                Spacer(minLength: Metrics.Accounts.lineGap)
                if let plan = account.plan { badge(plan) }
            }
            Group {
                ForEach(account.windows.indices, id: \.self) { index in
                    usage(account.windows[index], at: now)
                }
                Text(Words.status(account, at: now))
                    .foregroundStyle(palette.muted)
            }
            .font(.footnote)
            .padding(.leading, Metrics.Accounts.indent)
        }
        .padding(.vertical, Metrics.Accounts.rowInset)
        .contentShape(.rect)
    }

    /// What stands before an account's name: a dot for the one in use, a spinner while it's being
    /// made that.
    @ViewBuilder private func dot(_ account: Account) -> some View {
        if switching == account.pick {
            ProgressView()
                .controlSize(.mini)
        } else if account.inUse {
            Circle()
                .fill(palette.accent)
                .frame(width: Metrics.Accounts.dot, height: Metrics.Accounts.dot)
        }
    }

    private func badge(_ plan: String) -> some View {
        Text(plan)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.accent)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(palette.accent.opacity(0.2), in: .rect(cornerRadius: 5))
            .fixedSize()
    }

    /// `window` at `now`: its name, a bar, the percent and the countdown, each in a column that
    /// lines up with every other account's.
    private func usage(_ window: Account.Window, at now: Date) -> some View {
        let used = window.used(at: now)
        let left = window.resets(after: now)?.timeIntervalSince(now)
        return HStack(spacing: Metrics.Accounts.columnGap) {
            Text(window.name)
                .foregroundStyle(palette.muted)
                .minimumScaleFactor(0.8)
                .frame(width: nameWidth, alignment: .leading)
            bar(used)
            Text(Words.percent(used))
                .fontWeight(.semibold)
                .foregroundStyle(UsageLevel(used) == .over ? palette.failed : palette.text)
                .frame(width: percentWidth, alignment: .trailing)
            Text(left.map(Words.countdown) ?? "")
                .foregroundStyle(palette.muted)
                .frame(width: leftWidth, alignment: .trailing)
        }
        .lineLimit(1)
        .monospacedDigit()
    }

    private func bar(_ used: Double?) -> some View {
        Capsule()
            .fill(palette.text.opacity(0.1))
            .overlay(alignment: .leading) {
                GeometryReader { track in
                    Capsule()
                        .fill(UsageLevel(used).color(in: palette, calm: palette.accent))
                        .frame(width: track.size.width * ((used ?? 0) / 100).clamped(to: 0...1))
                }
            }
            .frame(height: Metrics.Accounts.bar)
    }

    /// Makes `account` the one in use, as the Mac then says.
    private func pick(_ account: Account) {
        guard switching == nil else { return }
        switching = account.pick
        failure = nil
        Task {
            failure = await phone.pick(account, on: mac)
            switching = nil
        }
    }
}
