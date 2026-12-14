import SwiftUI

/// The switcher's host: a glass pill with its glyph and name, which opens a popover over it of
/// the pool's hosts, the one shown checked, then Add Host, which scans a host's code.
struct HostPicker: View {
    let hosts: [Device]
    let shown: Device
    let pick: (Device) -> Void
    let add: () -> Void
    @State private var picking = false

    /// The most of the pill's width a host's name takes before it ends under a fade.
    private static let longest: CGFloat = 220

    var body: some View {
        Button { picking = true } label: {
            HStack(spacing: 0) {
                Image(systemName: shown.glyph)
                    .font(Metrics.Overview.pillGlyph)
                    .frame(width: Metrics.Overview.pillGlyphWidth)
                    .accessibilityHidden(true)
                FittedTitle(title: shown.name, titleStyle: AnyShapeStyle(.primary.opacity(0.9)))
                    .font(Metrics.Overview.pillFont)
                    .frame(maxWidth: Self.longest)
                    .padding(.leading, Metrics.Overview.pillGlyphGap)
                Image(systemName: "chevron.up.chevron.down")
                    .font(Metrics.Overview.pillChevron)
                    .padding(.leading, Metrics.Overview.pillChevronGap)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, Metrics.Overview.pillInset)
            .frame(height: Metrics.Overview.pillHeight)
            .glassEffect(.regular.interactive(), in: .capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(shown.name)
        .accessibilityHint(Words.hosts)
        .accessibilityIdentifier("host-picker")
        .popover(isPresented: $picking, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(hosts) { host in
                    Button {
                        picking = false
                        pick(host)
                    } label: {
                        HStack(spacing: Metrics.Overview.popoverGap) {
                            Image(systemName: host.glyph)
                                .font(Metrics.Overview.popoverGlyph)
                                .frame(width: Metrics.Overview.popoverGlyphWidth, alignment: .leading)
                                .accessibilityHidden(true)
                            FittedTitle(title: host.name)
                            Spacer(minLength: 12)
                            if host.key == shown.key {
                                Image(systemName: "checkmark")
                                    .font(Metrics.Overview.popoverCheck)
                                    .accessibilityHidden(true)
                            }
                        }
                        .padding(.vertical, 12)
                        .contentShape(.rect)
                    }
                    .accessibilityAddTraits(host.key == shown.key ? .isSelected : [])
                }
                Divider()
                    .padding(.vertical, 6)
                Button {
                    picking = false
                    add()
                } label: {
                    HStack(spacing: Metrics.Overview.popoverGap) {
                        AddHostGlyph()
                            .font(Metrics.Overview.popoverGlyph)
                            .frame(width: Metrics.Overview.popoverGlyphWidth, alignment: .leading)
                        Text(Words.addHost)
                    }
                    .padding(.vertical, 12)
                    .contentShape(.rect)
                }
                .accessibilityIdentifier("add-host")
            }
            .font(Metrics.Overview.popoverFont)
            .buttonStyle(.plain)
            .padding(.horizontal, Metrics.Overview.popoverInset)
            .padding(.vertical, 8)
            .frame(width: Metrics.Overview.popoverWidth)
            .presentationCompactAdaptation(.popover)
        }
    }
}

/// Add Host's glyph: a globe with a plus at its foot.
struct AddHostGlyph: View {
    var body: some View {
        Image(systemName: "globe")
            .overlay(alignment: .bottomLeading) {
                Image(systemName: "plus.circle.fill")
                    .font(.caption2)
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(Color(uiColor: .systemBackground), .primary)
                    .offset(x: -4, y: 3)
            }
            .accessibilityHidden(true)
    }
}
