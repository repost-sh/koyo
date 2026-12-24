import KoyoWire
import SwiftUI

/// The pictures an answer shows, which its chat draws under its words: what the answer writes them
/// as isn't said too.
struct ShownPictures: Hashable {
    private let written: [String: Attachment]

    init(_ pictures: [Attachment] = []) {
        let named = pictures.flatMap { picture in
            (picture.sources ?? []).map { (Self.plain($0), picture) }
        }
        written = Dictionary(named) { first, _ in first }
    }

    var isEmpty: Bool { written.isEmpty }

    /// The one that `url`, an image's or a link's target, is, whichever of its letters is
    /// percent-encoded.
    func picture(at url: URL) -> Attachment? { written[Self.plain(url.absoluteString)] }

    /// Whether `url` is one of them.
    func has(_ url: URL?) -> Bool { url.flatMap(picture(at:)) != nil }

    private static func plain(_ written: String) -> String {
        written.removingPercentEncoding ?? written
    }
}

extension EnvironmentValues {
    @Entry var shownPictures = ShownPictures()
}

extension AttributedString {
    /// These words without the images `shown` has; nil when that leaves none, or only links to them.
    fileprivate func without(_ shown: ShownPictures) -> AttributedString? {
        var words = self
        for run in runs.reversed() where shown.has(run.imageURL) {
            words.removeSubrange(run.range)
        }
        let says = words.runs.contains { run in
            !shown.has(run.link)
                && !words.characters[run.range].allSatisfy { $0.isWhitespace || $0.isPunctuation }
        }
        return says ? words : nil
    }
}

extension [MarkdownBlock] {
    /// These blocks without what only stands for the pictures `shown` has: an image of one
    /// anywhere, and a line of nothing but images of them and links to them.
    func without(_ shown: ShownPictures) -> [MarkdownBlock] {
        guard !shown.isEmpty else { return self }
        return compactMap { block in
            switch block {
            case .paragraph(let words):
                words.without(shown).map { .paragraph($0) }
            case .heading(let level, let words):
                words.without(shown).map { .heading(level: level, $0) }
            case .item(let mark, let depth, let starts, let words):
                words.without(shown).map { .item(mark, depth: depth, starts: starts, $0) }
            case .quote(let quoted):
                quoted.without(shown).isEmpty ? nil : .quote(quoted.without(shown))
            case .code, .table, .rule:
                block
            }
        }
    }
}
