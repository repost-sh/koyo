import KoyoPhone
import KoyoWire
import SwiftUI

/// The rows of the composer's panel for what a chat is set to, in the Mac's footer's order and with
/// its names (`chat/composer/footer.rs`): the model; its effort, offered only at the efforts the
/// model has; Fast, on a model that can go Fast; and the mode, offered without Auto on a model that
/// can't run in it. Each menu lists its choices in the Mac's order, from the top, wherever it opens.
/// Each choice is handed to `change`, which sets the chat to it.
struct ChatControls: View {
    let provider: Provider?
    let catalog: ChatCatalog
    let settings: ChatSettings
    let change: (ChatSettings) -> Void
    @Environment(\.palette) private var palette

    var body: some View {
        Picker(selection: chosenModel) {
            if catalog.model(settings.model) == nil {
                Text(modelLabel).tag(String?.none)
            }
            ForEach(catalog.models, id: \.id) { model in
                Text(model.rowName).tag(Optional(model.id))
            }
        } label: {
            Label {
                Text(Words.model)
            } icon: {
                ProviderMark(provider: provider, size: 20)
            }
        } currentValueLabel: {
            value(modelLabel)
        }
        .chatMenu("chat-model", tint: palette.muted)
        let efforts = settings.efforts(in: catalog)
        if !efforts.isEmpty {
            let shown = settings.effortShown(in: catalog)
            Picker(selection: chosen(\.effort, showing: shown)) {
                ForEach(efforts, id: \.self) { effort in
                    Text(Words.effort(effort)).tag(Optional(effort))
                }
            } label: {
                Label(Words.effort, systemImage: "gauge.with.dots.needle.50percent")
            } currentValueLabel: {
                value(shown.map(Words.effort) ?? Words.agentsChoice)
            }
            .chatMenu("chat-effort", tint: palette.muted)
        }
        if catalog.model(settings.model)?.fast == true {
            Toggle(
                Words.fast,
                systemImage: "bolt.fill",
                isOn: chosen(\.fast, showing: settings.fast)
            )
            .accessibilityIdentifier("chat-fast")
        }
        let windows = settings.contextWindows(in: catalog)
        if !windows.isEmpty, let shown = settings.contextWindowShown(in: catalog) {
            Picker(selection: chosen(\.contextWindow, showing: Optional(shown))) {
                ForEach(windows, id: \.self) { tokens in
                    Text(Words.contextWindow(tokens)).tag(Optional(tokens))
                }
            } label: {
                Label(Words.contextWindow, systemImage: "square.stack.3d.up")
            } currentValueLabel: {
                value(Words.contextWindow(shown))
            }
            .chatMenu("chat-context-window", tint: palette.muted)
        }
        if let mode = settings.mode(in: catalog) {
            Picker(selection: chosen(\.permission, showing: mode)) {
                ForEach(settings.modes(in: catalog), id: \.self) { mode in
                    Label(Words.mode(mode), systemImage: mode.symbol).tag(Optional(mode))
                }
            } label: {
                Label(Words.permissions, systemImage: mode.symbol)
            } currentValueLabel: {
                value(Words.mode(mode))
            }
            .chatMenu("chat-permission", tint: palette.muted)
            .accessibilityHint(Words.permission)
        }
    }

    /// What a row is set to, quieter than what it's of.
    private func value(_ says: String) -> some View {
        Text(says).foregroundStyle(palette.muted)
    }

    /// What the model row says, as the Mac's chip says it (`model_label`): the model's name, or its
    /// id if the catalog doesn't list it.
    private var modelLabel: String {
        catalog.model(settings.model)?.shortName ?? catalog.modelID(settings.model) ?? Words.model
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
        _ setting: WritableKeyPath<ChatSettings, Value>,
        showing shown: Value
    ) -> Binding<Value> {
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

extension View {
    /// A menu of the panel's, named `id`, its choices in their own order wherever it opens and its
    /// mark in `tint`.
    fileprivate func chatMenu(_ id: String, tint: Color) -> some View {
        pickerStyle(.menu)
            .menuOrder(.fixed)
            .tint(tint)
            .accessibilityIdentifier(id)
    }
}
