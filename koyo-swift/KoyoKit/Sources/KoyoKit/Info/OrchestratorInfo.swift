import KoyoPhone
import KoyoWire
import SwiftUI

/// Live Orchestrator planner/executor status and execution plan preview for a chat's info page.
struct OrchestratorInfo: View {
    @Environment(\.palette) private var palette
    let orchestrator: Orchestrator
    let planArtifact: Artifact?
    let session: ChatSession
    @State private var selectedPlan: Artifact?

    private var working: Bool { session.atWork }

    var body: some View {
        Section("Orchestrator") {
            HStack(spacing: Metrics.Info.markGap) {
                Image(systemName: "point.3.connected.trianglepath.dotted")
                    .foregroundStyle(statusColor)
                    .frame(width: Metrics.Info.mark)
                VStack(alignment: .leading, spacing: 2) {
                    Text(statusTitle)
                        .foregroundStyle(palette.text)
                    if let detail = statusDetail, !detail.isEmpty {
                        Text(detail)
                            .font(.footnote)
                            .foregroundStyle(palette.muted)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if working {
                    Spinner(pace: .agent)
                }
            }
            .listRowBackground(palette.card)
            if let planArtifact {
                Button {
                    selectedPlan = planArtifact
                } label: {
                    HStack(spacing: Metrics.Info.markGap) {
                        Image(systemName: "doc.text.fill")
                            .foregroundStyle(palette.muted)
                            .frame(width: Metrics.Info.mark)
                        Text("Execution Plan")
                            .foregroundStyle(palette.text)
                        Spacer()
                        Text(handoffLabel)
                            .font(.footnote)
                            .foregroundStyle(palette.muted)
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(palette.muted)
                    }
                }
                .buttonStyle(.plain)
                .listRowBackground(palette.card)
            }
        }
        .sheet(item: $selectedPlan) { artifact in
            ArtifactSheet(artifact: artifact, session: session)
        }
    }

    private var statusTitle: String {
        guard working else { return "Orchestrator" }
        switch orchestrator.phase {
        case .planning: return "Planning"
        case .executing: return "Executing"
        }
    }

    private var statusColor: Color {
        guard working else { return palette.muted }
        switch orchestrator.phase {
        case .planning: return palette.waiting
        case .executing: return palette.working
        }
    }

    private var statusDetail: String? {
        if working, let active = orchestrator.activeModel, !active.isEmpty {
            return active
        }
        switch (orchestrator.plannerModel, orchestrator.executorModel) {
        case (let planner?, let executor?):
            return "\(planner) → \(executor)"
        case (let planner?, nil):
            return planner
        case (nil, let executor?):
            return executor
        case (nil, nil):
            return nil
        }
    }

    private var handoffLabel: String {
        orchestrator.handoffs == 1 ? "1 handoff" : "\(orchestrator.handoffs) handoffs"
    }
}
