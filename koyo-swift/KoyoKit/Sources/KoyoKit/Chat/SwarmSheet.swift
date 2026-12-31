import KoyoPhone
import KoyoWire
import SwiftUI

/// A sheet showing a chat's coordinated swarm: its Overview (goal and outcome threads), live
/// message Board (filterable by author), and worker Roster with tap-to-inspect drill-down.
struct SwarmSheet: View {
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @Environment(Navigator.self) private var navigator: Navigator?
    let swarm: Swarm
    let host: DeviceKey
    let provider: Provider?
    @State private var tab: SwarmTab
    @State private var authorFilter: String?

    init(
        swarm: Swarm,
        host: DeviceKey,
        provider: Provider?,
        initialTab: SwarmTab = .overview
    ) {
        self.swarm = swarm
        self.host = host
        self.provider = provider
        _tab = State(initialValue: initialTab)
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("Swarm view", selection: $tab) {
                    Text("Overview").tag(SwarmTab.overview)
                    Text("Board").tag(SwarmTab.board)
                    Text("Roster").tag(SwarmTab.roster)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                content
            }
            .background(palette.canvas)
            .navigationTitle(swarm.title.isEmpty ? "Swarm" : swarm.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(Words.done) { dismiss() }
                }
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        switch tab {
        case .overview:
            SwarmOverviewList(swarm: swarm)
        case .board:
            SwarmBoardList(swarm: swarm, authorFilter: $authorFilter)
        case .roster:
            SwarmRosterList(
                members: swarm.members,
                provider: provider,
                onSelect: { member in
                    guard let threadId = member.threadId else { return }
                    dismiss()
                    navigator?.open(.chat(host, ChatRef(id: threadId, made: false)))
                }
            )
        }
    }
}

enum SwarmTab: Hashable {
    case overview
    case board
    case roster
}

private struct SwarmOverviewList: View {
    @Environment(\.palette) private var palette
    let swarm: Swarm

    var body: some View {
        List {
            if let goal = swarm.goal {
                Section("Goal") {
                    VStack(alignment: .leading, spacing: 4) {
                        if !goal.title.isEmpty {
                            Text(goal.title).font(.headline)
                        }
                        if !goal.line.isEmpty {
                            Text(goal.line)
                                .font(.subheadline)
                                .foregroundStyle(palette.muted)
                        }
                    }
                    .padding(.vertical, 2)
                    .listRowBackground(palette.card)
                }
            }
            if !swarm.threads.isEmpty {
                Section("Workstreams") {
                    ForEach(swarm.threads) { group in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(group.title).font(.body.weight(.medium))
                            if !group.goal.isEmpty {
                                Text(group.goal)
                                    .font(.footnote)
                                    .foregroundStyle(palette.muted)
                            }
                            if !group.members.isEmpty {
                                Text(group.members.joined(separator: ", "))
                                    .font(.caption)
                                    .foregroundStyle(palette.accent)
                            }
                        }
                        .padding(.vertical, 2)
                        .listRowBackground(palette.card)
                    }
                }
            }
            if !swarm.screenshots.isEmpty {
                Section("Screenshots") {
                    ForEach(swarm.screenshots) { shot in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(shot.caption.isEmpty ? shot.path : shot.caption)
                                .font(.subheadline)
                            Text("\(shot.author) · #\(shot.seq)")
                                .font(.caption)
                                .foregroundStyle(palette.muted)
                        }
                        .listRowBackground(palette.card)
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
    }
}

private struct SwarmBoardList: View {
    @Environment(\.palette) private var palette
    let swarm: Swarm
    @Binding var authorFilter: String?

    private var authors: [String] {
        var seen: Set<String> = []
        return swarm.posts.map(\.author).filter { seen.insert($0).inserted }
    }

    private var filteredPosts: [SwarmPost] {
        guard let filter = authorFilter else { return swarm.posts }
        return swarm.posts.filter { $0.author == filter }
    }

    var body: some View {
        VStack(spacing: 0) {
            if authors.count > 1 {
                authorBar
            }
            List {
                ForEach(filteredPosts) { post in
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text(post.author)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(palette.accent)
                            if let channel = post.channel, !channel.isEmpty {
                                Text(channel)
                                    .font(.caption)
                                    .foregroundStyle(palette.muted)
                            }
                            Spacer()
                            Text("#\(post.seq)")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(palette.muted)
                        }
                        MarkdownView(text: post.text)
                            .equatable()
                    }
                    .padding(.vertical, 2)
                    .listRowBackground(palette.card)
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
        }
    }

    private var authorBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                filterChip(title: "All", selected: authorFilter == nil) {
                    authorFilter = nil
                }
                ForEach(authors, id: \.self) { author in
                    filterChip(title: author, selected: authorFilter == author) {
                        authorFilter = authorFilter == author ? nil : author
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 8)
        }
    }

    private func filterChip(
        title: String,
        selected: Bool,
        action: @escaping () -> Void
    )
        -> some View
    {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.medium))
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(selected ? palette.accent : palette.card)
                .foregroundStyle(selected ? palette.onAccent : palette.text)
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }
}

private struct SwarmRosterList: View {
    @Environment(\.palette) private var palette
    let members: [SwarmMember]
    let provider: Provider?
    let onSelect: (SwarmMember) -> Void

    var body: some View {
        List {
            ForEach(members) { member in
                if member.threadId != nil {
                    Button {
                        onSelect(member)
                    } label: {
                        memberRow(member, interactive: true)
                    }
                    .buttonStyle(.plain)
                    .listRowBackground(palette.card)
                } else {
                    memberRow(member, interactive: false)
                        .listRowBackground(palette.card)
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
    }

    private func memberRow(_ member: SwarmMember, interactive: Bool) -> some View {
        HStack(spacing: Metrics.Info.markGap) {
            ProviderMark(provider: provider, size: Metrics.Info.mark)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(member.name).font(.body.weight(.medium))
                    Text(stateLabel(member.state))
                        .font(.caption)
                        .foregroundStyle(stateColor(member.state))
                }
                if let task = member.task, !task.isEmpty {
                    Text(task)
                        .font(.footnote)
                        .foregroundStyle(palette.muted)
                        .lineLimit(2)
                } else if let model = member.model, !model.isEmpty {
                    Text(model)
                        .font(.footnote)
                        .foregroundStyle(palette.muted)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if member.state == .working {
                Spinner(pace: .agent)
            } else if interactive {
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(palette.muted)
            }
        }
    }

    private func stateLabel(_ state: SwarmMemberState) -> String {
        switch state {
        case .working: "Working"
        case .waiting: "Waiting"
        case .stopped: "Stopped"
        case .killed: "Ended"
        }
    }

    private func stateColor(_ state: SwarmMemberState) -> Color {
        switch state {
        case .working: palette.working
        case .waiting: palette.waiting
        case .stopped, .killed: palette.muted
        }
    }
}
