import KoyoPhone
import KoyoWire
import SwiftUI

/// What there is to say of the connection to the hosts a screen is of.
enum Connection: Equatable {
    /// The phone calls them again, and may reach them.
    case calling([Device])
    case unreached(Unreached)
}

extension Phone {
    /// What there is to say of `hosts`: that they're out of reach, else that those it's calling again
    /// are, if it is.
    func connection(to hosts: [Device], calling: [Device]?) -> Connection? {
        if let unreached = unreached(hosts) { return .unreached(unreached) }
        return calling.map(Connection.calling)
    }
}

/// One capsule of glass wherever this phone says how it's connected, as iOS says the ringer is off
/// or earphones came near: a mark, what it is, and under it what follows from it. While hosts are
/// called again it's a spinner and "Reconnecting", their names said aloud, as Mail's bar says it's
/// updating; out of reach, it's an amber mark and why (`Unreached`). A chat and a terminal say it
/// of their own host, floating under their header over what they show, which stays where it is; the
/// home says once, for the whole list, that hosts are called again, in or over the middle of its
/// bar (`HomeBar`), and that none can be reached, at the top (`HomeList`), and the rows of a host
/// out of reach say whose they are, their badges dimmed (`HostBadge`). A host reached again within
/// `patience` was never worth saying, so that it's called comes only after that.
struct ConnectionPill: View {
    /// What it says; nil while there's nothing to.
    let connection: Connection?
    /// The ground of what's written under it; nil where it has room of its own.
    var ground: Color?
    /// How long a host is called again before it's said.
    private static let patience = 0.4

    var body: some View {
        ZStack {
            switch connection {
            case .calling(let hosts):
                Standing(words: Words.reconnecting, working: true)
                    .font(.subheadline.weight(.semibold))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .said(Words.reconnecting(to: hosts), as: "reconnecting", over: ground)
            case .unreached(let unreached):
                let words = Words.unreached(unreached)
                OutOfReach(why: words.why, follows: words.follows)
                    .said(
                        "\(words.why). \(words.follows)",
                        as: "unreached",
                        over: ground
                    )
            case nil:
                EmptyView()
            }
        }
        .animation(isCalling ? .snappy.delay(Self.patience) : .snappy, value: connection)
    }

    private var isCalling: Bool {
        if case .calling = connection { true } else { false }
    }
}

/// Why hosts are out of reach, beside its mark, and what follows from it under that.
private struct OutOfReach: View {
    let why: String
    let follows: String

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.title3.weight(.medium))
                .foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 1) {
                Text(why)
                    .font(.subheadline.weight(.semibold))
                Text(follows)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 20)
        .padding(.vertical, 8)
    }
}

extension View {
    /// On a capsule of glass over `ground`, read aloud as `words`, coming and going in place.
    fileprivate func said(_ words: String, as identifier: String, over ground: Color?) -> some View
    {
        glassCapsule(over: ground)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(words)
            .accessibilityIdentifier(identifier)
            .transition(.scale(scale: 0.8).combined(with: .opacity))
    }
}
