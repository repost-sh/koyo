import CoreGraphics
import Foundation
import SwiftUI
import Testing

@testable import KoyoKit

/// The Liquid Glass composer's activity ring track and fade: continuous rounded-rectangle path
/// wrapping, starting at the bottom-right send-button corner, and smoothstep fade timing.
struct ComposerActivityTests {
    @Test func trackLocatesBottomRightSendCornerAndWrapsFractions() {
        let rect = CGRect(x: 0, y: 0, width: 378, height: 100)
        let track = ComposerTrack(rect: rect, cornerRadius: 28, inset: 0.75)
        #expect(track.perimeter > 800 && track.perimeter < 960)
        let corner = track.path.trimmedPath(from: 0, to: track.sendButtonFraction).currentPoint
        #expect(corner != nil)
        if let corner {
            #expect(corner.x > rect.midX && corner.y > rect.midY)
        }
        #expect(abs(ComposerTrack.wrap(-0.25) - 0.75) < 1e-6)
        #expect(abs(ComposerTrack.wrap(1.25) - 0.25) < 1e-6)
    }

    @Test func fadeComesAndGoesOverConfiguredDurations() {
        let start = Date(timeIntervalSinceReferenceDate: 1_000)
        var fade = ComposerFade(coming: 0.7, going: 1.1)
        #expect(!fade.changing(at: start))
        let turnedOn = fade.set(true, at: start)
        #expect(turnedOn)
        #expect(abs(fade.level(at: start.addingTimeInterval(0.35)) - 0.5) < 0.01)
        #expect(!fade.changing(at: start.addingTimeInterval(0.7)))
        let turnedOff = fade.set(false, at: start.addingTimeInterval(1.0))
        #expect(turnedOff)
        #expect(fade.changing(at: start.addingTimeInterval(2.0)))
        #expect(!fade.changing(at: start.addingTimeInterval(2.1)))
        #expect(abs(fade.level(at: start.addingTimeInterval(2.1))) < 1e-6)
    }
}
