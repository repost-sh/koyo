import UIKit
import XCTest

/// The phone as a person uses it, against a real host `script/phone test` runs on this Mac's
/// loopback (`phone_host serve`), whose control line it names as KOYO_HOST: first launch, typed
/// in the join screen a code that reaches nothing, what isn't a code and a code the host
/// refuses, joining with a code of the host's typed as a person types it, another
/// device joining and said once, the home following chats and terminals made and closed
/// elsewhere under their host and worktree, chats made from the host's menu, answered, kept and
/// closed here and elsewhere, a chat read as its agent thinks, works and answers in markdown, at
/// two verbosities, and pinched into the overview and back, terminals made, dragged back through
/// their output and pinched to the overview, typed into from the keyboard and the key bar across
/// a lost connection and the app put away, found in the switcher, and closed here and elsewhere,
/// a terminal the Mac shows in a tab worked as that tab's panes, split, swiped, closed and
/// brought back, the tab moved and closed, a worktree made from the host's menu with a chat opened in it, its page beside main's in the
/// overview, main's taller than the screen, scrolled and swiped across from every kind of card,
/// a chat's card showing what's said in it elsewhere as it's said, then deleted from the home,
/// the host's gateway stopped and started again, its header saying so, Your devices in Settings,
/// and this phone removed by the host and by itself, each bringing back the join screen; then the
/// host set up again under a new key, said so on its header, and joined again from Your devices
/// with its new code typed,
/// its new pool alone listed and none of its devices said to join; and this phone removed with
/// its host stopped, which still brings back the join screen while the host keeps listing it.
/// Each screen is kept in KOYO_SHOTS; the script runs this once light and once dark, KOYO_LOOK.
@MainActor
final class JourneyTests: XCTestCase {
    var app = XCUIApplication()
    /// How long a step waits for what it waits on: a host on loopback answers in well under it.
    let wait: TimeInterval = 30
    /// How long the host may take to be reached again once its gateway is back: a phone calls a
    /// host it couldn't reach after twice as long each time, up to twelve heartbeats of five
    /// seconds.
    let reconnect: TimeInterval = 75
    /// Where the repository's name stands on the home's list at its top, where the overview's
    /// stands too.
    var listedTitle = CGRect.zero

    override func setUp() async throws {
        continueAfterFailure = false
    }

    func testAPhoneJoinsWorksAHostAndIsRemovedFromThePool() throws {
        let look = try given("KOYO_LOOK")
        let code = try ask("code")
        let refused =
            String(code.dropLast(9)) + (code.hasSuffix("0000 0000") ? "1111 1111" : "0000 0000")
        try joins(code: code, refused: refused)
        try another(joining: "iPad \(look)")

        try follows()
        try chats(look)
        try readsAChat(look)
        try terminals(look)
        try panes(look)
        try worktrees(look)
        try appSwitcher()

        try reconnects()
        try devices()
        try setUpAgain(look)
        try leaves()
    }
}
