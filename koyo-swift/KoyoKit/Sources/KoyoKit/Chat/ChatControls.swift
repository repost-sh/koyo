import KoyoPhone
import KoyoWire
import SwiftUI

/// The composer's chips for what a chat is set to, after Attach, in the Mac's footer's order and
/// with its names (`chat/composer/footer.rs`): the model, its effort, offered only at the efforts
/// the model has, and the mode, offered without Auto on a model that can't run in it. Each chip
/// says what it is while there's room, and as there's less the last of them says it first with
/// its mark alone, as the Mac's do in a narrow pane. Each menu lists its choices in the Mac's
/// order, from the top, wherever it opens. Each choice is handed to `change`, which sets the chat
/// to it.
struct ChatControls: View {
    let provider: Provider?
    let catalog: ChatCatalog
    let settings: ChatSettings
    let change: (ChatSettings) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            chips(labelled: 3)
            chips(labelled: 2)
            chips(labelled: 1)
            chips(labelled: 0)
        }
    }

    /// The chips, the first `labelled` of them saying what they are.
    private func chips(labelled: Int) -> some View {
        HStack(spacing: 6) {
            Menu {
                Picker(Words.model, selection: chosenModel) {
                    ForEach(catalog.models, id: \.id) { model in
                        Text(model.rowName).tag(Optional(model.id))
                    }
                }
            } label: {
                Chip(label: modelLabel, labelled: labelled >= 1) {
                    ProviderMark(provider: provider, size: 13)
                }
            }
            .menuOrder(.fixed)
            .accessibilityIdentifier("chat-model")
            let efforts = settings.efforts(in: catalog)
            if !efforts.isEmpty {
                Menu {
                    Picker(Words.effort, selection: chosen(\.effort, showing: effortShown)) {
                        ForEach(efforts, id: \.self) { effort in
                            Text(Words.effort(effort)).tag(Optional(effort))
                        }
                    }
                } label: {
                    Chip(
                        symbol: "gauge.with.dots.needle.50percent",
                        label: effortShown.map(Words.effort) ?? Words.effort,
                        labelled: labelled >= 2
                    )
                }
                .menuOrder(.fixed)
                .accessibilityIdentifier("chat-effort")
            }
            if let mode = settings.mode(in: catalog) {
                Menu {
                    Picker(Words.permission, selection: chosen(\.permission, showing: mode)) {
                        ForEach(settings.modes(in: catalog), id: \.self) { mode in
                            Label(Words.mode(mode), systemImage: mode.symbol).tag(Optional(mode))
                        }
                    }
                } label: {
                    Chip(
                        symbol: mode.symbol,
                        label: Words.mode(mode),
                        labelled: labelled >= 3,
                        lit: mode != (catalog.defaultMode ?? .ask)
                    )
                }
                .menuOrder(.fixed)
                .accessibilityHint(Words.permission)
                .accessibilityIdentifier("chat-permission")
            }
        }
        .buttonStyle(.plain)
    }

    /// What the model chip says, as the Mac's says it (`model_label`): the model's name, or its
    /// id if the catalog doesn't list it.
    private var modelLabel: String {
        catalog.model(settings.model)?.shortName ?? catalog.modelID(settings.model) ?? Words.model
    }

    private var effortShown: Effort? {
        settings.effortShown(in: catalog)
    }

    /// The model menu's choice: the listed model the chat runs on, which a choice puts it on with
    /// only what that model can do.
    private var chosenModel: Binding<String?> {
        Binding(
            get: { catalog.model(settings.model)?.id },
            set: { id in
                guard let model = catalog.models.first(where: { $0.id == id }) else { return }
                change(settings.on(model, in: catalog))
            }
        )
    }

    /// A menu's choice of one of the settings, `shown` as its current one, which hands each
    /// choice to `change`.
    private func chosen<Value>(
        _ setting: WritableKeyPath<ChatSettings, Value?>,
        showing shown: Value?
    ) -> Binding<Value?> {
        Binding(
            get: { shown },
            set: { value in
                var changed = settings
                changed[keyPath: setting] = value
                change(changed)
            }
        )
    }
}

/// One thing a chat is set to, on a small glass capsule: its mark, and its name while
/// `labelled`, bright while `lit`.
private struct Chip<Icon: View>: View {
    @Environment(\.palette) private var palette
    let label: String
    let labelled: Bool
    var lit = false
    @ViewBuilder let icon: () -> Icon

    init(symbol: String, label: String, labelled: Bool, lit: Bool = false)
    where Icon == Image {
        self.label = label
        self.labelled = labelled
        self.lit = lit
        self.icon = { Image(systemName: symbol) }
    }

    init(label: String, labelled: Bool, lit: Bool = false, @ViewBuilder icon: @escaping () -> Icon)
    {
        self.label = label
        self.labelled = labelled
        self.lit = lit
        self.icon = icon
    }

    var body: some View {
        Label {
            Text(label)
        } icon: {
            icon()
        }
        .labelStyle(Labelled(shown: labelled))
        .font(.footnote.weight(.medium))
        .foregroundStyle(lit ? AnyShapeStyle(.primary) : AnyShapeStyle(palette.muted))
        .fixedSize()
        .padding(.horizontal, labelled ? 10 : 8)
        .frame(minWidth: 30, minHeight: 30)
        .glassCapsule(interactive: true)
    }
}

/// A label with its title, or its mark alone; its title is what it says aloud either way.
private struct Labelled: LabelStyle {
    let shown: Bool

    @ViewBuilder
    func makeBody(configuration: Configuration) -> some View {
        if shown {
            Label(configuration)
        } else {
            Label(configuration).labelStyle(.iconOnly)
        }
    }
}
