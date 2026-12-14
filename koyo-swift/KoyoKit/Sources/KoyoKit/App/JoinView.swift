import KoyoPhone
import KoyoWire
import SwiftUI

/// The camera, and what to scan with it: a code a host shows. A code is tried once; it's tried
/// again only after another was scanned, so one held in view doesn't spend its tries. Once a
/// code joined, `joined` is called: from inside a pool, it closes the screen.
struct JoinView: View {
    var joined: () -> Void = {}
    @Environment(Phone.self) private var phone
    @Environment(\.codeScanner) private var scanner
    @State private var tried: String?
    @State private var joining = false
    @State private var message: JoinMessage?

    var body: some View {
        VStack(spacing: 0) {
            scanner.view { code in join(code) }
                .overlay { if joining { ProgressView().tint(.white) } }
            VStack(spacing: 12) {
                Text(Words.scan)
                    .font(.headline)
                    .multilineTextAlignment(.center)
                if let message {
                    Text(message.text)
                        .foregroundStyle(.red)
                        .multilineTextAlignment(.center)
                        .accessibilityIdentifier("join-message")
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity)
            .background(.background)
        }
    }

    private func join(_ code: String) {
        guard !joining, code != tried else { return }
        tried = code
        joining = true
        message = nil
        Task {
            switch await phone.ask(.join(code: code)) {
            case .success: joined()
            case .failure(let failure): message = JoinMessage(failure)
            case nil: break
            }
            joining = false
        }
    }
}
