import SwiftUI

/// The line over a session whose host was set up again, in the phone's words (`Words.hostLine`). One
/// out of reach or called again is said by `ConnectionPill`.
struct HostLine: View {
    let words: String

    var body: some View {
        Text(words)
            .font(.callout)
            .banner()
    }
}
