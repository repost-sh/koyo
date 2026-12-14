import Testing

@testable import KoyoKit

/// The key bar's middle keys as Settings keeps them: every key at first, in the bar's order;
/// moved, put away and brought back, and read back as stored, a name it doesn't know passed over.
struct KeyBarKeysTests {
    @Test func everyKeyShowsAtFirstAndWhatsStoredReadsBack() {
        #expect(KeyBarKeys(stored: KeyBarKeys.all.stored) == KeyBarKeys.all)
        #expect(KeyBarKeys.all.hidden.isEmpty)
        #expect(KeyBarKeys(stored: "tab,esc,gone,tab").shown == [.tab, .esc])
        #expect(KeyBarKeys(stored: "").shown.isEmpty)
    }

    @Test func keysMoveArePutAwayAndComeBackAtTheEnd() {
        var keys = KeyBarKeys(stored: "esc,ctrl,alt")
        keys.move(from: [2], to: 0)
        #expect(keys.shown == [.alt, .esc, .ctrl])
        keys.hide(.esc)
        #expect(keys.shown == [.alt, .ctrl])
        #expect(keys.hidden.first == .esc)
        keys.show(.esc)
        keys.show(.esc)
        #expect(keys.stored == "alt,ctrl,esc")
    }
}
