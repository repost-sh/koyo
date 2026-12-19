import SwiftUI

/// The chevron after a heading that folds what's under it away: pointing down while that shows,
/// and toward the end while it's folded away.
struct FoldChevron: View {
    let folded: Bool

    var body: some View {
        Image(systemName: "chevron.down")
            .font(Metrics.Home.fold)
            .rotationEffect(.degrees(folded ? -90 : 0))
    }
}
