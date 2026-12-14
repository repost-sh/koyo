import os

/// Where the phone's logs and signposts go in the unified log and Instruments, and what its
/// queues are named under: one subsystem, with a category for each part.
enum Diagnostics {
    static let subsystem = "codes.koyo.phone"

    /// The log of `category`, under the phone's subsystem.
    static func logger(_ category: String) -> Logger {
        Logger(subsystem: subsystem, category: category)
    }
}
