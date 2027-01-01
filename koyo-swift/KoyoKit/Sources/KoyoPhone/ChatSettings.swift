import Foundation
import KoyoWire

/// What a chat is set to, as its composer's chips show and change it (`chat::chosen::Settings`):
/// its model, effort, whether it goes Fast, and its mode; nil for what its agent's settings
/// choose.
package struct ChatSettings: Hashable, Sendable {
    package var model: String?
    package var effort: Effort?
    package var fast = false
    package var permission: PermissionMode?
    package var contextWindow: Int?

    package init(
        model: String? = nil,
        effort: Effort? = nil,
        fast: Bool = false,
        permission: PermissionMode? = nil,
        contextWindow: Int? = nil
    ) {
        self.model = model
        self.effort = effort
        self.fast = fast
        self.permission = permission
        self.contextWindow = contextWindow
    }

    /// What `thread` is set to.
    package init(_ thread: ChatThread) {
        self.init(
            model: thread.model,
            effort: thread.effort,
            fast: thread.fast,
            permission: thread.permission,
            contextWindow: thread.contextWindow
        )
    }

    /// The selectable context windows for its model when more than one is offered.
    package func contextWindows(in catalog: ChatCatalog) -> [Int] {
        catalog.model(model)?.selectableContextWindows ?? []
    }

    /// The active context window on its model: the chosen size if supported, else its default.
    package func contextWindowShown(in catalog: ChatCatalog) -> Int? {
        guard let listed = catalog.model(model) else { return nil }
        let offered = listed.selectableContextWindows
        if let chosen = contextWindow, offered.contains(chosen) {
            return chosen
        }
        return listed.defaultContextWindow
    }

    /// The efforts its model thinks at, which the effort chip offers.
    package func efforts(in catalog: ChatCatalog) -> [Effort] {
        catalog.model(model)?.efforts ?? []
    }

    /// The effort its model runs at, as the Mac's chip shows it: the one it's set to, or the
    /// nearest its model has; nil while it's left to the agent, and on a model the catalog
    /// doesn't list.
    package func effortShown(in catalog: ChatCatalog) -> Effort? {
        effort.flatMap { catalog.model(model)?.fitted($0) }
    }

    /// On `chosen`, keeping only what it can do, as the Mac's chips keep it
    /// (`Settings::with_model`): the effort it was on or the nearest below, else the least it
    /// has; Fast if it can; and a mode it can't run in, even one only the agent's settings chose,
    /// has it ask.
    package func on(_ chosen: ChatModel, in catalog: ChatCatalog) -> ChatSettings {
        var on = self
        on.model = chosen.id
        on.effort = effort.flatMap(chosen.fitted)
        on.fast = fast && chosen.fast
        on.contextWindow = contextWindow.flatMap {
            chosen.contextWindows.contains($0) ? $0 : nil
        }
        if (permission ?? catalog.defaultMode) == .auto, !chosen.auto {
            on.permission = .ask
        }
        return on
    }

    /// What the chat `thread`, set to these, has to hear to be set to `other`, and nothing else
    /// (`Settings::changes`).
    package func changes(to other: ChatSettings, of thread: String) -> ThreadChange {
        var change = ThreadChange(thread: thread)
        if model != other.model { change.model = .some(other.model) }
        if effort != other.effort { change.effort = .some(other.effort) }
        if fast != other.fast { change.fast = other.fast }
        if permission != other.permission { change.permission = .some(other.permission) }
        if contextWindow != other.contextWindow {
            change.contextWindow = .some(other.contextWindow)
        }
        return change
    }

    /// The mode it runs in, as the Mac reads it (`Settings::mode`): its own, else the one the
    /// agent's settings choose, else Ask; nil while nothing's known of the agent's models.
    package func mode(in catalog: ChatCatalog) -> PermissionMode? {
        guard permission != nil || !catalog.models.isEmpty else { return nil }
        return permission ?? catalog.defaultMode ?? .ask
    }

    /// The modes it can be set to: Auto only on a model that runs in it, or one not listed.
    package func modes(in catalog: ChatCatalog) -> [PermissionMode] {
        let auto = catalog.model(model)?.auto ?? true
        return PermissionMode.allCases.filter { $0 != .auto || auto }
    }
}
