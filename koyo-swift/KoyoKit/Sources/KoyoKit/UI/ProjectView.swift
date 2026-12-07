import SwiftUI

/// A project on a host: one section per worktree, under it the chats and terminals open there,
/// which every device shares (D13), and New Chat and New Terminal, which make one there and
/// open it. Its lists follow the host while it shows, as the core says they change; they're
/// asked for again each time it shows and as the app comes back.
struct ProjectView: View {
    let phone: Phone
    let host: DeviceKey
    let project: Project
    @Binding var path: [Route]
    @State private var failure: PhoneFailure?
    @State private var shown = 0
    @State private var making = false
    @Environment(\.scenePhase) private var scenePhase

    private var worktrees: [Worktree] {
        phone.worktrees[ProjectKey(host: host, project: project.path)] ?? []
    }

    private var threads: [ThreadSummary] { phone.threads[host] ?? [] }
    private var terminals: [TerminalRecord] { phone.terminalLists[host] ?? [] }

    var body: some View {
        List {
            if let failure, let device = phone.device(host) {
                Text(Words.failed(failure, host: device))
                    .foregroundStyle(.secondary)
            }
            ForEach(worktrees) { worktree in
                Section(worktree.head.shown) {
                    ForEach(threads.filter { $0.tabOpen && within($0.cwd, worktree) }) { thread in
                        let chat = ChatRef(id: thread.id, title: thread.title, made: false)
                        NavigationLink(value: Route.chat(host, chat)) {
                            Label(thread.title.isEmpty ? Words.untitledChat : thread.title, systemImage: "bubble.left")
                        }
                        .accessibilityIdentifier("chat-\(thread.id)")
                    }
                    ForEach(terminals.filter { $0.worktree?.path == worktree.path }) { record in
                        NavigationLink(value: Route.terminal(host, record)) {
                            Label(record.shown, systemImage: "terminal")
                        }
                        .accessibilityIdentifier("terminal-\(record.handle)")
                    }
                    Button { Task { await makeChat(in: worktree) } } label: {
                        Label(Words.makeChat, systemImage: "plus.bubble")
                    }
                    .disabled(making)
                    Button { Task { await makeTerminal(in: worktree) } } label: {
                        Label(Words.makeTerminal, systemImage: "plus.rectangle")
                    }
                    .disabled(making)
                }
            }
        }
        .navigationTitle(project.name)
        .refreshable { await load() }
        .onAppear { shown += 1 }
        .task(id: Shown(count: shown, phase: scenePhase)) {
            guard scenePhase == .active, shown > 0 else { return }
            await load()
        }
    }

    /// Whether `cwd` is in `worktree`'s folder, which a chat's working folder may be under.
    private func within(_ cwd: String, _ worktree: Worktree) -> Bool {
        cwd == worktree.path || cwd.hasPrefix(worktree.path + "/")
    }

    private func load() async {
        failure = await phone.follow(project.path, on: host)
        guard failure == nil else { return }
        failure = await phone.watchThreads(on: host)
        guard failure == nil else { return }
        failure = await phone.followTerminals(on: host)
    }

    /// A new chat working in `worktree`, opened ready to type.
    private func makeChat(in worktree: Worktree) async {
        making = true
        defer { making = false }
        switch await phone.ask(.createThread(host: host, cwd: worktree.path)) {
        case .success(.thread(let made)):
            failure = nil
            path.append(.chat(host, ChatRef(id: made.id, title: made.title, made: true)))
        case .failure(let failed):
            failure = failed
        case .success, nil:
            break
        }
    }

    /// A new terminal running the host's shell in `worktree`, opened attached.
    private func makeTerminal(in worktree: Worktree) async {
        making = true
        defer { making = false }
        switch await phone.ask(.openTerminal(host: host, worktree: worktree.path)) {
        case .success(.terminal(let record)):
            failure = nil
            path.append(.terminal(host, record))
        case .failure(let failed):
            failure = failed
        case .success, nil:
            break
        }
    }

    /// What the lists are asked again for: the screen showing again, the app coming back.
    private struct Shown: Equatable {
        let count: Int
        let phase: ScenePhase
    }
}
