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

/// Writing a command at length before it's sent: several lines, dictated or pasted, then Send
/// pastes it into the terminal as its program reads a paste, and presses Return.
struct ComposeSheet: View {
    let input: TerminalInput
    @State private var text = ""
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            TextEditor(text: $text)
                .font(.body.monospaced())
                .focused($focused)
                .scrollContentBackground(.hidden)
                .padding(.horizontal, 12)
                .background(Palette.canvas)
                .accessibilityIdentifier("compose-text")
                .navigationTitle(Words.compose)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    SheetCancel { dismiss() }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(Words.send, systemImage: "arrow.up") {
                            input.paste(text)
                            input.press(.named(.enter))
                            dismiss()
                        }
                        .disabled(text.isEmpty)
                        .accessibilityIdentifier("compose-send")
                    }
                }
        }
        .presentationDetents([.medium, .large])
        .onAppear { focused = true }
    }
}
