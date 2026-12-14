import SwiftUI

/// A chord the key bar's Command key sends: what it does, as the shell reads it, the chord the
/// engine reads, and the keys a person would press for it.
struct Shortcut: Hashable, Sendable {
    let title: String
    let chord: String
    let keys: String

    static let all = [
        Shortcut(title: Words.interrupt, chord: "ctrl+c", keys: Words.control("C")),
        Shortcut(title: Words.endOfInput, chord: "ctrl+d", keys: Words.control("D")),
        Shortcut(title: Words.suspend, chord: "ctrl+z", keys: Words.control("Z")),
        Shortcut(title: Words.clearScreen, chord: "ctrl+l", keys: Words.control("L")),
        Shortcut(title: Words.searchHistory, chord: "ctrl+r", keys: Words.control("R")),
    ]
}

/// The Command key's menu: each shortcut, its keys under it.
struct ShortcutsMenu: View {
    let input: TerminalInput

    var body: some View {
        ForEach(Shortcut.all, id: \.self) { shortcut in
            Button {
                input.send(shortcut.chord)
            } label: {
                Text(shortcut.title)
                Text(shortcut.keys)
            }
        }
    }
}
