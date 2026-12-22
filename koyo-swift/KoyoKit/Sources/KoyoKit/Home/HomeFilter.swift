import KoyoPhone
import KoyoWire
import SwiftUI

/// What the home's list keeps, on the line of a space's name: a kind of session, and the host
/// shown, All Hosts, or one of the pool's, beside its badge; and it offers Add Host. Its glyph is
/// filled while the list is narrowed.
struct HomeFilter: View {
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        @Bindable var navigator = navigator
        let narrowed = navigator.shown != .all || navigator.host != nil
        Menu {
            Picker(Words.filter, selection: $navigator.shown) {
                ForEach(Directory.Shown.allCases, id: \.self) { shown in
                    Text(Words.shown(shown)).tag(shown)
                }
            }
            Section(Words.hosts) {
                Picker(Words.hosts, selection: $navigator.host) {
                    Label(Words.allHosts, systemImage: "square.stack.3d.up")
                        .tag(DeviceKey?.none)
                    ForEach(phone.hosts) { host in
                        Label(host.name, systemImage: host.glyph).tag(Optional(host.key))
                    }
                }
                .pickerStyle(.inline)
                Button(Words.addHost, systemImage: "plus") { navigator.joining = true }
                    .accessibilityIdentifier("add-host")
            }
        } label: {
            Image(
                systemName: narrowed
                    ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease"
            )
            .font(Metrics.Home.filter)
            .frame(width: Metrics.Home.titleRow, height: Metrics.Home.titleRow)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Words.filter)
        .accessibilityIdentifier("filter")
    }
}
