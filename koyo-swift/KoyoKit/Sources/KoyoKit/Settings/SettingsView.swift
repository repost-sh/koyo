import KoyoPhone
import KoyoWire
import SwiftUI

/// Settings, over everything, from the home's gear and every session's menu: the pool's hosts,
/// Add Host, which takes a host's code as the join screen does, and Your devices; how much of an
/// agent's work a chat shows, the Mac's verbosity; the terminal's font size; and the key bar's
/// feel and keys. What's set here is this phone's own.
struct SettingsView: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    @State private var adding = false
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.chatVerbosity) private var verbosity: VerbosityPreset
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section(Words.hosts) {
                    ForEach(phone.hosts) { host in
                        HStack(spacing: 12) {
                            Image(systemName: host.glyph)
                                .foregroundStyle(palette.muted)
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
                        DevicesView()
                    } label: {
                        Label(Words.devices, systemImage: "laptopcomputer.and.iphone")
                    }
                    .accessibilityIdentifier("devices")
                }
                Section {
                    Picker(Words.verbosity, selection: $verbosity) {
                        ForEach(VerbosityPreset.allCases, id: \.self) { preset in
                            Text(preset.rawValue).tag(preset)
                        }
                    }
                    .accessibilityIdentifier("chat-verbosity")
                } header: {
                    Text(Words.chat)
                } footer: {
                    Text(Words.verbosityAbout)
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
            .joinSheet(isPresented: $adding)
        }
    }
}
