import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab's info, the page after the last of its panes: what the Mac's details card shows of the
/// chat the person is in (`chat/view/details.rs`), in its order, laid out as iOS lays out a
/// grouped list. Where it works: its branch and folder, its pull request, how the branch stands
/// and what's changed there; then, for a tab with a chat, its subagents, how full the conversation
/// is and how far the plan of its task has come. It shows what's going on and changes none of it.
/// What's read of the checkout is followed while the page `follows`, so a page nobody is looking
/// at asks its host nothing.
struct InfoPage: View {
    @Environment(\.palette) private var palette
    let worktree: Worktree?
    let chat: ChatSession?
    let insets: EdgeInsets
    let follows: Bool
    var onFork: ((ChatKey) -> Void)?
    @Environment(Phone.self) private var phone

    private var place: LayoutKey? {
        worktree.map { LayoutKey(host: $0.host, worktree: $0.id) }
    }

    var body: some View {
        let info = chat?.info
        List {
            if let worktree {
                WorktreeInfo(worktree: worktree, checkout: place.flatMap { phone.checkouts[$0] })
            }
            if let chat, let info {
                let planPath = info.orchestrator?.planPath
                if let orchestrator = info.orchestrator {
                    let planArtifact = planPath.flatMap { path in
                        info.artifacts.first { $0.path == path }
                    }
                    OrchestratorInfo(
                        orchestrator: orchestrator,
                        planArtifact: planArtifact,
                        session: chat
                    )
                }
                if let swarm = info.swarm {
                    SwarmInfo(
                        swarm: swarm,
                        host: chat.key.host,
                        provider: chat.thread?.provider
                    )
                }
                let extraArtifacts = info.artifacts.filter { $0.path != planPath }
                if !extraArtifacts.isEmpty {
                    ArtifactsInfo(artifacts: extraArtifacts, session: chat)
                }
                if !info.subagents.isEmpty {
                    SubagentsInfo(
                        agents: info.subagents,
                        provider: chat.thread?.provider,
                        host: chat.key.host
                    )
                }
                if let context = info.context {
                    ContextInfo(context: context)
                }
                if let plan = info.progress {
                    PlanInfo(plan: plan, working: chat.atWork)
                        .id(chat.key)
                }
                sessionSection(chat: chat)
            }
        }
        .listStyle(.insetGrouped)
        .listSectionSpacing(.compact)
        .environment(\.defaultMinListRowHeight, 0)
        .scrollContentBackground(.hidden)
        .scrollEdgeEffectHidden(true, for: .top)
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .contentMargins(.top, insets.top + Metrics.Info.top, for: .scrollContent)
        .contentMargins(.bottom, bottom, for: .scrollContent)
        .overlay {
            if worktree == nil, info == nil {
                ContentUnavailableView(Words.noInfo, systemImage: TabPage.infoSymbol)
            }
        }
        .background(palette.canvas)
        .headerShade(height: insets.top, ground: palette.canvas)
        .followingCheckout(of: place, on: phone, while: follows)
        .accessibilityIdentifier("tab-info")
    }

    /// The room the strip takes over its end.
    private var bottom: CGFloat {
        insets.bottom + Metrics.Page.plusBottom + PaneStrip.height + Metrics.Info.top
    }

    @ViewBuilder
    private func sessionSection(chat: ChatSession) -> some View {
        let thread = chat.thread
        let agent = thread?.agent.flatMap { $0.isEmpty ? nil : $0 }
        let dirs = thread?.additionalDirectories ?? []
        let canFork = onFork != nil && thread?.provider == .antigravity && thread?.sessionId != nil
        if agent != nil || !dirs.isEmpty || canFork {
            Section("Session") {
                if let agent {
                    InfoRow(symbol: "person.crop.circle", says: agent) {
                        Text("Agent")
                            .font(.footnote)
                            .foregroundStyle(palette.muted)
                    }
                }
                ForEach(dirs, id: \.self) { dir in
                    InfoRow(symbol: "folder.badge.plus", says: Words.folder(dir)) {
                        Text("Extra")
                            .font(.footnote)
                            .foregroundStyle(palette.muted)
                    }
                }
                if canFork, let onFork {
                    Button {
                        onFork(chat.key)
                    } label: {
                        HStack(spacing: Metrics.Info.markGap) {
                            Image(systemName: "arrow.triangle.branch")
                                .foregroundStyle(palette.accent)
                                .frame(width: Metrics.Info.mark)
                            Text("Fork Chat")
                                .foregroundStyle(palette.text)
                            Spacer()
                        }
                    }
                    .buttonStyle(.plain)
                    .listRowBackground(palette.card)
                }
            }
        }
    }
}
