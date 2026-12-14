import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoWire

/// What the composer's chips offer, show and change, as the Mac's footer reads them: a chat's
/// model, by its id or what it runs, or its agent's, or the first; only its model's efforts; a
/// model chosen keeping only what it can do, and the chat told only what changed; its mode, else
/// its agent's, else Ask, and no Auto on a model that can't run in it; and a chat's markdown read
/// into blocks.
struct ChatSettingsTests {
    private let fable = ChatModel(
        id: "fable",
        name: "Fable 5.2",
        label: "Fable 5.2 (1M)",
        runs: "fable-5-2",
        efforts: [.low, .high, .max],
        fast: true,
        auto: true
    )
    private let quick = ChatModel(
        id: "quick",
        name: "Quick",
        label: "Quick",
        runs: nil,
        efforts: [],
        fast: false,
        auto: false
    )

    @Test func aChatsModelIsItsOwnElseItsAgentsElseTheFirst() {
        let catalog = ChatCatalog(models: [fable, quick], defaultMode: nil, defaultModel: "quick")
        #expect(catalog.model("fable") == fable)
        #expect(catalog.model("fable-5-2[1m]") == fable)
        #expect(catalog.model(nil) == quick)
        #expect(
            ChatCatalog(models: [fable, quick], defaultMode: nil, defaultModel: nil).model(nil)
                == fable
        )
        #expect(catalog.model("gone") == nil)
        #expect(catalog.modelID("gone") == "gone")
        #expect(fable.shortName == "Fable 5.2")
        let named = ChatModel(
            id: "default",
            name: "Default",
            label: fable.label,
            runs: fable.id,
            efforts: fable.efforts,
            fast: true,
            auto: true
        )
        #expect(named.rowName == "Default · Fable 5.2")
        #expect(fable.rowName == fable.name)
    }

    @Test func aModelChosenKeepsOnlyWhatItCanDoAndTheChatHearsOnlyWhatChanged() {
        let catalog = ChatCatalog(models: [fable, quick], defaultMode: .auto, defaultModel: nil)
        let before = ChatSettings(model: "fable", effort: .medium, fast: true)
        #expect(before.effortShown(in: catalog) == .low)
        #expect(before.on(fable, in: catalog).effort == .low)

        let after = before.on(quick, in: catalog)
        #expect(after == ChatSettings(model: "quick", effort: nil, fast: false, permission: .ask))
        var change = ThreadChange(thread: "thread-1")
        change.model = .some("quick")
        change.effort = .some(nil)
        change.fast = false
        change.permission = .some(.ask)
        #expect(before.changes(to: after, of: "thread-1") == change)
        #expect(after.changes(to: after, of: "thread-1") == ThreadChange(thread: "thread-1"))
    }

    @Test func theEffortsOfferedAreTheModelsOwn() {
        let catalog = ChatCatalog(models: [fable, quick], defaultMode: nil, defaultModel: nil)
        #expect(ChatSettings(model: "fable").efforts(in: catalog) == [.low, .high, .max])
        #expect(ChatSettings(model: "quick").efforts(in: catalog).isEmpty)
    }

    @Test func theModeIsTheChatsElseTheAgentsElseAskAndAutoOnlyWhereTheModelRunsIt() {
        let catalog = ChatCatalog(
            models: [fable, quick],
            defaultMode: .acceptEdits,
            defaultModel: nil
        )
        #expect(ChatSettings(permission: .fullAccess).mode(in: catalog) == .fullAccess)
        #expect(ChatSettings().mode(in: catalog) == .acceptEdits)
        #expect(
            ChatSettings().mode(
                in: ChatCatalog(models: [fable], defaultMode: nil, defaultModel: nil)
            ) == .ask
        )
        #expect(
            ChatSettings().mode(in: ChatCatalog(models: [], defaultMode: nil, defaultModel: nil))
                == nil
        )
        #expect(
            ChatSettings(model: "quick").modes(in: catalog) == [.ask, .acceptEdits, .fullAccess]
        )
        #expect(ChatSettings(model: "fable").modes(in: catalog) == PermissionMode.allCases)
    }

    @Test func markdownReadsIntoHeadingsItemsCodeAndParagraphs() {
        let blocks = MarkdownBlock.blocks(
            of:
                "# Title\n\nSome `code` here.\n\n- one\n- two\n\n1. first\n\n```swift\nlet x = 1\n```\n"
        )
        #expect(blocks.count == 6)
        guard blocks.count == 6 else { return }
        if case .heading(1, let words) = blocks[0] {
            #expect(String(words.characters) == "Title")
        } else {
            Issue.record("not a heading: \(blocks[0])")
        }
        if case .paragraph(let words) = blocks[1] {
            #expect(String(words.characters) == "Some code here.")
        } else {
            Issue.record("not a paragraph: \(blocks[1])")
        }
        if case .item(nil, 1, let words) = blocks[2] {
            #expect(String(words.characters) == "one")
        } else {
            Issue.record("not an item: \(blocks[2])")
        }
        if case .item(let ordinal, _, _) = blocks[4] {
            #expect(ordinal == 1)
        } else {
            Issue.record("not an ordered item: \(blocks[4])")
        }
        #expect(blocks[5] == .code(language: "swift", "let x = 1"))
    }
}
