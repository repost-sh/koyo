import KoyoWire
import SwiftUI

/// What asking a host something last failed with, in the phone's words, as a line across the top
/// of a screen; nothing while nothing failed, or while the pool doesn't list the host.
struct FailureBanner: View {
    let failure: PhoneFailure?
    let host: Device?

    var body: some View {
        if let failure, let host {
            Text(Words.failed(failure, host: host))
                .banner()
        }
    }
}
