import XCTest

/// What a person must always be able to do on the phone, end to end, against a real host
/// `script/phone test` runs on this Mac's loopback (`phone_host serve`), whose control line it
/// names as KOYO_HOST: join it by typing its code, from the first launch; open a chat and send it
/// a message, which its agent answers, and another while the agent works, which waits its turn;
/// open a terminal and type a command, which its shell runs;
/// make a worktree, in which a chat opens, then delete it; and switch the account the Mac's chats
/// run as. How each screen looks is the screen
/// tests' (KoyoScreenTests), and what the phone makes of what its core says is KoyoKit's unit
/// tests'. Each step waits only for what it waits on.
@MainActor
final class JourneyTests: XCTestCase {
    let app = XCUIApplication()
    /// How long a step waits for what it waits on, which only one that never comes takes: a host on
    /// loopback answers in well under it, and iOS's photo picker, opened first on a new Simulator, has
    /// loaded for over half a minute on GitHub's Mac.
    let wait: TimeInterval = 120

    override func setUp() async throws {
        continueAfterFailure = false
    }

    func testAPersonJoinsChatsTypesAndMakesAWorktree() throws {
        try joins(code: try ask("code"))
        try chats()
        try types()
        try makesAWorktree()
        try switchesAccounts()
    }
}
