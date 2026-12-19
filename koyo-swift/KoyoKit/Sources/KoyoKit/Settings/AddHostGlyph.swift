import SwiftUI

/// Add Host's glyph, as Rex draws it: a quiet globe with a bright plus at its foot.
struct AddHostGlyph: View {
    @Environment(\.palette) private var palette
    var body: some View {
        Image(systemName: "globe")
            .font(Metrics.AddHost.globe)
            .foregroundStyle(palette.muted)
            .overlay(alignment: .bottomLeading) {
                Image(systemName: "plus.circle.fill")
                    .font(Metrics.AddHost.plus)
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(Color(uiColor: .systemBackground), .primary)
                    .offset(x: -Metrics.AddHost.plusOut, y: Metrics.AddHost.plusOut)
            }
            .accessibilityHidden(true)
    }
}
