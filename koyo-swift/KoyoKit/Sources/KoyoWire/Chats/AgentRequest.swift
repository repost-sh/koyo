import Foundation

package enum RequestStatus: String, Decodable, Hashable, Sendable {
    case pending, answered, cancelled, expired
}

/// One of the questions an agent asks, and the options it offers.
package struct Question: Decodable, Hashable, Sendable, Identifiable {
    package struct Option: Decodable, Hashable, Sendable {
        package let label: String
        package let description: String?
    }

    package let id: String
    package let header: String
    package let text: String
    package let multiSelect: Bool
    package let options: [Option]

    private enum CodingKeys: String, CodingKey {
        case id, header, multiSelect, options
        case text = "question"
    }
}

/// What an agent waits on a person for, by its `kind`.
package enum RequestPayload: Hashable, Sendable {
    package struct Approval: Decodable, Hashable, Sendable {
        package struct Session: Decodable, Hashable, Sendable { package let label: String }
        package let title: String
        package let label: String
        package let detail: String
        package let reason: String?
        package let allowSession: Session?
    }

    case approval(Approval)
    case question([Question])
    case plan(markdown: String)
    /// A kind this build doesn't know.
    case unknown
}

/// What an agent waits on a person for, and how it stands.
package struct AgentRequest: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let status: RequestStatus
    package let payload: RequestPayload

    private enum CodingKeys: String, CodingKey { case id, status, payload }
    private enum PayloadKeys: String, CodingKey { case kind, questions, markdown }

    package init(from decoder: any Decoder) throws {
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
