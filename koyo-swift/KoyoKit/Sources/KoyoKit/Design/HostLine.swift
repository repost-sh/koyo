import SwiftUI

/// The line over a session while its host isn't connected, in the phone's words
/// (`Words.hostLine`), beside a spinner while the phone calls it again.
struct HostLine: View {
    let words: String
    let calling: Bool

    var body: some View {
        Standing(words: words, working: calling)
            .font(.callout)
            .banner()
    }
}
