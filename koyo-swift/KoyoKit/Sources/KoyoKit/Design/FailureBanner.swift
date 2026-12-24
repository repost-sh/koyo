import KoyoPhone
import KoyoWire
import SwiftUI

/// What asking a host something last failed with, in the phone's words, as a line across the top
/// of a screen; nothing while nothing failed, while the pool doesn't list the host, or while it's out
/// of reach, which a pill says (`ConnectionPill`).
struct FailureBanner: View {
    let failure: PhoneFailure?
    let host: Device?
    @Environment(Phone.self) private var phone

    var body: some View {
        if let failure, let host, phone.unreached([host]) == nil {
            Text(Words.failed(failure, host: host))
                .banner()
        }
    }
}
