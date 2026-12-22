import KoyoWire
import SwiftUI

/// What's asked before something that can't be undone: the question, and what's said under it,
/// if anything.
struct Confirmation: Hashable, Sendable {
    let question: String
    let detail: String?
}

extension View {
    /// Asks `asked`'s question of what `item` holds while it holds something, with one
    /// destructive answer, `answer`, which `act` does to it; any other answer, or none, lets it go.
    func confirmation<Item: Sendable>(
        about item: Binding<Item?>,
        asked: @escaping (Item) -> Confirmation?,
        answer: String,
        answerID: String,
        act: @escaping (Item) -> Void
    ) -> some View {
        confirmationDialog(
            item.wrappedValue.flatMap(asked)?.question ?? "",
            isPresented: Binding(isPresent: item),
            titleVisibility: .visible,
            presenting: item.wrappedValue
        ) { presented in
            Button(answer, role: .destructive) { act(presented) }
                .accessibilityIdentifier(answerID)
        } message: { presented in
            if let detail = asked(presented)?.detail {
                Text(detail)
            }
        }
    }

    /// Asks `asked`'s question before closing what `item` holds while it holds something, with the
    /// one answer Close, which `close` does.
    func closeConfirmation<Item: Sendable>(
        about item: Binding<Item?>,
        asked: @escaping (Item) -> Confirmation?,
        close: @escaping (Item) -> Void
    ) -> some View {
        confirmation(
            about: item,
            asked: asked,
            answer: Words.close,
            answerID: "confirm-close",
            act: close
        )
    }
}

extension Binding where Value == Bool {
    /// Whether `item` holds something; set false, it's let go.
    init<Item: Sendable>(isPresent item: Binding<Item?>) {
        self.init(
            get: { item.wrappedValue != nil },
            set: { if !$0 { item.wrappedValue = nil } }
        )
    }
}
