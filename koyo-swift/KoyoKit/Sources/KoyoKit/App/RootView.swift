import KoyoPhone
import KoyoWire
import SwiftUI

/// The app's one window: first launch until the person says they have Tailscale, then the join
/// screen while this phone is in no pool, else the pool's projects, from where Your devices'
/// **Join…** opens the same join screen. A phone out of the pool waits while it starts again
/// under a new key, then comes back to the join screen: a key out of the pool joins nothing, so
/// no code is taken until the new one is. Every screen under it finds `phone` in its
/// environment, and the colours of the theme of the pool's first Mac, Koyo's own before one comes
/// (`Themed`). How much of an agent's work a chat shows, as Settings has it, and the appearance
/// the phone shows are told the phone as it starts and each time they change. As the app comes back
/// to the front, and as the network the phone is on changes, its hosts are reached again.
public struct RootView: View {
    private let phone: Phone
    @AppStorage(Preferences.tailscaleAcknowledged) private var tailscaleAcknowledged: Bool
    @AppStorage(Preferences.chatVerbosity) private var verbosity: VerbosityPreset
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.scenePhase) private var scenePhase

    public init(phone: Phone) {
        self.phone = phone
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
        .themed(phone.theme(near: nil))
        .environment(phone)
        .onChange(of: verbosity, initial: true) { _, chosen in
            phone.verbosity = chosen
        }
        .onChange(of: colorScheme, initial: true) { _, shown in
            phone.dark = shown == .dark
        }
        .onChange(of: scenePhase) { was, _ in
            guard was == .background else { return }
            Task { await phone.reconnect() }
        }
        .task { await phone.followNetwork() }
        .task {
            TerminalGPU.warm()
            if phone.state == nil, phone.failure == nil { phone.start() }
        }
    }
}
