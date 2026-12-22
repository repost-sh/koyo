import AudioToolbox
import Foundation

/// The tick heard as a value turns a step under the finger, as a system picker's rows tick by. It's
/// a sound of the interface, so the ring switch and the system's own setting silence it.
@MainActor
enum TickSound {
    /// The sound, one for the app, read from its file the first time it's needed.
    private static let sound: SystemSoundID? = {
        var made: SystemSoundID = 0
        guard let file = Bundle.module.url(forResource: "tick", withExtension: "caf"),
            AudioServicesCreateSystemSoundID(file as CFURL, &made) == kAudioServicesNoError
        else { return nil }
        return made
    }()

    /// Has the sound ready, so the first tick is heard as it's felt.
    static func prepare() {
        _ = sound
    }

    static func play() {
        if let sound { AudioServicesPlaySystemSound(sound) }
    }
}
