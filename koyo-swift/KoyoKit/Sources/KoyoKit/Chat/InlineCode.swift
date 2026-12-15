import SwiftUI

/// A piece of code inline in an agent's markdown, which its words' text marks for its box
/// (`MarkdownWords`, `MarkdownRenderer`): whether it `ends` the code, its last letter, whose room
/// after it is the box's room on both sides.
struct InlineCode: TextAttribute {
    let ends: Bool
}

/// Words of an answer that show `at` a time on the display's clock (`AnswerReveal`), clear until
/// then and fading in from then (`MarkdownRenderer`).
struct FadeIn: TextAttribute {
    let at: CFTimeInterval
}
