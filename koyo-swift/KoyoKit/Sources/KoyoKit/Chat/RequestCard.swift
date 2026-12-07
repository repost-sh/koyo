import SwiftUI

/// What an agent asks, and, while it's the one a person can answer, the answers: an approval
/// allowed or denied, a question's options chosen, a plan implemented or dismissed. Once it
/// isn't, what became of it, in the words the core sends. The buttons say what the Mac's say.
struct RequestCard: View {
    let request: AgentRequest
    let asking: Bool
    let words: RowWords
    let session: ChatSession
    @State private var chosen: [String: Set<String>] = [:]

    private var answering: Bool { asking && request.status == .pending }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            switch request.payload {
            case .approval where request.status != .pending:
                Text(words.line ?? "").foregroundStyle(.secondary)
            case .question where !answering:
                ForEach(Array(words.lines.enumerated()), id: \.offset) { _, line in
                    Text(line).foregroundStyle(.secondary)
                }
            case .approval(let approval):
                Text(approval.title).bold()
                Text(approval.label)
                if !approval.detail.isEmpty {
                    Text(approval.detail).font(.callout.monospaced()).lineLimit(8)
                }
                if let reason = approval.reason {
                    Text(reason).foregroundStyle(.secondary)
                }
                if answering {
                    HStack {
                        answer("Allow", .approval(.allow, message: nil), prominent: true)
                        if let session = approval.allowSession {
                            answer(session.label, .approval(.allowSession, message: nil))
                        }
                        answer("Deny", .approval(.deny, message: nil))
                    }
                }
            case .question(let questions):
                ForEach(questions) { question in
                    QuestionView(question: question, answering: answering, chosen: choice(of: question)) {
                        if questions.count == 1, !question.multiSelect { respond(.question(answers: answers)) }
                    }
                }
                if answering, questions.count > 1 || questions.contains(where: \.multiSelect) {
                    answer("Send", .question(answers: answers), prominent: true)
                        .disabled(chosen.values.allSatisfy(\.isEmpty))
                }
            case .plan(let markdown):
                Text(KoyoKit.markdown(markdown))
                if let outcome = words.line {
                    Text(outcome).foregroundStyle(.secondary)
                }
                if answering {
                    HStack {
                        answer("Implement", .plan(.implement), prominent: true)
                        answer("Dismiss", .plan(.dismiss))
                    }
                }
            case .unknown:
                Text(words.line ?? "").foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 12))
    }

    private func choice(of question: Question) -> Binding<Set<String>> {
        Binding(get: { chosen[question.id] ?? [] }, set: { chosen[question.id] = $0 })
    }

    private var answers: [String: [String]] {
        chosen.mapValues { $0.sorted() }
    }

    @ViewBuilder
    private func answer(_ title: String, _ response: AgentResponse, prominent: Bool = false) -> some View {
        if prominent {
            Button(title) { respond(response) }.buttonStyle(.borderedProminent)
        } else {
            Button(title) { respond(response) }.buttonStyle(.bordered)
        }
    }

    private func respond(_ response: AgentResponse) {
        Task { await session.respond(to: request.id, with: response) }
    }
}

/// One question and its options: chosen by a tap, several at once where it asks for several.
private struct QuestionView: View {
    let question: Question
    let answering: Bool
    @Binding var chosen: Set<String>
    let picked: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(question.header).font(.caption).foregroundStyle(.secondary)
            Text(question.text)
            ForEach(question.options, id: \.label) { option in
                Button {
                    if question.multiSelect {
                        chosen.formSymmetricDifference([option.label])
                    } else {
                        chosen = [option.label]
                        picked()
                    }
                } label: {
                    VStack(alignment: .leading) {
                        Label(option.label, systemImage: chosen.contains(option.label) ? "checkmark.circle.fill" : "circle")
                        if let description = option.description {
                            Text(description).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                .disabled(!answering)
                .accessibilityAddTraits(chosen.contains(option.label) ? .isSelected : [])
            }
        }
    }
}
