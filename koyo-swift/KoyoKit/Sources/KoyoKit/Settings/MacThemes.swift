import KoyoPhone
import KoyoWire
import SwiftUI

/// The colour themes of the Mac `host`, as its settings say it picked them: one menu for the dark
/// appearance and one for the light, each theme under its family, a family of one by its name.
/// A pick sets the Mac's theme, which its look then brings back to every phone.
struct MacThemes: View {
    let host: Device
    let picked: PickedThemes
    let choices: [ThemeChoice]
    @Environment(Phone.self) private var phone

    var body: some View {
        Section {
            menu(Words.darkTheme, dark: true)
            menu(Words.lightTheme, dark: false)
        } header: {
            Text(Words.theme(of: host.name))
        } footer: {
            Text(Words.themeAbout)
        }
    }

    /// The menu of the themes for the dark appearance when `dark`, else the light, called `title`.
    private func menu(_ title: String, dark: Bool) -> some View {
        let current = picked.picked(dark: dark)
        let families = Self.families(choices.filter { $0.dark == dark })
        return LabeledContent(title) {
            Menu(choices.first { $0.id == current }?.name ?? "") {
                ForEach(families, id: \.first?.id) { family in
                    if family.count == 1, let only = family.first {
                        item(only, label: only.name, current: current)
                    } else if let first = family.first {
                        Menu(first.family) {
                            ForEach(family) { item($0, label: $0.variant, current: current) }
                        }
                    }
                }
            }
            .accessibilityIdentifier(dark ? "dark-theme" : "light-theme")
        }
    }

    /// The row picking `theme`, reading `label`, checked when it's the one `current` names.
    private func item(_ theme: ThemeChoice, label: String, current: String) -> some View {
        Button {
            Task { _ = await phone.pickTheme(theme.id, on: host.key) }
        } label: {
            if theme.id == current {
                Label(label, systemImage: "checkmark")
            } else {
                Text(label)
            }
        }
    }

    /// `themes` in runs of one family each, in their order.
    private static func families(_ themes: [ThemeChoice]) -> [[ThemeChoice]] {
        themes.reduce(into: []) { runs, theme in
            if let last = runs.last?.last, last.family == theme.family {
                runs[runs.count - 1].append(theme)
            } else {
                runs.append([theme])
            }
        }
    }
}
