import KoyoPhone
import KoyoWire
import SwiftUI

/// The camera, what to scan with it, a code a host shows, and Type the code, which takes the
/// code as the host writes it instead: the address, then the eight digits, on a keyboard of
/// digits and stops. A scanned code is tried once; it's tried again only after another was
/// scanned, so one held in view doesn't spend its tries. A typed one is tried each time it's
/// joined with, and stays to be put right when it didn't join. What's under the camera is
/// always as tall as its words need, the camera giving way to it and to the keyboard. Once a
/// code joined, `joined` is called: from inside a pool, it closes the screen.
struct JoinView: View {
    var joined: () -> Void = {}
    @Environment(Phone.self) private var phone
    @State private var tried: String?
    @State private var joining = false
    @State private var message: JoinMessage?
    /// Whether Type the code was pressed, and what's typed since.
    @State private var typing = false
    @State private var typed = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 0) {
            CameraScanner { code in scanned(code) }
                .overlay { if joining { ProgressView().tint(.white) } }
            VStack(spacing: 12) {
                Text(Words.scan)
                    .font(.headline)
                    .multilineTextAlignment(.center)
                if typing {
                    codeField
                } else {
                    Button(Words.typeCode) { typing = true }
                }
                if let message {
                    Text(message.text)
                        .foregroundStyle(.red)
                        .multilineTextAlignment(.center)
                        .accessibilityIdentifier("join-message")
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(24)
            .frame(maxWidth: .infinity)
            .background(.background)
        }
    }

    /// The code as it's typed, in the letters a code is shown in, its keyboard's return joining
    /// with it; then Join, which does too once something is typed.
    private var codeField: some View {
        VStack(spacing: 12) {
            TextField(Words.writtenCode, text: $typed)
                .font(.body.monospaced())
                .multilineTextAlignment(.center)
                .keyboardType(.numbersAndPunctuation)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.join)
                .onSubmit { joinTyped() }
                .focused($focused)
                .onAppear { focused = true }
                .padding(.horizontal, 16)
                .frame(minHeight: 44)
                .background(.fill.tertiary, in: .capsule)
                .accessibilityLabel(Words.typeCode)
                .accessibilityIdentifier("typed-code")
            Button(Words.join) { joinTyped() }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(joining || typed.allSatisfy(\.isWhitespace))
                .accessibilityIdentifier("join-typed-code")
        }
    }

    /// Joins with a code the camera read, unless it's the one tried last.
    private func scanned(_ code: String) {
        guard !joining, code != tried else { return }
        tried = code
        join(code) { JoinMessage($0) }
    }

    /// Joins with what's typed, as the core reads a code typed.
    private func joinTyped() {
        guard !joining else { return }
        join(typed) { JoinMessage(typed: $0) }
    }

    /// Joins with `code`, saying what `said` makes of why it didn't.
    private func join(_ code: String, said: @escaping @Sendable (PhoneFailure) -> JoinMessage) {
        joining = true
        message = nil
        Task {
            switch await phone.ask(.join(code: code)) {
            case .success: joined()
            case .failure(let failure): message = said(failure)
            case nil: break
            }
            joining = false
        }
    }
}
