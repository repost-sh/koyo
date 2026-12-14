import Foundation

/// How hard a model thinks (`koyo_agent_wire::Effort`), from the least.
public enum Effort: String, Codable, CaseIterable, Hashable, Sendable {
    case low, medium, high, xhigh, max

    /// What the Mac calls it (`effort_label`).
    var label: String {
        switch self {
        case .low: "Low"
        case .medium: "Medium"
        case .high: "High"
        case .xhigh: "Extra high"
        case .max: "Max"
        }
    }
}

/// What an agent may do without asking (`koyo_agent_wire::Mode`), from what asks the most.
public enum PermissionMode: String, Codable, CaseIterable, Hashable, Sendable {
    case ask
    case acceptEdits = "accept_edits"
    case auto
    case fullAccess = "full_access"

    /// What the Mac calls it (`mode_label`).
    var label: String {
        switch self {
        case .ask: "Ask"
        case .acceptEdits: "Accept edits"
        case .auto: "Auto"
        case .fullAccess: "Full access"
        }
    }

    /// The mark the Mac's chip shows for it (`mode_mark`).
    var symbol: String {
        switch self {
        case .ask: "hand.raised"
        case .acceptEdits: "pencil.line"
        case .auto: "wand.and.sparkles"
        case .fullAccess: "exclamationmark.shield"
        }
    }
}

/// A model an agent offers (`koyo_agent_wire::Model`).
public struct ChatModel: Decodable, Hashable, Sendable {
    public let id: String
    /// What its row in a list says.
    public let name: String
    /// What it goes by once it's chosen.
    public let label: String
    /// The efforts it thinks at; none when it has no choice of effort.
    public let efforts: [Effort]
    /// Whether it can run in Auto.
    public let auto: Bool

    /// What it's called on the composer's chip, as the Mac says it (`model_name`): its label
    /// before any parenthesis.
    var shortName: String {
        String(
            label.split(separator: " (", maxSplits: 1, omittingEmptySubsequences: false).first
                ?? Substring(label)
        )
    }
}

/// What an agent offers a chat (`koyo_agent_wire::Catalog`): its models, and what a chat that
/// names none runs on and in.
public struct ChatCatalog: Decodable, Hashable, Sendable {
    public let models: [ChatModel]
    public let defaultMode: PermissionMode?
    public let defaultModel: String?

    /// The model of a chat that chose `id`, as the Mac reads it (`Catalog::model`): if it chose
    /// none, the one the agent's settings run, or else the first.
    func model(_ id: String?) -> ChatModel? {
        guard let id = id ?? defaultModel else { return models.first }
        return models.first { $0.id == id }
    }
}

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
