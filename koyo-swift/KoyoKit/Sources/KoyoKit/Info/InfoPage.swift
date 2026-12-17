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
    let worktree: Worktree?
    let chat: ChatSession?
    let insets: EdgeInsets
    /// How much of the header shows over it, from 0 to 1.
    let header: CGFloat
    let follows: Bool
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
                if !info.subagents.isEmpty {
                    SubagentsInfo(agents: info.subagents, provider: chat.thread?.provider)
                }
                if let context = info.context {
                    ContextInfo(context: context)
                }
                if let plan = info.progress {
                    PlanInfo(plan: plan, working: chat.atWork)
                        .id(chat.key)
                }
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
        .background(Palette.canvas)
        .headerShade(height: insets.top, ground: Palette.canvas, shows: header)
        .followingCheckout(of: place, on: phone, while: follows)
        .accessibilityIdentifier("tab-info")
    }

    /// The room the strip takes over its end.
    private var bottom: CGFloat {
        insets.bottom + Metrics.Page.plusBottom + PaneStrip.height + Metrics.Info.top
    }
}
