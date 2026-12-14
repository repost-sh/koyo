import SwiftUI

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
