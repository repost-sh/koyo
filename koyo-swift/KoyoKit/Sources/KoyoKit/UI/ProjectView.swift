import SwiftUI

/// A project of the pool: one section per worktree, whatever host it's on, its row naming the
/// host after the branch, quieter, as the Mac's sidebar does, with how the host stands while it
/// isn't connected (`docs/hosts.md` 6.1, 6.6). Under each, the chats and terminals open there,
/// which every device shares (D13), and New Chat and New Terminal, which make one there and open
/// it. Each connected host's lists follow it while it shows, as the core says they change; they're
/// asked for again each time it shows, as a host connects and as the app comes back. A host that
/// can't be reached keeps what it listed last.
struct ProjectView: View {
    let phone: Phone
    let key: Project.Key
    @Binding var path: [Route]
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    @State private var shown = 0
    @State private var making = false
    @Environment(\.scenePhase) private var scenePhase

    private var project: Project? { phone.project(key) }
    private var worktrees: [Worktree] { project?.worktrees ?? [] }

    /// The hosts its worktrees are on, each once, in the order of its worktrees.
    private var hosts: [DeviceKey] {
        worktrees.reduce(into: []) { hosts, worktree in
            if !hosts.contains(worktree.host) { hosts.append(worktree.host) }
        }
    }

    var body: some View {
        List {
            ForEach(hosts, id: \.self) { host in
                if let failure = failures[host], let device = phone.device(host) {
                    Text(Words.failed(failure, host: device))
                        .foregroundStyle(.secondary)
                }
            }
            ForEach(worktrees) { worktree in
                Section {
                    ForEach((phone.threads[worktree.host] ?? []).filter { $0.tabOpen && within($0.cwd, worktree) }) { thread in
                        let chat = ChatRef(id: thread.id, title: thread.title, made: false)
                        NavigationLink(value: Route.chat(worktree.host, chat)) {
                            Label(thread.title.isEmpty ? Words.untitledChat : thread.title, systemImage: "bubble.left")
                        }
                        .accessibilityIdentifier("chat-\(thread.id)")
                    }
                    ForEach((phone.terminalLists[worktree.host] ?? []).filter { $0.worktree?.path == worktree.path }) { record in
                        NavigationLink(value: Route.terminal(worktree.host, record)) {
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
                } header: {
                    HStack(spacing: 6) {
                        Text(worktree.head.shown)
                        let host = phone.device(worktree.host)
                        Standing(words: Words.onRow(host), working: host?.state == .reconnecting)
                            .foregroundStyle(.tertiary)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .navigationTitle(project?.name ?? "")
        .refreshable { await load() }
        .onAppear { shown += 1 }
        .task(id: Shown(count: shown, phase: scenePhase, states: hosts.map { phone.device($0)?.state })) {
            guard scenePhase == .active, shown > 0 else { return }
            await load()
        }
    }

    /// Whether `cwd` is in `worktree`'s folder, which a chat's working folder may be under.
    private func within(_ cwd: String, _ worktree: Worktree) -> Bool {
        cwd == worktree.path || cwd.hasPrefix(worktree.path + "/")
    }

    /// Each connected host's chats and terminals, followed from now on.
    private func load() async {
        for host in hosts {
            guard phone.device(host)?.state == .connected else {
                failures[host] = nil
                continue
            }
            failures[host] = await phone.watchThreads(on: host)
            guard failures[host] == nil else { continue }
            failures[host] = await phone.followTerminals(on: host)
        }
    }

    /// A new chat working in `worktree`, on its host, opened ready to type.
    private func makeChat(in worktree: Worktree) async {
        making = true
        defer { making = false }
        switch await phone.ask(.createThread(host: worktree.host, cwd: worktree.path)) {
        case .success(.thread(let made)):
            failures[worktree.host] = nil
            path.append(.chat(worktree.host, ChatRef(id: made.id, title: made.title, made: true)))
        case .failure(let failed):
            failures[worktree.host] = failed
        case .success, nil:
            break
        }
    }

    /// A new terminal running its host's shell in `worktree`, opened attached.
    private func makeTerminal(in worktree: Worktree) async {
        making = true
        defer { making = false }
        switch await phone.ask(.openTerminal(host: worktree.host, worktree: worktree.path)) {
        case .success(.terminal(let record)):
            failures[worktree.host] = nil
            path.append(.terminal(worktree.host, record))
        case .failure(let failed):
            failures[worktree.host] = failed
        case .success, nil:
            break
        }
    }

    /// What the lists are asked again for: the screen showing again, the app coming back, a host
    /// of its worktrees standing otherwise.
    private struct Shown: Equatable {
        let count: Int
        let phase: ScenePhase
        let states: [DeviceState?]
    }
}
