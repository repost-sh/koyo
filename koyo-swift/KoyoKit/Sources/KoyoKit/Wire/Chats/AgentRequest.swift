import Foundation

public enum RequestStatus: String, Decodable, Hashable, Sendable {
    case pending, answered, cancelled, expired
}

/// One of the questions an agent asks, and the options it offers.
public struct Question: Decodable, Hashable, Sendable, Identifiable {
    public struct Option: Decodable, Hashable, Sendable {
        public let label: String
        public let description: String?
    }

    public let id: String
    public let header: String
    public let text: String
    public let multiSelect: Bool
    public let options: [Option]

    private enum CodingKeys: String, CodingKey {
        case id, header, multiSelect, options
        case text = "question"
    }
}

/// What an agent waits on a person for, by its `kind`.
public enum RequestPayload: Hashable, Sendable {
    public struct Approval: Decodable, Hashable, Sendable {
        public struct Session: Decodable, Hashable, Sendable { public let label: String }
        public let title: String
        public let label: String
        public let detail: String
        public let reason: String?
        public let allowSession: Session?
    }

    case approval(Approval)
    case question([Question])
    case plan(markdown: String)
    /// A kind this build doesn't know.
    case unknown
}

/// What an agent waits on a person for, and how it stands.
public struct AgentRequest: Decodable, Hashable, Sendable, Identifiable {
    public let id: String
    public let status: RequestStatus
    public let payload: RequestPayload

    private enum CodingKeys: String, CodingKey { case id, status, payload }
    private enum PayloadKeys: String, CodingKey { case kind, questions, markdown }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        status = try container.decode(RequestStatus.self, forKey: .status)
        let fields = try container.nestedContainer(keyedBy: PayloadKeys.self, forKey: .payload)
        switch try fields.decodeIfPresent(String.self, forKey: .kind) {
        case "approval":
            payload = .approval(
                try container.decode(RequestPayload.Approval.self, forKey: .payload)
            )
        case "question": payload = .question(try fields.decode([Question].self, forKey: .questions))
        case "plan": payload = .plan(markdown: try fields.decode(String.self, forKey: .markdown))
        default: payload = .unknown
        }
    }
}
