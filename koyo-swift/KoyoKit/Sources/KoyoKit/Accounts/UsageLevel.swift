import SwiftUI

/// How near its end a window is, which colours its bar and the accounts' ring, as the Mac's are
/// (`accounts/panel.rs`): calm well under its line, amber nearing it, red at it, muted while
/// unknown.
enum UsageLevel: Int, Comparable {
    case unknown, calm, near, over

    static func < (lhs: Self, rhs: Self) -> Bool {
        lhs.rawValue < rhs.rawValue
    }

    /// How far under its line a window turns amber, in percent.
    private static let nearing: Double = 15
    /// The percent a window is read against, but for the ring of Google's (`AccountsButton`).
    static let line: Double = 90

    /// The level of a window `used` percent, read against `line`.
    init(_ used: Double?, of line: Double = Self.line) {
        switch used {
        case nil: self = .unknown
        case let used? where used >= line: self = .over
        case let used? where used >= line - Self.nearing: self = .near
        case .some: self = .calm
        }
    }

    /// Its colour in `palette`, `calm` well under the line.
    func color(in palette: Palette, calm: Color) -> Color {
        switch self {
        case .unknown: palette.muted
        case .calm: calm
        case .near: palette.working
        case .over: palette.failed
        }
    }
}
