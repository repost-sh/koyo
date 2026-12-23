@preconcurrency import AVFoundation

/// The phone's microphone, or the headset's, which records while a dictation does and leaves the
/// sound to other apps otherwise. It works off the main thread: taking the microphone waits on the
/// system.
actor Microphone: Ear {
    /// How long a piece of what it hears is asked to be, a dot of the waveform each.
    private static let piece: TimeInterval = 0.08
    /// The quietest it draws, and the loudest, in decibels under the most it can hear.
    private static let quiet: Double = -50
    private static let loud: Double = -12

    private var engine: AVAudioEngine?
    private var sound: AsyncStream<Heard>.Continuation?
    private var levels: AsyncStream<Level>.Continuation?
    private var taken: AsyncStream<Void>.Continuation?
    /// Hears that something else takes the microphone while it's open.
    private var watching: [Task<Void, Never>] = []

    nonisolated var access: AVAudioApplication.recordPermission {
        AVAudioApplication.shared.recordPermission
    }

    func ask() async {
        _ = await AVAudioApplication.requestRecordPermission()
    }

    func listen() throws -> Recording {
        let (sound, toSound) = AsyncStream.makeStream(of: Heard.self)
        let (levels, toLevels) = AsyncStream.makeStream(of: Level.self)
        let (taken, toTaken) = AsyncStream.makeStream(of: Void.self)
        self.sound = toSound
        self.levels = toLevels
        self.taken = toTaken
        do {
            try hear()
        } catch {
            stop()
            throw error
        }
        return Recording(sound: sound, levels: levels, taken: taken)
    }

    /// Lets the microphone go, for what else plays to go on.
    func pause() {
        guard let engine else { return }
        for watch in watching { watch.cancel() }
        watching = []
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
        self.engine = nil
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: .notifyOthersOnDeactivation
        )
    }

    func resume() throws {
        guard engine == nil, sound != nil else { return }
        try hear()
    }

    func stop() {
        pause()
        sound?.finish()
        levels?.finish()
        taken?.finish()
        sound = nil
        levels = nil
        taken = nil
    }

    /// Opens the microphone as it is now, a headset's once one is on.
    private func hear() throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .default, options: .allowBluetoothHFP)
        try session.setAllowHapticsAndSystemSoundsDuringRecording(true)
        try session.setActive(true)
        let engine = AVAudioEngine()
        let format = engine.inputNode.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw DictationFailure.failed }
        engine.inputNode.installTap(
            onBus: 0,
            bufferSize: AVAudioFrameCount(format.sampleRate * Self.piece),
            format: format
        ) { @Sendable [sound, levels] buffer, _ in
            sound?.yield(Heard(buffer: buffer))
            levels?.yield(Self.level(of: buffer))
        }
        engine.prepare()
        try engine.start()
        self.engine = engine
        watching = [
            watch(AVAudioSession.interruptionNotification),
            watch(.AVAudioEngineConfigurationChange),
        ]
    }

    /// Says the microphone is taken each time `name` is posted.
    private func watch(_ name: Notification.Name) -> Task<Void, Never> {
        let posted = NotificationCenter.default.notifications(named: name)
            .map { _ in () }
        return Task { [taken] in
            for await _ in posted { taken?.yield() }
        }
    }

    /// How loud `buffer` is, by the mean power of its first channel.
    private static func level(of buffer: AVAudioPCMBuffer) -> Level {
        let frames = Int(buffer.frameLength)
        let seconds = Double(frames) / buffer.format.sampleRate
        guard frames > 0, let samples = buffer.floatChannelData?[0] else {
            return Level(loudness: 0, seconds: seconds)
        }
        let power = UnsafeBufferPointer(start: samples, count: frames)
            .reduce(into: 0) { $0 += Double($1 * $1) }
        let decibels = 10 * log10(max(power / Double(frames), .leastNormalMagnitude))
        let loudness = ((decibels - quiet) / (loud - quiet)).clamped(to: 0...1)
        return Level(loudness: loudness, seconds: seconds)
    }
}
