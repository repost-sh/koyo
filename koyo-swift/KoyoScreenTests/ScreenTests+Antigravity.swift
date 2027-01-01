import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// Antigravity iPhone screens: InfoPage with Swarm, Artifacts, Subagents, and Fork Chat;
/// SwarmSheet Overview, Board, and Roster; ArtifactSheet; and multi-question RequestCard.
extension ScreenTests {
    @Test func antigravityInfo() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let session = try await Self.antigravityChat(on: phone, host: host)
        let worktree = try #require(Given.projects(of: try Given.listed()).first?.worktrees.last)
        phone.take(.update(try Given.checkout(of: worktree)))
        let page = InfoPage(
            worktree: worktree,
            chat: session,
            insets: EdgeInsets(),
            follows: true,
            onFork: { _ in }
        )
        try await Screen.check("antigravity-info", page.environment(phone))
    }

    @Test func antigravitySwarmOverview() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let sheet = SwarmSheet(
            swarm: try Self.sampleSwarm(),
            host: host,
            provider: .antigravity,
            initialTab: .overview
        )
        try await Screen.check("antigravity-swarm-overview", sheet.environment(phone))
    }

    @Test func antigravitySwarmBoard() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let sheet = SwarmSheet(
            swarm: try Self.sampleSwarm(),
            host: host,
            provider: .antigravity,
            initialTab: .board
        )
        try await Screen.check("antigravity-swarm-board", sheet.environment(phone))
    }

    @Test func antigravitySwarmRoster() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let sheet = SwarmSheet(
            swarm: try Self.sampleSwarm(),
            host: host,
            provider: .antigravity,
            initialTab: .roster
        )
        try await Screen.check("antigravity-swarm-roster", sheet.environment(phone))
    }

    @Test func antigravityArtifact() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let session = try await Self.antigravityChat(on: phone, host: host)
        let sheet = ArtifactSheet(artifact: try Self.sampleArtifact(), session: session)
        try await Screen.check("antigravity-artifact", sheet.environment(phone))
    }

    @Test func antigravityQuestions() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let session = try await Self.antigravityChat(on: phone, host: host)
        let request = try Self.sampleQuestions()
        let card = ScrollView {
            RequestCard(
                request: request,
                asking: true,
                words: RowWords(line: nil, lines: []),
                session: session
            )
            .padding(16)
        }
        .background(Color(uiColor: .systemBackground))
        try await Screen.check("antigravity-questions", card.environment(phone))
    }

    @Test func antigravitySubagentChat() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let (_, base) = try Given.threadUpdate("update-thread-work")
        let thread = try JSONDecoder().decode(
            ChatThread.self,
            from: Data(Self.subagentThreadJson(id: "child-alpha", parentId: base.id).utf8)
        )
        let view = ThreadView(
            id: "child-alpha",
            thread: thread,
            work: base.work,
            info: base.info,
            held: nil,
            runs: base.runs,
            items: base.items,
            requests: base.requests,
            rows: base.rows
        )
        let session = phone.chat(ChatKey(host: host, thread: view.id))
        await session.open()?.value
        phone.take(.update(.thread(host: host, view: view)))
        let tab = ChatTab(phone: phone, session: session)
        let page = ChatPage(tab: tab, insets: EdgeInsets())
        try await Screen.check("antigravity-subagent-chat", page.environment(phone))
    }

    @Test func antigravityOrchestrator() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let session = try await Self.antigravityChat(
            on: phone,
            host: host,
            infoJson: Self.orchestratorInfoJson,
            threadJson: Self.orchestratorThreadJson
        )
        let worktree = try #require(Given.projects(of: try Given.listed()).first?.worktrees.last)
        phone.take(.update(try Given.checkout(of: worktree)))
        let page = InfoPage(
            worktree: worktree,
            chat: session,
            insets: EdgeInsets(),
            follows: true,
            onFork: { _ in }
        )
        try await Screen.check("antigravity-orchestrator", page.environment(phone))
    }

    private static func antigravityChat(
        on phone: Phone,
        host: DeviceKey,
        infoJson: String = Self.antigravityInfoJson,
        threadJson: @MainActor (String) -> String = Self.antigravityThreadJson
    ) async throws
        -> ChatSession
    {
        let (_, base) = try Given.threadUpdate("update-thread-work")
        let info = try JSONDecoder().decode(ChatInfo.self, from: Data(infoJson.utf8))
        let thread = try JSONDecoder().decode(
            ChatThread.self,
            from: Data(threadJson(base.id).utf8)
        )
        let view = ThreadView(
            id: base.id,
            thread: thread,
            work: base.work,
            info: info,
            held: nil,
            runs: base.runs,
            items: base.items,
            requests: base.requests,
            rows: base.rows
        )
        let session = phone.chat(ChatKey(host: host, thread: view.id))
        await session.open()?.value
        phone.take(.update(.thread(host: host, view: view)))
        return session
    }

    private static func antigravityThreadJson(id: String) -> String {
        """
        {"id":"\(id)","cwd":"/Users/me/colosso","title":"Repo Audit",
         "provider":"antigravity","model":"gemini-4-neon","effort":"xhigh",
         "fast":false,"permission":"full_access","tabOpen":true,
         "sessionId":"agy-conv-123","additionalDirectories":["/Users/me/docs"],
         "agent":"reviewer"}
        """
    }

    private static func subagentThreadJson(id: String, parentId: String) -> String {
        """
        {"id":"\(id)","cwd":"/Users/me/colosso","title":"alpha · Inspect README.md",
         "provider":"antigravity","model":"gemini-4-carbon-low","effort":"low",
         "fast":false,"permission":"full_access","tabOpen":false,
         "parent":{"threadId":"\(parentId)","itemId":"item-sub-1"}}
        """
    }

    private static func sampleSwarm() throws -> Swarm {
        try JSONDecoder().decode(Swarm.self, from: Data(Self.swarmJson.utf8))
    }

    private static func sampleArtifact() throws -> Artifact {
        try JSONDecoder().decode(Artifact.self, from: Data(Self.artifactJson.utf8))
    }

    private static func sampleQuestions() throws -> AgentRequest {
        let json = """
            {"id":"req-1","itemId":"item-1","status":"pending","payload":{"kind":"question",
             "questions":[
               {"id":"q1","header":"Platform","question":"Target platform?","multiSelect":false,
                "options":[
                  {"label":"Desktop","description":"macOS GPUI app"},
                  {"label":"iPhone","description":"iOS SwiftUI app"},
                  {"label":"Both","description":"Full desktop and mobile support"}]},
               {"id":"q2","header":"Mode","question":"Execution mode?","multiSelect":false,
                "options":[
                  {"label":"Auto","description":"Act without asking"},
                  {"label":"Plan","description":"Write a plan first"}]},
               {"id":"q3","header":"Features","question":"Enable features?","multiSelect":true,
                "options":[
                  {"label":"Swarm Board","description":"Overview, Board and Roster"},
                  {"label":"Subagents","description":"Live child transcript drill-down"},
                  {"label":"Artifacts","description":"Markdown preview and review"}]}]}}
            """
        return try JSONDecoder().decode(AgentRequest.self, from: Data(json.utf8))
    }

    private static var swarmJson: String {
        """
        {"id":"swarm-1","title":"Repo Audit",
         "goal":{"title":"Audit fixture repo","line":"Inspect files and git state, then post findings."},
         "threads":[{"id":"t-1","title":"Repository audit",
           "goal":"Collect short findings from inspecting repository files and git state.",
           "members":["alpha","beta"]}],
         "members":[
           {"name":"alpha","role":"worker","state":"waiting","model":"gemini-4-carbon-low",
            "workspace":"inherit","task":"Inspect repository files and README.md",
            "threadId":"child-alpha","lastSeq":4},
           {"name":"beta","role":"worker","state":"working","model":"gemini-4-carbon-low",
            "workspace":"share","task":"Inspect git history and branches",
            "threadId":"child-beta","lastSeq":5},
           {"name":"coordinator","role":"coordinator","state":"waiting","model":"gemini-4-neon-xhigh",
            "workspace":"inherit","task":null,"threadId":null,"lastSeq":6}],
         "posts":[
           {"seq":1,"author":"coordinator","text":"@alpha Inspect `README.md` and post findings.","kind":"post","channel":"general","at":"18:48"},
           {"seq":4,"author":"alpha","text":"@coordinator **Done:** found `README.md` (58 bytes, 3 lines) describing the fixture repo.","kind":"post","channel":"general","at":"18:49"},
           {"seq":5,"author":"beta","text":"@coordinator **Done:** clean working tree on `main` at commit `ee32018`.","kind":"post","channel":"general","at":"18:49"}],
         "screenshots":[{"path":"/tmp/audit.png","caption":"Details card verified","author":"alpha","seq":4}]}
        """
    }

    private static var artifactJson: String {
        """
        {"path":"/tmp/implementation_plan.md","title":"Antigravity UI Verification Plan",
         "summary":"Verification plan covering subagents, Swarm Board, and structured Markdown artifacts.",
         "userFacing":true,"requestFeedback":true,
         "content":"# Antigravity UI Verification Plan\\n\\nThis plan outlines verification across **Desktop** and **iPhone**.\\n\\n## Objectives\\n- Verify `invoke_subagent` cards and live child threads.\\n- Confirm **Swarm Board** renders `Overview`, `Board`, and `Roster`.\\n- Review structured Markdown artifacts with `Approve and Proceed`."}
        """
    }

    private static func ago(_ minutes: Double) -> String {
        Date.now.addingTimeInterval(-minutes * 60 - 20)
            .formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
    }

    private static var antigravityInfoJson: String {
        """
        {"subagents":[
           {"id":"a","description":"alpha · Inspect README.md","agent_type":"swarm",
            "thread_id":"child-alpha","says":"Completed","working":false,"failed":false,
            "timed":{"from":"\(Self.ago(4))","until":"\(Self.ago(2))"}},
           {"id":"b","description":"beta · Inspect git history","agent_type":"swarm:share",
            "thread_id":"child-beta","says":"Running","working":true,"failed":false,
            "timed":{"from":"\(Self.ago(2))","until":null}}],
         "context":{"percent":2,"says":"2 % · 24k of 1048k","nearly_full":false},
         "progress":null,
         "swarm":\(swarmJson),
         "artifacts":[\(artifactJson)]}
        """
    }

    private static func orchestratorThreadJson(id: String) -> String {
        """
        {"id":"\(id)","cwd":"/Users/me/colosso","title":"Finish USD balance prefunding fixes",
         "provider":"antigravity","model":"gemini-pro-orchestrator",
         "fast":false,"permission":"full_access","tabOpen":true,
         "sessionId":"agy-orch-9501"}
        """
    }

    private static var orchestratorInfoJson: String {
        let planArtifact = """
            {"path":"orchestrator://plan","title":"Execution Plan",
             "summary":"Active Orchestrator execution plan",
             "userFacing":true,"requestFeedback":false,
             "content":"# Execution Plan\\n\\n## Steps\\n1. Wire `update_steps` into Progress.\\n2. Discover subagent descriptors from disk."}
            """
        return """
            {"subagents":[
               {"id":"s1","description":"QA Worker Group A","agent_type":"qa-worker",
                "thread_id":"child-qa","says":"Running","working":true,"failed":false,
                "timed":{"from":"\(Self.ago(3))","until":null}}],
             "context":{"percent":18,"says":"18 % · 189k of 1048k","nearly_full":false},
             "progress":{"share":0.5,"percent":"50%","count":"1 of 2","closed":false,
               "timed":{"from":"\(Self.ago(4))","until":null},
               "phases":[
                 {"id":"1","title":"Rebase branch onto origin/main","detail":null,
                  "status":"done","open":false,"timed":{"from":"\(Self.ago(4))","until":"\(Self.ago(3))"},
                  "count":null,"steps":[]},
                 {"id":"2","title":"Wire sandbox REST endpoints","detail":null,
                  "status":"running","open":true,"timed":{"from":"\(Self.ago(2))","until":null},
                  "count":null,"steps":[]}],
               "note":{"kind":"now","says":"Wire sandbox REST endpoints"},"doubted":null},
             "orchestrator":{"phase":"executing","plannerModel":"Gemini Carbon",
               "executorModel":"Gemini Helium","activeModel":"Gemini Helium",
               "handoffs":2,"planPath":"orchestrator://plan"},
             "artifacts":[\(planArtifact)]}
            """
    }
}
