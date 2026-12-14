import KoyoPhone
import KoyoWire
import SwiftUI

/// The app's one window: first launch until the person says they have Tailscale, then the join
/// screen while this phone is in no pool, else the pool's projects, from where Your devices'
/// **Join…** opens the same join screen. A phone out of the pool waits while it starts again
/// under a new key, then comes back to the join screen: a key out of the pool joins nothing, so
/// nothing is scanned until the new one is. Every screen under it finds `phone` and `scanner` in
/// its environment.
public struct RootView: View {
    private let phone: Phone
    private let scanner: any CodeScanner
    @AppStorage(Preferences.tailscaleAcknowledged) private var tailscaleAcknowledged: Bool

    public init(phone: Phone, scanner: any CodeScanner) {
        self.phone = phone
        self.scanner = scanner
    }

    public var body: some View {
        Group {
            if !tailscaleAcknowledged {
                FirstLaunchView { tailscaleAcknowledged = true }
            } else if let failure = phone.failure {
                Text(failure)
                    .padding()
            } else {
                switch phone.state {
                case nil, .removed:
                    ProgressView()
                case .alone:
                    JoinView()
                case .member:
                    HomeView(phone: phone)
                        .overlay(alignment: .bottom) {
                            if let arrival = phone.arrival {
                                Text(Words.joined(arrival))
                                    .padding(.horizontal, 16)
                                    .padding(.vertical, 10)
                                    .background(.regularMaterial, in: .capsule)
                                    .padding(.bottom, 24)
                                    .accessibilityIdentifier("notice")
                                    .transition(.opacity)
                            }
                        }
                        .animation(.default, value: phone.arrival?.name)
                }
            }
        }
        .environment(phone)
        .environment(\.codeScanner, scanner)
        .task { if phone.state == nil, phone.failure == nil { phone.start() } }
    }
}
