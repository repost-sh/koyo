import SwiftUI

/// Writing a command at length before it's sent: several lines, dictated or pasted, then Send
/// pastes it into the terminal as its program reads a paste, and presses Return.
struct ComposeSheet: View {
    @Environment(\.palette) private var palette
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
                .background(palette.canvas)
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
