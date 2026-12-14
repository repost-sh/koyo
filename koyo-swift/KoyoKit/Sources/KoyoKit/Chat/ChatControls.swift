import KoyoWire
import SwiftUI

/// The composer's chips for what a chat is set to, after Attach, in the Mac's footer's order and
/// with its names (`chat/composer/footer.rs`): the model, its effort, offered only at the efforts
/// the model has, the mode, offered without Auto on a model that can't run in it, and Plan. Each
/// choice is handed to `change`, which sets the chat to it.
struct ChatControls: View {
    let catalog: ChatCatalog
    let settings: ChatSettings
    let change: (ChatSettings) -> Void

    var body: some View {
        HStack(spacing: 6) {
            Menu {
                Picker(Words.model, selection: chosen(\.model)) {
                    ForEach(catalog.models, id: \.id) { model in
                        Text(model.name).tag(Optional(model.id))
                    }
                }
            } label: {
                Chip(symbol: "cpu", label: catalog.model(settings.model)?.shortName ?? Words.model)
            }
            .accessibilityIdentifier("chat-model")
            let efforts = settings.efforts(in: catalog)
            if !efforts.isEmpty {
                Menu {
                    Picker(Words.effort, selection: chosen(\.effort)) {
                        ForEach(efforts, id: \.self) { effort in
                            Text(Words.effort(effort)).tag(Optional(effort))
                        }
                    }
                } label: {
                    Chip(
                        symbol: "gauge.with.dots.needle.50percent",
                        label: settings.effort.map(Words.effort) ?? Words.effort
                    )
                }
                .accessibilityIdentifier("chat-effort")
            }
            if let mode = settings.mode(in: catalog) {
                Menu {
                    Picker(Words.permission, selection: chosen(\.permission)) {
                        ForEach(settings.modes(in: catalog), id: \.self) { mode in
                            Label(Words.mode(mode), systemImage: mode.symbol).tag(Optional(mode))
                        }
                    }
                } label: {
                    Chip(symbol: mode.symbol, label: Words.mode(mode))
                }
                .accessibilityHint(Words.permission)
                .accessibilityIdentifier("chat-permission")
            }
            Button {
                var changed = settings
                changed.plan.toggle()
                change(changed)
            } label: {
                Chip(symbol: "checklist", label: Words.plan, lit: settings.plan)
            }
            .accessibilityAddTraits(settings.plan ? .isSelected : [])
            .accessibilityHint(Words.planFirst)
            .accessibilityIdentifier("chat-plan-toggle")
        }
        .buttonStyle(.plain)
    }

    /// A binding to one of the settings that hands each choice to `change`.
    private func chosen<Value>(_ setting: WritableKeyPath<ChatSettings, Value>) -> Binding<Value> {
        Binding(
            get: { settings[keyPath: setting] },
            set: { value in
                var changed = settings
                changed[keyPath: setting] = value
                change(changed)
            }
        )
    }
}

/// One thing a chat is set to, on a small glass capsule: its mark and its name, bright while on.
private struct Chip: View {
    let symbol: String
    let label: String
    var lit = false

    var body: some View {
        Label(label, systemImage: symbol)
            .font(.footnote.weight(.medium))
            .foregroundStyle(lit ? AnyShapeStyle(.primary) : AnyShapeStyle(Palette.muted))
            .fixedSize()
            .padding(.horizontal, 10)
            .frame(height: 30)
            .glassCapsule(interactive: true)
    }
}
