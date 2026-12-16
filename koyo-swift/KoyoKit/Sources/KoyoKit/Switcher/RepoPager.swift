import KoyoPhone
import KoyoWire
import SwiftUI

/// The repositories' pages of the zoom space side by side (`RepoPage`), as `space` has them, one
/// page a swipe while the overview rests, the tab's page zooming about the tab's card, standing on
/// the page the space stands on as they come; on the deck the pager itself transforms into the
/// active repository's card, its cards holding still at rest (`CardContext.still`). Up close at rest, only the tab's page is drawn. iOS's navigation bar, which shows up
/// close, takes its edge from this scroll view, the outermost: a chat's page goes under the
/// header's soft edge, as its words scroll under it, `underHeader`; a terminal's under none.
/// Zoomed out it has no edge of its own, leaving its pages theirs, as the home's list has only
/// its own.
struct RepoPager: View {
    let space: Space
    let repos: [Directory.Repo]
    let size: CGSize
    let context: CardContext
    let underHeader: Bool
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    let close: (Session) -> Void

    var body: some View {
        @Bindable var space = space
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(repos) { repo in
                    RepoPage(
                        repo: repo,
                        size: size,
                        zoom: space.zoom(on: repo),
                        context: context,
                        folded: space.navigator.folded,
                        title: space.titles[repo.id] ?? Metrics.Home.titleRow,
                        failures: failures,
                        made: made,
                        scroll: Binding(
                            get: { space.scrolls[repo.id] ?? ScrollPosition(y: 0) },
                            set: { if space.scrolls[repo.id] != $0 { space.scrolls[repo.id] = $0 } }
                        ),
                        rested: { if space.offsets[repo.id] != $0 { space.offsets[repo.id] = $0 } },
                        measured: { if space.titles[repo.id] != $0 { space.titles[repo.id] = $0 } },
                        open: space.open,
                        close: close,
                        take: space.take
                    )
                    .frame(width: size.width, height: size.height)
                    .id(repo.id)
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.paging)
        .scrollPosition($space.position)
        .onAppear { space.stand(on: space.page) }
        .scrollDisabled(!context.touchable)
        .scrollDismissesKeyboard(.interactively)
        .scrollIndicators(.hidden)
        .scrollEdgeEffectHidden(!underHeader, for: .top)
        .scrollEdgeEffectHidden(true, for: [.bottom, .horizontal])
        .scrollEdgeEffectStyle(.soft, for: .top)
        .overlay {
            if repos.isEmpty, context.touchable {
                Text(Words.noSessions).foregroundStyle(Palette.muted)
            }
        }
    }
}
