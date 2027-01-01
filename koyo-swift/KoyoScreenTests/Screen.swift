import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone

/// A screen of the phone's, drawn in a window of the app's own at the iPhone's size, with its
/// safe areas, in Koyo's own theme, light and then dark, once it has settled: once two drawings in a row are the same
/// as a check counts them, so a spinner turning in it doesn't keep it from settling; its times as
/// Britain writes them, whatever the Mac it runs on does.
/// Each drawing is checked against the picture kept of it in koyo-swift/Screens, named for the
/// screen and the appearance: no more than a few of its pixels may differ, else the test fails
/// and keeps what it drew in KOYO_SHOTS. With KOYO_RECORD set, what it drew is kept as the
/// picture instead. Every drawing is kept in KOYO_SHOTS too, for a person to look over.
@MainActor
enum Screen {
    /// How much of a drawing may differ from its picture: about as many pixels as a line of text
    /// drawn a little differently.
    private static let allowed = 0.002
    /// How far apart two colours of a pixel may be, in any channel, and still be the same.
    private static let near = 24
    /// How many refreshes a screen may take to settle.
    private static let patience = 120

    /// Draws `screen`, called `name`, light and dark, and checks each drawing.
    static func check(_ name: String, _ screen: some View) async throws {
        let themed = AnyView(
            screen.themed(try PhoneCore.ownTheme())
                .environment(\.locale, Locale(identifier: "en_GB"))
        )
        for look in [UIUserInterfaceStyle.light, .dark] {
            let drawn = try await settled(themed, look: look)
            try compare(drawn, named: "\(name)-\(look == .dark ? "dark" : "light")")
        }
    }

    /// Mounts `screen` in an overlay `UIWindow`, runs `perform`, and dismisses any open soft
    /// keyboard before tearing down the window so tests never leak keyboard state into each other.
    static func host<Result>(
        _ screen: some View,
        look: UIUserInterfaceStyle = .unspecified,
        perform: @MainActor (UIWindow) async throws -> Result
    ) async throws -> Result {
        try await hostWindow(screen, look: look) { window, _ in
            try await perform(window)
        }
    }

    /// Returns the first descendant of `view` matching `type` and `match` in pre-order DFS.
    static func firstDescendant<T: UIView>(
        of type: T.Type,
        in view: UIView,
        where match: (T) -> Bool = { _ in true }
    ) -> T? {
        if let matched = view as? T, match(matched) { return matched }
        for child in view.subviews {
            if let found = firstDescendant(of: type, in: child, where: match) { return found }
        }
        return nil
    }

    /// Returns every descendant of `view` matching `type` and `match` in pre-order DFS.
    static func descendants<T: UIView>(
        of type: T.Type,
        in view: UIView,
        where match: (T) -> Bool = { _ in true }
    ) -> [T] {
        var found: [T] = []
        if let matched = view as? T, match(matched) { found.append(matched) }
        for child in view.subviews {
            found.append(contentsOf: descendants(of: type, in: child, where: match))
        }
        return found
    }

    /// Polls `condition` every `poll` until it returns `true` or `timeout` elapses, which only a
    /// screen that never gets there takes: GitHub's Mac needs seconds for a pager to slide.
    static func waitUntil(
        timeout: Duration = .seconds(20),
        poll: Duration = .milliseconds(16),
        _ condition: @MainActor () -> Bool
    ) async throws -> Bool {
        let deadline = ContinuousClock.now + timeout
        while !condition() {
            guard ContinuousClock.now < deadline else { return false }
            try await Task.sleep(for: poll)
        }
        return true
    }

    /// Does `act`, which raises the keyboard, and waits until it's up, as a person does before they
    /// go on: SwiftUI tells the app which field has the keyboard only after the field took it.
    static func raisingKeyboard(_ act: @MainActor () -> Void) async throws -> Bool {
        let keyboard = KeyboardState()
        defer { keyboard.stop() }
        act()
        return try await waitUntil { keyboard.shown }
    }

    /// `screen` drawn in `look` once it has settled, waiting for any keyboard that rises on mount
    /// to finish showing and dismissing it cleanly before the next window opens.
    private static func settled(
        _ screen: AnyView,
        look: UIUserInterfaceStyle
    ) async throws
        -> UIImage
    {
        try await hostWindow(screen, look: look) { window, keyboard in
            try await waitForSettled(in: window, keyboard: keyboard)
        }
    }

