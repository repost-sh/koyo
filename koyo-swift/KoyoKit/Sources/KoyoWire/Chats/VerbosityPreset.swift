import Foundation

/// How much of what an agent did along the way a chat shows, by the name of the Mac's
/// verbosity (`koyo_agent_wire::verbosity::Preset`), from least to most, which is what its menu
/// calls it. What it said always shows, whichever this is.
package enum VerbosityPreset: String, Codable, CaseIterable, Hashable, Sendable {
    /// Once a turn's over, its work behind one line, each step a line of its own.
    case quiet = "Quiet"
    /// As Claude Code shows it: diffs, the end of what commands printed, the to-dos.
    case normal = "Normal"
    /// Every step with all it gave back, and all the thinking.
    case verbose = "Verbose"
}
