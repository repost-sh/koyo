import SwiftUI

/// Add Host's glyph, as Rex draws it: a quiet globe with a bright plus at its foot.
struct AddHostGlyph: View {
    var body: some View {
        Image(systemName: "globe")
            .font(Metrics.AddHost.globe)
            .foregroundStyle(Palette.muted)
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