    private static func hostWindow<Result>(
        _ screen: some View,
        look: UIUserInterfaceStyle,
        perform: @MainActor (UIWindow, KeyboardState) async throws -> Result
    ) async throws -> Result {
        let scene = try #require(
            UIApplication.shared.connectedScenes.first { $0 is UIWindowScene } as? UIWindowScene,
            "the app has no window scene to draw in"
        )
        let keyboard = KeyboardState()
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .normal + 1
        window.overrideUserInterfaceStyle = look
        window.makeKeyAndVisible()
        window.rootViewController = UIHostingController(rootView: screen)
        defer {
            window.isHidden = true
            keyboard.stop()
        }
        do {
            let result = try await perform(window, keyboard)
            try await dismissKeyboard(in: window, keyboard: keyboard)
            return result
        } catch {
            try? await dismissKeyboard(in: window, keyboard: keyboard)
            throw error
        }
    }

    /// Polls `window` until any keyboard transition finishes and two consecutive frames match.
    private static func waitForSettled(
        in window: UIWindow,
        keyboard: KeyboardState
    ) async throws
        -> UIImage
    {
        var last = drawing(of: window)
        for _ in 0..<patience {
            try await Task.sleep(for: .milliseconds(16))
            let now = drawing(of: window)
            let awaitingKeyboard =
                keyboard.animating || (hasFirstResponder(in: window) && !keyboard.shown)
            if !awaitingKeyboard, difference(between: last, and: now) <= allowed { return now }
            last = now
        }
        Issue.record("the screen didn't settle in \(patience) refreshes")
        return last
    }

    /// Resigns any first responder in `window` and waits for the software keyboard to finish
    /// hiding so the next appearance or test starts with a clean keyboard state.
    private static func dismissKeyboard(
        in window: UIWindow,
        keyboard: KeyboardState
    ) async throws {
        guard keyboard.shown || keyboard.animating || hasFirstResponder(in: window) else { return }
        window.endEditing(true)
        for _ in 0..<patience {
            guard keyboard.shown || keyboard.animating else { return }
            try await Task.sleep(for: .milliseconds(16))
        }
    }

    /// Whether `view` or any of its descendants currently holds first responder status.
    private static func hasFirstResponder(in view: UIView) -> Bool {
        firstDescendant(of: UIView.self, in: view) { $0.isFirstResponder } != nil
    }

    /// Tracks system keyboard presentation and dismissal notifications for the duration of a
    /// screen capture.
    @MainActor
    private final class KeyboardState {
        var shown = false
        var animating = false
        private var tokens: [any NSObjectProtocol] = []

        init() {
            let center = NotificationCenter.default
            tokens = [
                center.addObserver(
                    forName: UIResponder.keyboardWillShowNotification,
                    object: nil,
                    queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated { self?.animating = true }
                },
                center.addObserver(
                    forName: UIResponder.keyboardDidShowNotification,
                    object: nil,
                    queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated {
                        self?.animating = false
                        self?.shown = true
                    }
                },
                center.addObserver(
                    forName: UIResponder.keyboardWillHideNotification,
                    object: nil,
                    queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated { self?.animating = true }
                },
                center.addObserver(
                    forName: UIResponder.keyboardDidHideNotification,
                    object: nil,
                    queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated {
                        self?.animating = false
                        self?.shown = false
                    }
                },
            ]
        }

        func stop() {
            for token in tokens {
                NotificationCenter.default.removeObserver(token)
            }
            tokens = []
        }
    }

    /// What `window` shows now, a point to a pixel.
    static func drawing(of window: UIWindow) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: window.bounds.size, format: format).image { _ in
            _ = window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
    }

    /// Checks `drawn` against the picture `name`, or keeps it as that picture.
    private static func compare(_ drawn: UIImage, named name: String) throws {
        let data = try #require(drawn.pngData())
        let file = "\(name).png"
        let shots = try folder("KOYO_SHOTS")
        try FileManager.default.createDirectory(at: shots, withIntermediateDirectories: true)
        try data.write(to: shots.appending(path: file))
        let kept = pictures.appending(path: file)
        if ProcessInfo.processInfo.environment["KOYO_RECORD"] != nil {
            try data.write(to: kept)
            return
        }
        guard let picture = UIImage(contentsOfFile: kept.path()) else {
            Issue.record("\(file) has no picture kept: run script/phone record")
            return
        }
        let differs = difference(between: drawn, and: picture)
        #expect(
            differs <= allowed,
            "\(file) differs from its picture in \(differs * 100)% of its pixels: see \(shots.path())"
        )
    }

    /// The share of pixels `one` and `other` differ in; all of them when their sizes do.
    private static func difference(between one: UIImage, and other: UIImage) -> Double {
        guard let left = pixels(of: one), let right = pixels(of: other),
            left.count == right.count
        else { return 1 }
        var differing = 0
        for at in stride(from: 0, to: left.count, by: 4) {
            let apart = (0..<3).map { abs(Int(left[at + $0]) - Int(right[at + $0])) }.max() ?? 0
            if apart > near { differing += 1 }
        }
        return Double(differing) / Double(left.count / 4)
    }

    /// The RGBA bytes of `image`, a pixel to a point.
    static func pixels(of image: UIImage) -> [UInt8]? {
        guard let cgImage = image.cgImage else { return nil }
        let width = cgImage.width
        let height = cgImage.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn = bytes.withUnsafeMutableBytes { buffer in
            CGContext(
                data: buffer.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
            .map { context in
                context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
                return true
            }
        }
        return drawn == true ? bytes : nil
    }

    /// Where the pictures are kept: koyo-swift/Screens.
    private static let pictures = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "Screens", directoryHint: .isDirectory)

    /// The folder the environment's `name` names.
    private static func folder(_ name: String) throws -> URL {
        let path = try #require(
            ProcessInfo.processInfo.environment[name],
            "\(name) names no folder: script/phone test names it"
        )
        return URL(filePath: path, directoryHint: .isDirectory)
    }
}
