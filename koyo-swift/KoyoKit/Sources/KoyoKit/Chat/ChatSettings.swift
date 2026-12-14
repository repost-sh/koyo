import Foundation
import KoyoWire

/// What a chat is set to, as its composer's chips show and change it: its model, effort, mode
/// and whether it plans first; nil for what its agent's settings choose.
struct ChatSettings: Hashable, Sendable {
    var model: String?
    var effort: Effort?
    var permission: PermissionMode?
    var plan = false

    init(
        model: String? = nil,
        effort: Effort? = nil,
        permission: PermissionMode? = nil,
        plan: Bool = false
    ) {
        self.model = model
        self.effort = effort
        self.permission = permission
        self.plan = plan
    }

    /// What `thread` is set to.
    init(_ thread: ChatThread) {
        self.init(
            model: thread.model,
            effort: thread.effort,
            permission: thread.permission,
            plan: thread.plan
        )
    }

    /// The efforts its model thinks at, which the effort chip offers.
    func efforts(in catalog: ChatCatalog) -> [Effort] {
        catalog.model(model)?.efforts ?? []
    }

    /// The mode it runs in, as the Mac reads it (`Settings::mode`): its own, else the one the
    /// agent's settings choose, else Ask; nil while nothing's known of the agent's models.
    func mode(in catalog: ChatCatalog) -> PermissionMode? {
        guard permission != nil || !catalog.models.isEmpty else { return nil }
        return permission ?? catalog.defaultMode ?? .ask
    }

    /// The modes it can be set to: Auto only on a model that runs in it, or one not listed.
    func modes(in catalog: ChatCatalog) -> [PermissionMode] {
        let auto = catalog.model(model)?.auto ?? true
        return PermissionMode.allCases.filter { $0 != .auto || auto }
    }
}
