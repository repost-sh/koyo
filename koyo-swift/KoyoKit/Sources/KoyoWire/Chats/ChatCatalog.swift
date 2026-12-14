import Foundation

/// How hard a model thinks (`koyo_agent_wire::Effort`), from the least.
package enum Effort: String, Codable, CaseIterable, Hashable, Sendable {
    case low, medium, high, xhigh, max

}

/// What an agent may do without asking (`koyo_agent_wire::Mode`), from what asks the most.
package enum PermissionMode: String, Codable, CaseIterable, Hashable, Sendable {
    case ask
    case acceptEdits = "accept_edits"
    case auto
    case fullAccess = "full_access"

    /// The mark the Mac's chip shows for it (`mode_mark`).
    package var symbol: String {
        switch self {
        case .ask: "hand.raised"
        case .acceptEdits: "pencil.line"
        case .auto: "wand.and.sparkles"
        case .fullAccess: "exclamationmark.shield"
        }
    }
}

/// A model an agent offers (`koyo_agent_wire::Model`).
package struct ChatModel: Decodable, Hashable, Sendable {
    package let id: String
    /// What its row in a list says.
    package let name: String
    /// What it goes by once it's chosen.
    package let label: String
    /// The efforts it thinks at; none when it has no choice of effort.
    package let efforts: [Effort]
    /// Whether it can run in Auto.
    package let auto: Bool

    /// What it's called on the composer's chip, as the Mac says it (`model_name`): its label
    /// before any parenthesis.
    package var shortName: String {
        String(
            label.split(separator: " (", maxSplits: 1, omittingEmptySubsequences: false).first
                ?? Substring(label)
        )
    }
}

/// What an agent offers a chat (`koyo_agent_wire::Catalog`): its models, and what a chat that
/// names none runs on and in.
package struct ChatCatalog: Decodable, Hashable, Sendable {
    package let models: [ChatModel]
    package let defaultMode: PermissionMode?
    package let defaultModel: String?

    /// The model of a chat that chose `id`, as the Mac reads it (`Catalog::model`): if it chose
    /// none, the one the agent's settings run, or else the first.
    package func model(_ id: String?) -> ChatModel? {
        guard let id = id ?? defaultModel else { return models.first }
        return models.first { $0.id == id }
    }
}
