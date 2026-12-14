import SwiftUI

/// Words that say how something stands, beside a spinner while it's under way, as the Mac's
/// checklist lines say them: a host "Reconnecting" while this phone calls it again. The spinner
/// adds nothing to what the words say aloud.
struct Standing: View {
    let words: String
    let working: Bool

    var body: some View {
        HStack(spacing: 6) {
            if working {
                ProgressView().controlSize(.mini).accessibilityHidden(true)
            }
            Text(words)
        }
    }
}
