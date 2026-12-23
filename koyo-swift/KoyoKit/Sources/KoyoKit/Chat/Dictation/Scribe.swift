@preconcurrency import AVFoundation
import Speech

/// Apple's dictation, the one the keyboard's own mic has, run on the phone: nothing of what's said
/// leaves it. It writes in the first of the phone's languages it knows, with the punctuation what's
/// said calls for, as it hears it, so the words are there soon after the last one is. The analyzer
/// never comes to the end of a recording with no sound in it, so that's ended for it.
struct Scribe: Writer {
    func text(
        of sound: AsyncStream<Heard>,
        fetching: @escaping @Sendable (Bool) async -> Void
    ) async throws -> String {
        guard let locale = await Self.locale() else { throw DictationFailure.noLanguage }
        let dictation = DictationTranscriber(locale: locale, preset: .longDictation)
        if let language = try await AssetInventory.assetInstallationRequest(supporting: [dictation])
        {
            await fetching(true)
            do {
                try await language.downloadAndInstall()
            } catch {
                throw DictationFailure.noDownload
            }
            await fetching(false)
        }
        guard
            let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [dictation])
        else { throw DictationFailure.failed }
        let analyzer = SpeechAnalyzer(modules: [dictation])
        let (input, feed) = AsyncStream.makeStream(of: AnalyzerInput.self)
        async let said = Self.words(from: dictation)
        try await analyzer.start(inputSequence: input)
        do {
            guard try await hand(sound, to: feed, as: format), !Task.isCancelled else {
                await analyzer.cancelAndFinishNow()
                return ""
            }
        } catch {
            await analyzer.cancelAndFinishNow()
            throw error
        }
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        return try await said
    }

    /// Hands `sound` on to `feed` in `format` until it ends. Whether there was any.
    private func hand(
        _ sound: AsyncStream<Heard>,
        to feed: AsyncStream<AnalyzerInput>.Continuation,
        as format: AVAudioFormat
    ) async throws -> Bool {
        defer { feed.finish() }
        var converter = SoundConverter(to: format)
        var hears = false
        for await heard in sound {
            guard let converted = try converter.convert(heard.buffer) else { continue }
            feed.yield(AnalyzerInput(buffer: converted))
            hears = true
        }
        return hears
    }

    /// The first of the phone's languages, in the person's order, that it writes.
    private static func locale() async -> Locale? {
        for language in Locale.preferredLanguages {
            let locale = Locale(identifier: language)
            if let known = await DictationTranscriber.supportedLocale(equivalentTo: locale) {
                return known
            }
        }
        return nil
    }

    private static func words(from dictation: DictationTranscriber) async throws -> String {
        var said = ""
        for try await result in dictation.results {
            said += String(result.text.characters)
        }
        return said
    }
}

/// Turns what a microphone hears, whichever it is as the recording goes on, into the sound the
/// dictation reads.
private struct SoundConverter {
    private let format: AVAudioFormat
    private var converter: AVAudioConverter?

    init(to format: AVAudioFormat) {
        self.format = format
    }

    /// `buffer` in the dictation's format; nil when it holds too little to make any.
    mutating func convert(_ buffer: AVAudioPCMBuffer) throws -> AVAudioPCMBuffer? {
        if converter?.inputFormat != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: format)
            converter?.primeMethod = .none
        }
        let rate = format.sampleRate / buffer.format.sampleRate
        let room = AVAudioFrameCount((Double(buffer.frameLength) * rate).rounded(.up)) + 1
        guard let converter, let made = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: room)
        else { throw DictationFailure.failed }
        var given = false
        var failure: NSError?
        converter.convert(to: made, error: &failure) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            defer { given = true }
            return given ? nil : buffer
        }
        if let failure { throw failure }
        return made.frameLength > 0 ? made : nil
    }
}
