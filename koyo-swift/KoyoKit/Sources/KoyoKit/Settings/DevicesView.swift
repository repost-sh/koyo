import SwiftUI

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
