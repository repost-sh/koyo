import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's coordinated swarm summary on its info page; tapping opens the full `SwarmSheet`.
struct SwarmInfo: View {
    @Environment(\.palette) private var palette
    let swarm: Swarm
    let host: DeviceKey
    let provider: Provider?
    @State private var open = false

    private var workingCount: Int {
        swarm.members.filter { $0.state == .working }.count
    }

    var body: some View {
        Section("Swarm") {
            Button {
                open = true
            } label: {
                HStack(spacing: Metrics.Info.markGap) {
                    Image(systemName: "person.3.sequence.fill")
                        .foregroundStyle(palette.accent)
                        .frame(width: Metrics.Info.mark)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(swarm.title.isEmpty ? "Swarm Board" : swarm.title)
                            .foregroundStyle(palette.text)
                        Text(summaryLine)
                            .font(.footnote)
                            .foregroundStyle(palette.muted)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if workingCount > 0 {
                        Spinner(pace: .agent)
                    } else {
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(palette.muted)
                    }
                }
            }
            .buttonStyle(.plain)
            .listRowBackground(palette.card)
        }
        .sheet(isPresented: $open) {
            SwarmSheet(swarm: swarm, host: host, provider: provider)
        }
    }

    private var summaryLine: String {
        let total = swarm.members.count
        let posts = swarm.posts.count
        if workingCount > 0 {
            return "\(workingCount) of \(total) working · \(posts) posts"
        }
        return "\(total) members · \(posts) posts"
    }
}
