import KoyoPhone
import KoyoWire
import SwiftUI

/// The home's bar, floating at the bottom as Rex's does (`Metrics.Home`): Settings on a round glass
/// button on the left; on the right search and the filter on one glass capsule; between them,
/// while this phone calls a host again, a glass pill that says so, as Mail's bar says it's
/// updating (`ReconnectingPill`). The filter keeps a
/// kind of session, and the host shown: All Hosts, or one of the pool's, beside its badge; and
/// offers Add Host. On the list paged by the Mac's spaces, a row over them of the spaces' marks, as
/// the Mac's sidebar has them, on a capsule of glass, which a finger drags along to go between
/// them (`SpaceMarks`). Search
/// turns the bar into a glass field, its words narrowing the home as they're typed, and a round
/// close that clears them; the dots give way to it.
struct HomeBar: View {
    @Environment(\.palette) private var palette
    /// The marks of the spaces the list swipes between; none with one page.
    var marks: SpaceMarks?
    @FocusState private var typing: Bool
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let bottom = typing ? Metrics.Home.searchKeyboardGap : -Metrics.Home.barSink
        GlassEffectContainer(spacing: Metrics.Home.barGap) {
            VStack(spacing: Metrics.Home.dotsRowGap) {
                if let marks, !navigator.searching {
                    marks
                        .accessibilityIdentifier("spaces")
                }
                HStack(spacing: Metrics.Home.barGap) {
                    if navigator.searching {
                        field
                    } else {
                        buttons
                    }
                }
            }
            .buttonStyle(.plain)
            .foregroundStyle(.primary)
            .padding(.horizontal, Metrics.Home.barSide)
            .padding(.bottom, bottom)
        }
        .onChange(of: navigator.searching) { _, now in
            if !now { typing = false }
        }
    }

    private var buttons: some View {
        @Bindable var navigator = navigator
        return Group {
            Button {
                navigator.settings = true
            } label: {
                Image(systemName: "gear")
                    .font(.system(size: 22))
                    .glassCircle(side: Metrics.Home.barButton)
            }
            .accessibilityLabel(Words.settings)
            .accessibilityIdentifier("settings")
            Spacer(minLength: 0)
            ReconnectingPill()
            Spacer(minLength: 0)
            HStack(spacing: 0) {
                Button {
                    navigator.searching = true
                } label: {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 21))
                        .frame(
                            width: Metrics.Home.barPill.width / 2,
                            height: Metrics.Home.barPill.height
                        )
                        .contentShape(.rect)
                }
                .accessibilityLabel(Words.search)
                .accessibilityIdentifier("search")
                Menu {
                    Picker(Words.filter, selection: $navigator.shown) {
                        ForEach(Directory.Shown.allCases, id: \.self) { shown in
                            Text(Words.shown(shown)).tag(shown)
                        }
                    }
                    hosts
                } label: {
                    Image(
                        systemName: navigator.shown == .all && navigator.host == nil
                            ? "line.3.horizontal.decrease"
                            : "line.3.horizontal.decrease.circle.fill"
                    )
                    .font(.system(size: 19))
                    .frame(
                        width: Metrics.Home.barPill.width / 2,
                        height: Metrics.Home.barPill.height
                    )
                    .contentShape(.rect)
                }
                .accessibilityLabel(Words.filter)
                .accessibilityIdentifier("filter")
            }
            .glassCapsule(interactive: true)
        }
    }

    /// The host shown: every host, or one of the pool's, each beside its badge; then Add Host.
    private var hosts: some View {
        @Bindable var navigator = navigator
        return Section(Words.hosts) {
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
    }

    private var field: some View {
        @Bindable var navigator = navigator
        return Group {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(palette.muted)
                    .accessibilityHidden(true)
                TextField(Words.search, text: $navigator.query)
                    .focused($typing)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                    .onSubmit {
                        typing = false
                        navigator.blurSearch()
                    }
                    .accessibilityIdentifier("search-field")
            }
            .padding(.horizontal, 16)
            .frame(height: Metrics.Home.barButton)
            .contentShape(.capsule)
            .onTapGesture { typing = true }
            .glassCapsule(interactive: true)
            .onAppear { typing = true }
            .task {
                await Task.yield()
                if navigator.searching, !typing { typing = true }
            }
            Button {
                typing = false
                navigator.dismissSearch()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 17, weight: .semibold))
                    .glassCircle(side: Metrics.Home.barButton)
            }
            .accessibilityLabel(Words.close)
            .accessibilityIdentifier("close-search")
        }
    }
}
