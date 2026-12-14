import KoyoWire
import os

/// What the terminal's drawing tells Instruments and the unified log (`codes.koyo.phone`,
/// `render`): a screen arriving from the core, each draw on the main thread, the GPU's time on
/// it, and the screen drawn for the display's next refresh, each with the terminal and the
/// frame's sequence, so the time from output arriving to it showing is read off them.
package enum TerminalSignposts {
    private static let poster = OSSignposter(subsystem: Diagnostics.subsystem, category: "render")

    /// A screen read from the core: its terminal, its sequence, its bytes, the rows it carried.
    static func arrived(_ frame: TerminalFrame, bytes: Int) {
        poster.emitEvent(
            "arrived",
            "\(frame.terminal, privacy: .public) \(frame.sequence, privacy: .public) \(bytes, privacy: .public) \(frame.changed.count, privacy: .public)"
        )
    }

    package static func drawing() -> OSSignpostIntervalState {
        poster.beginInterval("draw")
    }

    package static func drawn(_ state: OSSignpostIntervalState) {
        poster.endInterval("draw", state)
    }

    /// The frame of `terminal` numbered `sequence` is drawn, for the display's next refresh.
    package static func shown(_ terminal: String, _ sequence: UInt64) {
        poster.emitEvent("shown", "\(terminal, privacy: .public) \(sequence, privacy: .public)")
    }

    /// The GPU drew the frame of `terminal` numbered `sequence` in `milliseconds`.
    package static func gpu(_ terminal: String, _ sequence: UInt64, _ milliseconds: Double) {
        poster.emitEvent(
            "gpu",
            "\(terminal, privacy: .public) \(sequence, privacy: .public) \(milliseconds, privacy: .public)"
        )
    }
}
