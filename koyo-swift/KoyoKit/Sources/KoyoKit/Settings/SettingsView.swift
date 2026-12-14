import SwiftUI

/// Settings, over everything, from the home's gear and every session's menu: the pool's hosts,
/// Add Host, which scans a host's code as the join screen does, and Your devices; the terminal's
/// font size; and the key bar's feel and keys. What's set here is this phone's own.
struct SettingsView: View {
    let phone: Phone
    let scanner: any CodeScanner
    @State private var adding = false
    @AppStorage(Preferences.fontSize) private var fontSize = Preferences.defaultFontSize
    @AppStorage(Preferences.haptics) private var haptics = true
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section(Words.hosts) {
                    ForEach(phone.hosts) { host in
                        HStack(spacing: 12) {
                            Image(systemName: host.glyph)
                                .foregroundStyle(Palette.muted)
                                .frame(width: 28)
                                .accessibilityHidden(true)
                            Text(host.name)
                            Spacer()
                            if let state = Words.state(of: host) {
                                Standing(words: state, working: host.state == .reconnecting)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                    Button {
                        adding = true
                    } label: {
                        Label {
                            Text(Words.addHost)
                        } icon: {
                            AddHostGlyph()
                        }
                    }
                    .accessibilityIdentifier("add-host")
                    NavigationLink {
                        DevicesView(phone: phone, scanner: scanner)
                    } label: {
                        Label(Words.devices, systemImage: "laptopcomputer.and.iphone")
                    }
                    .accessibilityIdentifier("devices")
                }
                Section(Words.terminal) {
                    Stepper(value: $fontSize, in: Preferences.fontSizes, step: 1) {
                        LabeledContent(Words.fontSize, value: Words.points(fontSize))
                    }
                    .accessibilityIdentifier("font-size")
                }
                Section(Words.keyboard) {
                    Toggle(Words.haptics, isOn: $haptics)
                    NavigationLink(Words.keys) {
                        KeyBarSettings()
                    }
                    .accessibilityIdentifier("keys")
                }
            }
            .navigationTitle(Words.settings)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(Words.done, systemImage: "checkmark") { dismiss() }
                        .accessibilityIdentifier("close-settings")
                }
            }
            .sheet(isPresented: $adding) {
                JoinView(phone: phone, scanner: scanner) { adding = false }
            }
        }
    }
}
