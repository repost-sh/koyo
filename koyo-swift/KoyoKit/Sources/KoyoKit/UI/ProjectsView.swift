import SwiftUI

/// A chat a screen leads to: its id and title, and whether this phone just made it, which opens
/// it ready to type.
struct ChatRef: Hashable {
    let id: String
    let title: String
    let made: Bool
}

/// Where the projects' screens lead.
enum Route: Hashable {
    case project(Project.Key)
    case chat(DeviceKey, ChatRef)
    case terminal(DeviceKey, TerminalRecord)
    case devices
}

/// The pool's projects, one list whatever hosts hold them (`docs/hosts.md` 6.6), as the core
/// groups them: followed on each host from when it connects, as the core says they change, and
/// asked for again as the app comes back. A host that can't be reached keeps its projects listed
/// as they were last; each worktree's row says how its host stands (`ProjectView`). Above them,
/// why following a connected host's projects failed, when it did.
struct ProjectsView: View {
    let phone: Phone
    let scanner: any CodeScanner
    @State private var path: [Route] = []
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(phone.hosts.filter { $0.state == .connected }) { host in
                    if let failure = failures[host.key] {
                        Text(Words.failed(failure, host: host))
                            .foregroundStyle(.secondary)
                    }
                }
                ForEach(phone.projects) { project in
                    NavigationLink(value: Route.project(project.key)) {
                        Label(project.name, systemImage: "folder")
                    }
                }
            }
            .navigationTitle("Koyo")
            .task(id: Ask(states: Dictionary(uniqueKeysWithValues: phone.hosts.map { ($0.key, $0.state) }), phase: scenePhase)) {
                guard scenePhase == .active else { return }
                for host in phone.hosts where host.state == .connected {
                    failures[host.key] = await phone.followProjects(on: host.key)
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    NavigationLink(value: Route.devices) {
                        Label(Words.devices, systemImage: "laptopcomputer.and.iphone")
                    }
                    .accessibilityIdentifier("devices")
                }
            }
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .project(let key):
                    ProjectView(phone: phone, key: key, path: $path)
                case .chat(let host, let chat):
                    ChatView(phone: phone, host: host, chat: chat)
                case .terminal(let host, let record):
                    TerminalScreen(phone: phone, host: host, record: record)
                case .devices:
                    DevicesView(phone: phone, scanner: scanner)
                }
            }
        }
    }

    /// What the hosts' projects are followed again for: a host's state changing, the app coming
    /// back.
    private struct Ask: Equatable {
        let states: [DeviceKey: DeviceState]
        let phase: ScenePhase
    }
}

/// The pool's devices, the same list as on every device (`docs/remote.md` 10.1): each one's
/// name and how it stands, Remove, which asks first, and **Join…**, which scans a host's code to
/// join its pool, as the Mac's does. Removing this phone takes it back to the join screen, with a
/// host to tell or none.
struct DevicesView: View {
    let phone: Phone
    let scanner: any CodeScanner
    @State private var removing: Device?
    @State private var failure: PhoneFailure?
    @State private var joining = false

    var body: some View {
        List {
            if let failure, let host = phone.hosts.first {
                Text(Words.failed(failure, host: host))
                    .foregroundStyle(.secondary)
            }
            ForEach(phone.devices) { device in
                HStack {
                    Text(device.name)
                    Spacer()
                    if let state = Words.state(of: device) {
                        Standing(words: state, working: device.state == .reconnecting)
                            .foregroundStyle(.secondary)
                    }
                }
                .accessibilityElement(children: .combine)
                .swipeActions {
                    Button(Words.remove, role: .destructive) { removing = device }
                }
                .accessibilityAction(named: Words.remove) { removing = device }
            }
        }
        .navigationTitle(Words.devices)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(Words.join) { joining = true }
                    .accessibilityIdentifier("join")
            }
        }
        .sheet(isPresented: $joining) {
            JoinView(phone: phone, scanner: scanner) { joining = false }
        }
        .confirmationDialog(
            removing.map { Words.removeDevice($0.name) } ?? "",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible,
            presenting: removing
        ) { device in
            Button(Words.remove, role: .destructive) { remove(device) }
                .accessibilityIdentifier("confirm-remove")
        } message: { device in
            if let untold = Words.removing(device, among: phone.devices) {
                Text(untold)
            }
        }
    }

    private func remove(_ device: Device) {
        Task {
            switch await phone.ask(.remove(device: device.key)) {
            case .success: failure = nil
            case .failure(let failed): failure = failed
            case nil: break
            }
        }
    }
}
