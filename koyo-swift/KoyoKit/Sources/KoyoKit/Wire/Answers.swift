import Foundation

/// What the phone answers a request with (`koyo_phone::Answer`).
public enum Answer: Decodable, Hashable, Sendable {
    case done
    case threads([ThreadSummary])
    case thread(ChatThread)
    case opened(ThreadView)
    case terminals([TerminalSummary])
    case terminal(TerminalRecord)
    case branches(Bases)
    case servers([CloudServer])
    /// What a worktree is made as, or nil while its name names nothing for a new branch.
    case preview(WorktreePreview?)
    case offeredFiles([OfferedFile])
    /// The worktree made, as the projects list has it.
    case created(Worktree)
    case inspected(Deleting)
    /// The worktree is gone; its branch stayed, for this reason, when it was to go and couldn't.
    case deleted(branchKept: String?)

    private struct Deleted: Decodable {
        let branchKept: String?

        private enum CodingKeys: String, CodingKey {
            case branchKept = "branch_kept"
        }
    }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "done": self = .done
        case "threads": self = .threads(try tagged.value())
        case "thread": self = .thread(try tagged.value())
        case "opened": self = .opened(try tagged.value())
        case "terminals": self = .terminals(try tagged.value())
        case "terminal": self = .terminal(try tagged.value())
        case "branches": self = .branches(try tagged.value())
        case "servers": self = .servers(try tagged.value())
        case "preview": self = .preview(try tagged.value())
        case "offered_files": self = .offeredFiles(try tagged.value())
        case "created": self = .created(try tagged.value())
        case "inspected": self = .inspected(try tagged.value())
        case "deleted": self = .deleted(branchKept: try tagged.value(Deleted.self).branchKept)
        default: throw tagged.unknown("answer")
        }
    }
}

/// Why a host refused this phone (`Refusal`).
public enum Refusal: Decodable, Hashable, Sendable {
    case notInPool, removed, codeRefused, badProof, badEntry
    case unchanged(String)
    case notOffered(Service)
    case serviceDown(Service, String)

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "not_in_pool": self = .notInPool
        case "removed": self = .removed
        case "code_refused": self = .codeRefused
        case "bad_proof": self = .badProof
        case "bad_entry": self = .badEntry
        case "unchanged": self = .unchanged(try tagged.value())
        case "not_offered": self = .notOffered(try tagged.value())
        case "service_down":
            var fields = try tagged.fields()
            self = .serviceDown(try fields.decode(Service.self), try fields.decode(String.self))
        default: throw tagged.unknown("refusal")
        }
    }
}

/// Why a host refused what it was asked to change in the pool (`AskRefused`).
public enum AskRefused: Decodable, Hashable, Sendable {
    case unknownDevice(DeviceKey)
    case unchanged(String)

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "unknown_device": self = .unknownDevice(try tagged.value())
        case "unchanged": self = .unchanged(try tagged.value())
        default: throw tagged.unknown("refusal to change the pool")
        }
    }
}

/// What stopped what the phone was asked to do (`koyo_phone::PhoneError`), by its case.
public enum PhoneError: Decodable, Hashable, Sendable {
    /// Nothing answered at the address in time: the host is off, or Tailscale isn't connected.
    case unreachable(address: String, detail: String)
    case wire(Behind)
    case wrongKey(expected: DeviceKey, found: DeviceKey)
    case badProof
    case refused(Refusal)
    case asked(AskRefused)
    case unknownDevice(DeviceKey)
    case notAHost(DeviceKey)
    case noHost
    case noAnswer
    case service(Service, detail: String)
    /// A code that doesn't read as one.
    case code(String)
    case file(String)
    case notAttached(String)
    case noKey(String)
    case request(String)
    case failed(String)

