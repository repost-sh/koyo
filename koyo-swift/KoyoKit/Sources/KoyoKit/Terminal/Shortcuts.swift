import SwiftUI

/// A chord the key bar's Command key sends: what it does, as the shell reads it, the chord the
/// engine reads, and the keys a person would press for it.
struct Shortcut: Hashable, Sendable {
    let title: String
    let chord: String
    let keys: String

    static let all = [
        Shortcut(title: "Interrupt", chord: "ctrl+c", keys: "Control-C"),
        Shortcut(title: "End of Input", chord: "ctrl+d", keys: "Control-D"),
        Shortcut(title: "Suspend", chord: "ctrl+z", keys: "Control-Z"),
        Shortcut(title: "Clear Screen", chord: "ctrl+l", keys: "Control-L"),
        Shortcut(title: "Search History", chord: "ctrl+r", keys: "Control-R"),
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
                    ToolbarItem(placement: .cancellationAction) {
                        Button(Words.cancel, systemImage: "xmark") { dismiss() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(Words.send, systemImage: "arrow.up") {
                            input.paste(text)
                            input.press(.named("enter"))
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
