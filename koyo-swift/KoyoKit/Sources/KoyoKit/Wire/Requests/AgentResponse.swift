import Foundation

/// How a person answers what an agent asks (`koyo_agent_wire`'s `Response`), tagged by `kind`.
public enum AgentResponse: Encodable, Hashable, Sendable {
    public enum Decision: String, Encodable, Sendable {
        case allow, deny, cancel
        case allowSession = "allow_session"
    }

    public enum PlanDecision: String, Encodable, Sendable {
        case implement, dismiss
    }

    case approval(Decision, message: String?)
    /// The labels chosen, by question id.
    case question(answers: [String: [String]])
    case plan(PlanDecision)

    enum CodingKeys: String, CodingKey {
        case kind, decision, message, answers
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .approval(let decision, let message):
            try container.encode("approval", forKey: .kind)
            try container.encode(decision, forKey: .decision)
            try container.encode(message, forKey: .message)
        case .question(let answers):
            try container.encode("question", forKey: .kind)
            try container.encode(answers, forKey: .answers)
        case .plan(let decision):
            try container.encode("plan", forKey: .kind)
            try container.encode(decision, forKey: .decision)
        }
    }
}
