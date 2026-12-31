import KoyoPhone
import KoyoWire
import SwiftUI

/// What an agent asks, on a card of its own, ringed while it's the one a person can answer, with
/// the answers: an approval allowed or denied, its command on a dark card, a question's options
/// chosen, a plan, typeset, implemented or dismissed. Once it isn't, what became of it, in the
/// words the core sends. The buttons say what the Mac's say.
struct RequestCard: View {
    let request: AgentRequest
    let asking: Bool
    let words: RowWords
    let session: ChatSession
    @State private var chosen: [String: Set<String>] = [:]
    @State private var questionIndex = 0

    private var answering: Bool { asking && request.status == .pending }

    private var hasAnyAnswer: Bool {
        chosen.values.contains { !$0.isEmpty }
    }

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
                Label(approval.title, systemImage: "hand.raised")
                    .font(.headline)
                Text(approval.label)
                if !approval.detail.isEmpty {
                    Text(approval.detail)
                        .font(.callout.monospaced())
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .codeCard(cornerRadius: 10)
                }
                if let reason = approval.reason {
                    Text(reason).foregroundStyle(.secondary)
                }
                if answering {
                    HStack {
                        answer(Words.allow, .approval(.allow, message: nil), prominent: true)
                        if let session = approval.allowSession {
                            answer(session.label, .approval(.allowSession, message: nil))
                        }
                        answer(Words.deny, .approval(.deny, message: nil))
                    }
                }
            case .question(let questions):
                questionContent(questions)
            case .plan(let markdown):
                MarkdownView(text: markdown).equatable()
                if let outcome = words.line {
                    Text(outcome).foregroundStyle(.secondary)
                }
                if answering {
                    HStack {
                        answer(Words.implement, .plan(.implement), prominent: true)
                        answer(Words.dismiss, .plan(.dismiss))
                    }
                }
            case .unknown:
                Text(words.line ?? "").foregroundStyle(.secondary)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(cornerRadius: 16)
        .overlay {
            if answering {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Color.accentColor.opacity(0.6), lineWidth: 1)
            }
        }
    }

    @ViewBuilder
    private func questionContent(_ questions: [Question]) -> some View {
        let safeIndex = min(questionIndex, max(0, questions.count - 1))
        if answering {
            questionHeader(questions, current: safeIndex)
        }
        if safeIndex < questions.count {
            let current = questions[safeIndex]
            QuestionView(
                question: current,
                answering: answering,
                chosen: choice(of: current)
            ) {
                if questions.count == 1, !current.multiSelect {
                    respond(.question(answers: answers))
                } else if !current.multiSelect, safeIndex + 1 < questions.count {
                    questionIndex = safeIndex + 1
                }
            }
        }
    }

    private func questionHeader(_ questions: [Question], current: Int) -> some View {
        HStack(spacing: 6) {
            if questions.count > 1 {
                Button {
                    questionIndex = max(0, current - 1)
                } label: {
                    Image(systemName: "chevron.left")
                }
                .disabled(current == 0)
                ForEach(questions.indices, id: \.self) { index in
                    let done = !(chosen[questions[index].id] ?? []).isEmpty
                    Button {
                        questionIndex = index
                    } label: {
                        HStack(spacing: 2) {
                            Text("\(index + 1)")
                            if done {
                                Image(systemName: "checkmark")
                                    .font(.caption2)
                            }
                        }
                        .font(.caption.weight(index == current ? .semibold : .regular))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(
                            index == current ? Color.accentColor.opacity(0.22) : Color.clear
                        )
                        .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                }
                Button {
                    questionIndex = min(questions.count - 1, current + 1)
                } label: {
                    Image(systemName: "chevron.right")
                }
                .disabled(current + 1 >= questions.count)
            }
            Spacer(minLength: 4)
            answer("Skip", .question(answers: [:]))
            answer(Words.send, .question(answers: answers), prominent: true)
                .disabled(!hasAnyAnswer)
        }
        .font(.caption)
    }

    private func choice(of question: Question) -> Binding<Set<String>> {
        Binding(get: { chosen[question.id] ?? [] }, set: { chosen[question.id] = $0 })
    }

    private var answers: [String: [String]] {
        chosen.mapValues { $0.sorted() }
    }

    @ViewBuilder
    private func answer(
        _ title: String,
        _ response: AgentResponse,
        prominent: Bool = false
    ) -> some View {
        if prominent {
            Button(title) { respond(response) }.buttonStyle(.glassProminent)
        } else {
            Button(title) { respond(response) }.buttonStyle(.glass)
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
                        Label(
                            option.label,
                            systemImage: chosen.contains(option.label)
                                ? "checkmark.circle.fill" : "circle"
                        )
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
