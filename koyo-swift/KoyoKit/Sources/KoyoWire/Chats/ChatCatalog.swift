import Foundation

/// How hard a model thinks (`koyo_agent_wire::Effort`), from the least.
package enum Effort: String, Codable, CaseIterable, Comparable, Hashable, Sendable {
    case low, medium, high, xhigh, max

    package static func < (lhs: Effort, rhs: Effort) -> Bool {
        lhs.rank < rhs.rank
    }

    /// Its place, from the least.
    private var rank: Int {
        switch self {
        case .low: 0
        case .medium: 1
        case .high: 2
        case .xhigh: 3
        case .max: 4
        }
    }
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
    /// The id of what it runs, where its own id is another name for it.
    package let runs: String?
    /// The efforts it thinks at, from the least; none when it has no choice of effort.
    package let efforts: [Effort]
    /// Whether it can go Fast.
    package let fast: Bool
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

    /// What its row in the model menu says, as the Mac says it (`row_name`): its name, and what
    /// it runs if that isn't in its name.
    package var rowName: String {
        name.contains(shortName) ? name : "\(name) · \(shortName)"
    }

    /// The effort it runs at when asked for `wanted`, as the Mac fits it (`Model::fitted`): that
    /// one if it has it, or else the nearest below, or else the least it has; nil if it has no
    /// efforts to choose.
    package func fitted(_ wanted: Effort) -> Effort? {
        efforts.last { $0 <= wanted } ?? efforts.first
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
        return listed(id)
    }

    /// The id of the model a chat that chose `id` runs on, listed or not (`Catalog::model_id`):
    /// what `model` finds, or else what the chat or the agent's settings name.
    package func modelID(_ id: String?) -> String? {
        model(id)?.id ?? id ?? defaultModel
    }

    /// The model that goes by `id` (`listed`): its own, or that of what it runs; and failing
    /// both, that of what it runs with more context, as `claude-opus-5-5[1m]` is the CLI's word
    /// for one.
    private func listed(_ id: String) -> ChatModel? {
        func goesBy(_ id: String) -> ChatModel? {
            models.first { $0.id == id } ?? models.first { $0.runs == id }
        }
        guard let found = goesBy(id) else {
            return id.firstIndex(of: "[").flatMap { goesBy(String(id[..<$0])) }
        }
        return found
    }
}
