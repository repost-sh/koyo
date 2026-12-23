import SwiftUI
import UIKit

extension View {
    /// Says `trouble`, what the person can't do and why, while it `isPresented`, with Settings a
    /// touch away when that's `inSettings`: something they keep from the app there.
    func trouble(
        _ trouble: Confirmation?,
        inSettings: Bool,
        isPresented: Binding<Bool>
    ) -> some View {
        modifier(Trouble(trouble: trouble, inSettings: inSettings, isPresented: isPresented))
    }
}

private struct Trouble: ViewModifier {
    let trouble: Confirmation?
    let inSettings: Bool
    @Binding var isPresented: Bool
    @Environment(\.openURL) private var openURL

    func body(content: Content) -> some View {
        content.alert(
            trouble?.question ?? "",
            isPresented: $isPresented,
            presenting: trouble
        ) { _ in
            if inSettings, let settings = URL(string: UIApplication.openSettingsURLString) {
                Button(Words.openSettings) { openURL(settings) }
                Button(Words.cancel, role: .cancel) {}
            }
        } message: { trouble in
            Text(trouble.detail ?? "")
        }
    }
}
