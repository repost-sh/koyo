import KoyoPhone
import KoyoWire
import SwiftUI

/// The home's bar, floating at the bottom as the foot of the Mac's sidebar does
/// (`shell/sidebar/foot.rs`), always on one line: Settings on a round glass button on the left;
/// on the right the fixed-size usage icon button (`AccountsButton`) while a Mac of the pool has
/// any accounts; and in the middle the spaces sliding dot carousel (`SpaceMarks`) when there are
/// two or more pages. While this phone calls a host again a glass pill says so (`ConnectionPill`),
/// floating cleanly above the carousel or centered between the buttons when there is one space.
struct HomeBar: View {
    /// The marks of the spaces the list swipes between; none with one page.
    var marks: SpaceMarks?
    /// How wide the screen is.
    let wide: CGFloat
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let mac = phone.accountsMac(near: navigator.host)
        let carousel = marks?.carousel(in: wide)
        GlassEffectContainer(spacing: Metrics.Home.barGap) {
            line(carousel, accountsOf: mac)
                .buttonStyle(.plain)
                .foregroundStyle(.primary)
                .padding(.horizontal, Metrics.Home.barSide)
                .padding(.bottom, -Metrics.Home.barSink)
        }
    }

    /// The buttons at the line's sides, the usage button for `mac`, and the spaces carousel in
    /// the middle.
    private func line(_ carousel: SpaceMarks?, accountsOf mac: DeviceKey?) -> some View {
        HStack(spacing: Metrics.Home.barGap) {
            settings
            Spacer(minLength: 0)
            if carousel == nil {
                reconnecting
                Spacer(minLength: 0)
            }
            if let mac { AccountsButton(mac: mac) }
        }
        .overlay { carousel?.accessibilityIdentifier("spaces") }
        .overlay(alignment: .top) {
            if carousel != nil {
                reconnecting
                    .frame(height: 0, alignment: .bottom)
                    .offset(y: -Metrics.Home.overLine)
            }
        }
    }

    /// What says this phone calls hosts again, while it does.
    private var reconnecting: ConnectionPill {
        let calling = phone.hosts.filter { $0.state == .reconnecting }
        let said = calling.isEmpty || phone.unreached(phone.hosts) != nil
        return ConnectionPill(connection: said ? nil : .calling(calling))
    }

    private var settings: some View {
        Button {
            navigator.settings = true
        } label: {
            Image(systemName: "gear")
                .font(.system(size: 22))
                .glassCircle(side: Metrics.Home.barButton)
        }
        .accessibilityLabel(Words.settings)
        .accessibilityIdentifier("settings")
    }
}
