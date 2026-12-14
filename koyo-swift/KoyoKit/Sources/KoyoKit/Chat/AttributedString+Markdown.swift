import Foundation

extension AttributedString {
    /// `text`, markdown read inline, as a line of the chat shows it; as it is where it doesn't
    /// read as markdown.
    init(inlineMarkdown text: String) {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace
        )
        self = (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }
}
