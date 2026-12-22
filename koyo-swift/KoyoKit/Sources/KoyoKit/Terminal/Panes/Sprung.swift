import SwiftUI

/// A number a spring draws to its target, a step at a time, whatever changes its target on the way.
struct Sprung {
    let spring: Spring
    private(set) var value: CGFloat = 0
    private(set) var velocity: CGFloat = 0
    var target: CGFloat = 0

    /// Whether it's at its target, too close and too slow to see.
    var rests: Bool { abs(value - target) < 0.002 && abs(velocity) < 0.02 }

    mutating func step(_ time: TimeInterval) {
        spring.update(value: &value, velocity: &velocity, target: target, deltaTime: time)
        if rests { jump(to: target) }
    }

    /// At `value` at once, going nowhere.
    mutating func jump(to value: CGFloat) {
        self.value = value
        target = value
        velocity = 0
    }
}
