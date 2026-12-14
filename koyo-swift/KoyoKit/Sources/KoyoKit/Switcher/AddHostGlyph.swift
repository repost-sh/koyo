import SwiftUI

/// Add Host's glyph, as Rex draws it: a quiet globe with a bright plus at its foot.
struct AddHostGlyph: View {
    var body: some View {
        Image(systemName: "globe")
            .font(Metrics.Overview.addHost)
            .foregroundStyle(Palette.muted)
            .overlay(alignment: .bottomLeading) {
                Image(systemName: "plus.circle.fill")
                    .font(Metrics.Overview.addHostPlus)
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(Color(uiColor: .systemBackground), .primary)
                    .offset(x: -Metrics.Overview.addHostPlusOut, y: Metrics.Overview.addHostPlusOut)
            }
            .accessibilityHidden(true)
    }
}
