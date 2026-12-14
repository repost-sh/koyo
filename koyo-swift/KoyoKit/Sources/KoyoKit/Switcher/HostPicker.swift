import SwiftUI

/// The switcher's host: a glass pill as wide as its glyph, its name and its chevron, a name too
/// long for it ending under a fade, its glass over the overview's own ground, so what passes
/// behind it doesn't show through; it opens a popover over it of the pool's hosts, the one shown
/// checked, then Add Host, which scans a host's code.
struct HostPicker: View {
    let hosts: [Device]
    let shown: Device
    let pick: (Device) -> Void
    let add: () -> Void
    @State private var picking = false

    var body: some View {
        Button {
            picking = true
        } label: {
            HStack(spacing: 0) {
                Image(systemName: shown.glyph)
                    .font(Metrics.Overview.pillGlyph)
                    .accessibilityHidden(true)
                FittedTitle(title: shown.name, titleStyle: AnyShapeStyle(.primary.opacity(0.9)))
                    .font(Metrics.Overview.pillFont)
                    .frame(maxWidth: Metrics.Overview.pillName, alignment: .leading)
                    .padding(.leading, Metrics.Overview.pillGlyphGap)
                Image(systemName: "chevron.up.chevron.down")
                    .font(Metrics.Overview.pillChevron)
                    .padding(.leading, Metrics.Overview.pillChevronGap)
                    .accessibilityHidden(true)
            }
            .fixedSize(horizontal: true, vertical: false)
            .padding(.leading, Metrics.Overview.pillLeading)
            .padding(.trailing, Metrics.Overview.pillTrailing)
            .frame(height: Metrics.Overview.pillHeight)
            .glassEffect(.regular.interactive(), in: .capsule)
            .background(Palette.switcher, in: .capsule)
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
                                .frame(
                                    width: Metrics.Overview.popoverGlyphWidth,
                                    alignment: .leading
                                )
                                .accessibilityHidden(true)
                            FittedTitle(title: host.name)
                            Spacer(minLength: 12)
                            if host.key == shown.key {
                                Image(systemName: "checkmark")
                                    .font(Metrics.Overview.popoverCheck)
                                    .accessibilityHidden(true)
                            }
                        }
                        .frame(height: Metrics.Overview.popoverRow)
                        .contentShape(.rect)
                    }
                    .accessibilityAddTraits(host.key == shown.key ? .isSelected : [])
                }
                Divider()
                    .padding(.vertical, Metrics.Overview.popoverDivider)
                Button {
                    picking = false
                    add()
                } label: {
                    HStack(spacing: Metrics.Overview.popoverGap) {
                        AddHostGlyph()
                            .frame(width: Metrics.Overview.popoverGlyphWidth, alignment: .leading)
                        Text(Words.addHost)
                        Spacer(minLength: 0)
                    }
                    .frame(height: Metrics.Overview.popoverRow)
                    .contentShape(.rect)
                }
                .accessibilityIdentifier("add-host")
            }
            .font(Metrics.Overview.popoverFont)
            .buttonStyle(.plain)
            .padding(.leading, Metrics.Overview.popoverLeading)
            .padding(.trailing, Metrics.Overview.popoverTrailing)
            .padding(.vertical, 8)
            .frame(width: Metrics.Overview.popoverWidth)
            .presentationCompactAdaptation(.popover)
        }
    }
}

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
