import Foundation

/// A device's key, which is its id: 64 hexadecimal digits, as the core writes it.
public struct DeviceKey: Codable, Hashable, Sendable {
    public let hex: String

    public init(hex: String) { self.hex = hex }

    public init(from decoder: any Decoder) throws {
        hex = try decoder.singleValueContainer().decode(String.self)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(hex)
    }
}

/// A terminal's grid, the daemon's `Size`: cells, and each cell's size in pixels.
public struct Grid: Codable, Hashable, Sendable {
    public var cols: Int
    public var rows: Int
    public var cellWidthPx: Int
    public var cellHeightPx: Int

    public init(cols: Int, rows: Int, cellWidthPx: Int, cellHeightPx: Int) {
        self.cols = cols
        self.rows = rows
        self.cellWidthPx = cellWidthPx
        self.cellHeightPx = cellHeightPx
    }

    enum CodingKeys: String, CodingKey {
        case cols, rows
        case cellWidthPx = "cell_width_px"
        case cellHeightPx = "cell_height_px"
    }
}

/// A file to send with a message: where the app put it, and the name and type it goes by.
public struct FileToSend: Codable, Hashable, Sendable {
    public var path: String
    public var name: String
    public var mime: String

    public init(path: String, name: String, mime: String) {
        self.path = path
        self.name = name
        self.mime = mime
    }
}

/// What the app does to a terminal (`koyo_phone::Act`).
public enum TerminalAct: Encodable, Hashable, Sendable {
    /// Attaches it in control, in the phone's grid; its screens come as frames.
    case attach(Grid)
    case type(String)
    /// A key the engine reads as a chord: `esc`, `tab`, `up`, `ctrl+c`, `alt+b`.
    case key(String)
    case paste(String)
    case resize(Grid)
    case detach
    case close(force: Bool)

    public func encode(to encoder: any Encoder) throws {
        switch self {
        case .attach(let grid): try encoder.variant("attach", ["grid": grid])
        case .type(let text): try encoder.variant("type", ["text": text])
        case .key(let key): try encoder.variant("key", ["key": key])
        case .paste(let text): try encoder.variant("paste", ["text": text])
        case .resize(let grid): try encoder.variant("resize", ["grid": grid])
        case .detach: try encoder.variant("detach")
        case .close(let force): try encoder.variant("close", ["force": force])
        }
    }
}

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

/// What the app asks of the phone (`koyo_phone::Request`), sent as serde reads it.
public enum PhoneRequest: Encodable, Hashable, Sendable {
    case join(code: String)
    case remove(device: DeviceKey)
    /// Follows a host's projects and the worktrees of each, in the one list of the pool's.
    case projects(host: DeviceKey)
    case threads(host: DeviceKey)
    case createThread(host: DeviceKey, cwd: String)
    case openThread(host: DeviceKey, thread: String)
    /// Stops following a chat here; it stays as it is everywhere.
    case leaveThread(host: DeviceKey, thread: String)
    /// Closes a chat on every device, which stops it (D13).
    case closeThread(host: DeviceKey, thread: String)
    case send(host: DeviceKey, thread: String, text: String, files: [FileToSend])
    case stop(host: DeviceKey, thread: String)
    case respond(host: DeviceKey, respond: Respond)
    case terminals(host: DeviceKey, worktree: String?)
    case openTerminal(host: DeviceKey, worktree: String)
    case terminal(host: DeviceKey, terminal: String, act: TerminalAct)

    /// The answer to `requestId`, what the agent working in `threadId` asks (`RespondParams`).
    public struct Respond: Encodable, Hashable, Sendable {
        let threadId: String
        let requestId: String
        let response: AgentResponse
    }

    enum CodingKeys: String, CodingKey {
        case join, remove, projects, threads, send, stop, respond, terminals, terminal
        case createThread = "create_thread"
        case openThread = "open_thread"
        case leaveThread = "leave_thread"
        case closeThread = "close_thread"
        case openTerminal = "open_terminal"
    }
}
