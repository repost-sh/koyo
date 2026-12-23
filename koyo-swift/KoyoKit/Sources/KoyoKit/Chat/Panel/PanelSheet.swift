import KoyoPhone
import KoyoWire
import SwiftUI

/// What the composer's `+` opens in the keyboard's place, a sheet of iOS's own: what to attach
/// from, then what the chat is set to once its agent says what it offers (`ChatControls`), then how
/// full the conversation is. It stands where the keyboard does (`keyboard`, how tall that is), over
/// a chat that still scrolls and is typed into; pulled up it covers the screen, and pulled down it
/// goes, on an iPhone held sideways too.
struct PanelSheet: View {
    let session: ChatSession
    let provider: Provider?
    @Bindable var panel: ComposerPanel
    let keyboard: CGFloat
    @Environment(\.palette) private var palette
    @Environment(\.windowRoom) private var window
    @Environment(\.verticalSizeClass) private var verticalSize

    var body: some View {
        let place = PanelPlace(
            keyboard: keyboard,
            window: window,
            sideways: verticalSize == .compact
        )
        let height = PresentationDetent.height(place.height)
        List {
            Section {
                AttachTiles(attaching: $panel.attaching)
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
            }
            if let settings = session.settings, let catalog = session.catalog {
                Section {
                    ChatControls(provider: provider, catalog: catalog, settings: settings) {
                        chosen in
                        Task { await session.change(to: chosen) }
                    }
                }
                .listRowBackground(palette.panelGround)
            }
            if let context = session.info?.context {
                Section {
                    ContextRow(context: context)
                }
                .listRowBackground(palette.panelGround)
            }
        }
        .environment(\.defaultMinListRowHeight, Metrics.Panel.row)
        .listSectionSpacing(.compact)
        .contentMargins(.top, Metrics.Panel.top, for: .scrollContent)
        .scrollContentBackground(.hidden)
        .sheetReach(panel.reaches)
        .presentationDetents([height, .large])
        .presentationBackgroundInteraction(.enabled(upThrough: height))
        .presentationDragIndicator(.visible)
        .presentationCompactAdaptation(.sheet)
        .accessibilityIdentifier("composer-panel")
    }
}

/// Where a message's photos and files come from, a tile each.
private struct AttachTiles: View {
    @Binding var attaching: Attaching?
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Attaching.allCases, id: \.self) { source in
                Button {
                    attaching = source
                } label: {
                    VStack(spacing: Metrics.Panel.tileGap) {
                        Image(systemName: source.symbol)
                            .font(Metrics.Panel.glyph)
                            .foregroundStyle(source.color)
                            .frame(
                                width: Metrics.Panel.tile.width,
                                height: Metrics.Panel.tile.height
                            )
                            .background(palette.panelGround, in: .capsule)
                        Text(source.name)
                            .font(.caption)
                    }
                    .frame(maxWidth: .infinity)
                    .contentShape(.rect)
                }
                .disabled(!source.isOffered)
                .opacity(source.isOffered ? 1 : 0.4)
                .accessibilityIdentifier("attach-\(source)")
            }
        }
        .buttonStyle(.plain)
    }
}

/// How full the conversation is, as the Mac's composer shows it: a ring filled that far, red once
/// it's nearly full, and the numbers.
private struct ContextRow: View {
    let context: ChatInfo.Context
    @Environment(\.palette) private var palette

    var body: some View {
        LabeledContent {
            Text(context.says)
                .monospacedDigit()
        } label: {
            Label {
                Text(Words.context)
            } icon: {
                RingGauge(
                    share: Double(context.percent) / 100,
                    color: context.nearlyFull ? palette.failed : palette.muted,
                    line: 3
                )
                .frame(width: 18, height: 18)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

extension Palette {
    /// What the panel's rows and tiles stand on, over the sheet's glass.
    fileprivate var panelGround: Color { text.opacity(0.07) }
}
