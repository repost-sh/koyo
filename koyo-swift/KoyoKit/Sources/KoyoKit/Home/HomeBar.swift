import SwiftUI

/// The home's bar, floating at the bottom as Rex's does (`Metrics.Home`): Settings on a round glass
/// button on the left; on the right search and the filter on one glass capsule, then the overview
/// on a round one. Search turns the bar into a glass field, its words narrowing the home as they're
/// typed, and a round close that clears them.
struct HomeBar: View {
    @Binding var query: String
    @Binding var searching: Bool
    @Binding var shown: Directory.Shown
    @FocusState private var typing: Bool
    @Environment(Navigator.self) private var navigator

    var body: some View {
        GlassEffectContainer(spacing: Metrics.Home.barGap) {
            HStack(spacing: Metrics.Home.barGap) {
                if searching {
                    field
                } else {
                    buttons
                }
            }
            .buttonStyle(.plain)
            .foregroundStyle(.primary)
            .padding(.horizontal, Metrics.Home.barSide)
            .padding(.bottom, -Metrics.Home.barSink)
        }
    }

    private var buttons: some View {
        Group {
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
            HStack(spacing: 0) {
                Button {
                    searching = true
                    typing = true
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
                    Picker(Words.filter, selection: $shown) {
                        ForEach(Directory.Shown.allCases, id: \.self) { shown in
                            Text(Words.shown(shown)).tag(shown)
                        }
                    }
                } label: {
                    Image(
                        systemName: shown == .all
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
            .glassEffect(.regular.interactive(), in: .capsule)
            Button {
                navigator.open(.overview)
            } label: {
                Image(systemName: "eye")
                    .font(.system(size: 20))
                    .glassCircle(side: Metrics.Home.barButton)
            }
            .accessibilityLabel(Words.allSessions)
            .accessibilityIdentifier("switcher")
        }
    }

    private var field: some View {
        Group {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(Palette.muted)
                    .accessibilityHidden(true)
                TextField(Words.search, text: $query)
                    .focused($typing)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                    .accessibilityIdentifier("search-field")
            }
            .padding(.horizontal, 16)
            .frame(height: Metrics.Home.barButton)
            .glassEffect(.regular.interactive(), in: .capsule)
            Button {
                query = ""
                searching = false
                typing = false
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
