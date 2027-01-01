import Foundation

/// Where an Orchestrator turn stands between its planner and executor models
/// (`koyo_chat_api::swarm::OrchestratorPhase`).
package enum OrchestratorPhase: String, Decodable, Hashable, Sendable {
    case planning
    case executing
}

/// Live state of a two-model Orchestrator conversation (`koyo_chat_api::swarm::Orchestrator`).
package struct Orchestrator: Decodable, Hashable, Sendable {
    package let phase: OrchestratorPhase
    package let plannerModel: String?
    package let executorModel: String?
    package let activeModel: String?
    package let handoffs: UInt64
    package let planPath: String?
}