    private struct Unreachable: Decodable {
        let address: String
        let detail: String
    }
    private struct WrongKey: Decodable {
        let expected: DeviceKey
        let found: DeviceKey
    }
    private struct ServiceFailed: Decodable {
        let service: Service
        let detail: String
    }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "unreachable":
            let fields = try tagged.value(Unreachable.self)
            self = .unreachable(address: fields.address, detail: fields.detail)
        case "wire": self = .wire(try tagged.value())
        case "wrong_key":
            let fields = try tagged.value(WrongKey.self)
            self = .wrongKey(expected: fields.expected, found: fields.found)
        case "bad_proof": self = .badProof
        case "refused": self = .refused(try tagged.value())
        case "asked": self = .asked(try tagged.value())
        case "unknown_device": self = .unknownDevice(try tagged.value())
        case "not_a_host": self = .notAHost(try tagged.value())
        case "no_host": self = .noHost
        case "no_answer": self = .noAnswer
        case "service":
            let fields = try tagged.value(ServiceFailed.self)
            self = .service(fields.service, detail: fields.detail)
        case "code": self = .code(try tagged.value())
        case "file": self = .file(try tagged.value())
        case "not_attached": self = .notAttached(try tagged.value())
        case "no_key": self = .noKey(try tagged.value())
        case "request": self = .request(try tagged.value())
        case "failed": self = .failed(try tagged.value())
        default: throw tagged.unknown("error")
        }
    }
}

/// What stopped a request, as the core says it: its case, to switch on, and the sentence it says,
/// to show where no screen has words of its own for the case.
public struct PhoneFailure: Error, Hashable, Sendable {
    public let error: PhoneError
    public let says: String

    public init(_ error: PhoneError, says: String) {
        self.error = error
        self.says = says
    }

    /// A request or an answer that this build couldn't write or read, which a core of another
    /// build than the app's would make.
    static func unread(_ error: any Error) -> PhoneFailure {
        let said = String(describing: error)
        return PhoneFailure(.failed(said), says: said)
    }
}

/// A request's outcome as the C boundary writes it: `{"Ok": answer}`, or `{"Err": error,
/// "says": sentence}`.
struct Outcome: Decodable {
    let result: Result<Answer, PhoneFailure>

    private enum CodingKeys: String, CodingKey {
        case ok = "Ok"
        case err = "Err"
        case says
    }

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.ok) {
            result = .success(try container.decode(Answer.self, forKey: .ok))
        } else {
            result = .failure(
                PhoneFailure(
                    try container.decode(PhoneError.self, forKey: .err),
                    says: try container.decode(String.self, forKey: .says)
                )
            )
        }
    }
}

/// What the phone hands the app as it changes (`koyo_phone::Update`), as JSON; a terminal's
/// screen comes packed instead (`TerminalFrame`).
public enum Update: Decodable, Hashable, Sendable {
    case state(PhoneState)
    /// The pool's projects as one list, with the worktrees of each, as they are now: a host whose
    /// projects were followed listed them again or a project's worktrees, one added, removed or
    /// changed there by any device, or the host was removed.
    case projects([Project])
    /// A host's chats, watched since they were asked for, as they are now.
    case threads(host: DeviceKey, threads: [ThreadSummary])
    /// A host's terminals, followed since they were asked for, as they are now.
    case terminals(host: DeviceKey, terminals: [TerminalSummary])
    /// An open chat, as it is now.
    case thread(host: DeviceKey, view: ThreadView)
    /// An attached terminal's connection ended, and it takes no keys until it's attached again,
    /// or it was.
    case terminalLink(host: DeviceKey, terminal: String, attached: Bool)
    /// An attached terminal was closed on its host, by any device (D13).
    case terminalClosed(host: DeviceKey, terminal: String)

    private struct Thread: Decodable {
        let host: DeviceKey
        let thread: ThreadView
    }
    private struct Threads: Decodable {
        let host: DeviceKey
        let threads: [ThreadSummary]
    }
    private struct Terminals: Decodable {
        let host: DeviceKey
        let terminals: [TerminalSummary]
    }
    private struct Link: Decodable {
        let host: DeviceKey
        let terminal: String
        let attached: Bool
    }
    private struct Closed: Decodable {
        let host: DeviceKey
        let terminal: String
    }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "state": self = .state(try tagged.value())
        case "projects": self = .projects(try tagged.value())
        case "threads":
            let fields = try tagged.value(Threads.self)
            self = .threads(host: fields.host, threads: fields.threads)
        case "terminals":
            let fields = try tagged.value(Terminals.self)
            self = .terminals(host: fields.host, terminals: fields.terminals)
        case "thread":
            let fields = try tagged.value(Thread.self)
            self = .thread(host: fields.host, view: fields.thread)
        case "terminal_link":
            let fields = try tagged.value(Link.self)
            self = .terminalLink(
                host: fields.host,
                terminal: fields.terminal,
                attached: fields.attached
            )
        case "terminal_closed":
            let fields = try tagged.value(Closed.self)
            self = .terminalClosed(host: fields.host, terminal: fields.terminal)
        default: throw tagged.unknown("update")
        }
    }
}
