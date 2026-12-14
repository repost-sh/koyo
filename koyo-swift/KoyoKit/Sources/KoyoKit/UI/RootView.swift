import SwiftUI

/// The app's one window: first launch until the person says they have Tailscale, then the join
/// screen while this phone is in no pool, else the pool's projects, from where Your devices'
/// **Join…** opens the same join screen. A phone out of the pool waits while it starts again
/// under a new key, then comes back to the join screen: a key out of the pool joins nothing, so
/// nothing is scanned until the new one is.
public struct RootView: View {
    @State private var phone: Phone
    private let scanner: any CodeScanner
    @AppStorage(Preferences.tailscaleAcknowledged) private var tailscaleAcknowledged: Bool

    public init(phone: Phone, scanner: any CodeScanner) {
        _phone = State(initialValue: phone)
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
                    JoinView(phone: phone, scanner: scanner)
                case .member:
                    HomeView(phone: phone, scanner: scanner)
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
        .task { if phone.state == nil, phone.failure == nil { phone.start() } }
    }
}

extension View {
    /// A line across the top of a screen: what keeps the screen from working as it should.
    func banner() -> some View {
        padding(8).frame(maxWidth: .infinity).background(.regularMaterial)
    }
}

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

/// What the phone says first: that it needs Tailscale, signed in as on the computers.
struct FirstLaunchView: View {
    let acknowledged: () -> Void
    @Environment(\.openURL) private var openURL

    /// Tailscale's page in the App Store.
    private static let tailscale = URL(string: "https://apps.apple.com/app/tailscale/id1470499037")

    var body: some View {
        VStack(spacing: 24) {
            Spacer()
            Text(Words.tailscale)
                .font(.title3)
                .multilineTextAlignment(.center)
            Spacer()
            if let tailscale = Self.tailscale {
                Button(Words.getTailscale) { openURL(tailscale) }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
            }
            Button(Words.haveTailscale, action: acknowledged)
                .controlSize(.large)
        }
        .padding(32)
    }
}

/// The camera, and what to scan with it: a code a host shows. A code is tried once; it's tried
/// again only after another was scanned, so one held in view doesn't spend its tries. Once a
/// code joined, `joined` is called: from inside a pool, it closes the screen.
struct JoinView: View {
    let phone: Phone
    let scanner: any CodeScanner
    var joined: () -> Void = {}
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
