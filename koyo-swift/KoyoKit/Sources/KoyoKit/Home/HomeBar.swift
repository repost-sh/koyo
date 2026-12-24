import KoyoPhone
import KoyoWire
import SwiftUI

/// The home's bar, floating at the bottom as the foot of the Mac's sidebar does
/// (`shell/sidebar/foot.rs`), all of it on one line: Settings on a round glass button on the left;
/// on the right the accounts' usage, which opens the accounts to switch between them
/// (`AccountsButton`), while a Mac of the pool has any; and on the list paged by the Mac's spaces,
/// the spaces' marks in the middle of the screen, on a capsule of glass, which a finger drags
/// along to go between them (`SpaceMarks`), or over the line once there are too many to fit it.
/// While this phone calls a host again a glass pill says so, as Mail's bar says it's updating
/// (`ConnectionPill`): between the buttons, or, where the marks are there, over them, the list
/// under it staying where it is.
struct HomeBar: View {
    /// The marks of the spaces the list swipes between; none with one page.
    var marks: SpaceMarks?
    /// How wide the screen is.
    let wide: CGFloat
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let mac = phone.accountsMac(near: navigator.host)
        let accounts = mac.flatMap { phone.accounts[$0] } ?? []
        let along = marks?.along(wide, beside: AccountsButton.width(of: accounts))
        GlassEffectContainer(spacing: Metrics.Home.barGap) {
            VStack(spacing: Metrics.Home.overLine) {
                if let marks, along == nil {
                    marks
                        .accessibilityIdentifier("spaces")
                }
                line(along, accountsOf: mac)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.primary)
            .padding(.horizontal, Metrics.Home.barSide)
            .padding(.bottom, -Metrics.Home.barSink)
        }
    }

    /// The buttons at the line's sides, the accounts those of `mac`, and in its middle the marks
    /// that fit it, `along`.
    private func line(_ along: SpaceMarks?, accountsOf mac: DeviceKey?) -> some View {
        HStack(spacing: Metrics.Home.barGap) {
            settings
            Spacer(minLength: 0)
            if along == nil {
                reconnecting
                Spacer(minLength: 0)
            }
            if let mac { AccountsButton(mac: mac) }
        }
        .overlay { along?.accessibilityIdentifier("spaces") }
        .overlay(alignment: .top) {
            if along != nil {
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
