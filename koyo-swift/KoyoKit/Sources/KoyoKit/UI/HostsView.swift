import SwiftUI

/// A chat a screen leads to: its id and title, and whether this phone just made it, which opens
/// it ready to type.
struct ChatRef: Hashable {
    let id: String
    let title: String
    let made: Bool
}

/// Where the hosts' screens lead.
enum Route: Hashable {
    case project(DeviceKey, Project)
    case chat(DeviceKey, ChatRef)
    case terminal(DeviceKey, TerminalRecord)
    case devices
}

/// The pool's hosts, one section each (`docs/remote.md` 10.5): beside a host's name how it
/// stands when it isn't connected, under it its projects, followed from when each host connects,
/// as the core says one is added or removed there, and asked for again as the app comes back.
/// Under a host that was set up again, **Join…**, to scan its new code.
struct HostsView: View {
    let phone: Phone
    let scanner: any CodeScanner
    @State private var path: [Route] = []
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    @State private var joining = false
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(phone.hosts) { host in
                    Section {
                        if host.state == .offline || host.state == .setUpAgain {
                            Text(Words.unreached(host))
                                .foregroundStyle(.secondary)
                            if host.state == .setUpAgain {
                                Button(Words.join) { joining = true }
                            }
                        } else if let failure = failures[host.key] {
                            Text(Words.failed(failure, host: host))
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(phone.projects[host.key] ?? []) { project in
                                NavigationLink(value: Route.project(host.key, project)) {
                                    Label(project.name, systemImage: "folder")
                                }
                            }
                        }
                    } header: {
                        HStack {
                            Text(host.name)
                            Spacer()
                            if let beside = Words.beside(host) {
                                Text(beside)
                            }
                        }
                        .accessibilityElement(children: .combine)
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
                case .project(let host, let project):
                    ProjectView(phone: phone, host: host, project: project, path: $path)
                case .chat(let host, let chat):
                    ChatView(phone: phone, host: host, chat: chat)
                case .terminal(let host, let record):
                    TerminalScreen(phone: phone, host: host, record: record)
                case .devices:
                    DevicesView(phone: phone, scanner: scanner)
                }
            }
        }
        .sheet(isPresented: $joining) {
            JoinView(phone: phone, scanner: scanner) { joining = false }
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
                        Text(state)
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
