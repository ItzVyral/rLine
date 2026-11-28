//  AudioCapture.swift — capture micro basse latence.
//
//  AVAudioEngine → AVAudioSinkNode (thread temps réel, buffers ~5 ms) → anneau
//  → thread de traitement : conversion 48 kHz mono, gain, vumètre, trames de
//  10 ms, encodage Opus → `onFrame`.

import AVFoundation
import os

struct CaptureConfig: Equatable {
    var gainDB: Float = 0
    var noiseReduction = true
    var micPosition: MicPosition = .bottom
    var bitrate = 64_000
}

final class AudioCapture {
    /// Trame encodée prête à partir + horodatage (index d'échantillon 48 kHz).
    var onFrame: ((Data, UInt32) -> Void)?
    /// Niveau crête (0…1) après gain, environ toutes les 10 ms.
    var onLevel: ((Float) -> Void)?

    private(set) var codecName = "opus"
    private(set) var frameSize = 480

    private let engine = AVAudioEngine()
    private var sink: AVAudioSinkNode?
    private let ring = SampleRing(capacity: 48_000)
    private let signal = DispatchSemaphore(value: 0)
    private var worker: Thread?
    private let running = OSAllocatedUnfairLock(initialState: false)
    private let gain = OSAllocatedUnfairLock<Float>(initialState: 1)
    private var encoder: FrameEncoder?
    private var inputFormat: AVAudioFormat?
    private var config = CaptureConfig()

    var isRunning: Bool { running.withLock { $0 } }

    init() {
        NotificationCenter.default.addObserver(self, selector: #selector(onInterruption(_:)),
                                               name: AVAudioSession.interruptionNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(onMediaReset),
                                               name: AVAudioSession.mediaServicesWereResetNotification, object: nil)
    }

    // MARK: - Démarrage / arrêt

    func start(config: CaptureConfig) throws {
        stop()
        self.config = config
        setGain(db: config.gainDB)
        try configureSession(config)

        let input = engine.inputNode
        // Réduction de bruit / écho d'Apple (traitement voix) : avant la lecture du format.
        try? input.setVoiceProcessingEnabled(config.noiseReduction)
        let fmt = input.outputFormat(forBus: 0)
        guard fmt.sampleRate > 0, fmt.channelCount > 0 else { throw CaptureError.noInput }
        inputFormat = fmt

        let enc = EncoderFactory.make(bitrate: config.bitrate)
        encoder = enc
        codecName = enc.codecName
        frameSize = enc.frameSize

        ring.reset()
        let ring = self.ring, signal = self.signal
        let sinkNode = AVAudioSinkNode { _, frameCount, abl -> OSStatus in
            // Thread temps réel : copie brute du 1er canal, rien d'autre.
            let buffers = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: abl))
            if let data = buffers.first?.mData {
                ring.write(data.assumingMemoryBound(to: Float.self), count: Int(frameCount))
                signal.signal()
            }
            return noErr
        }
        sink = sinkNode
        engine.attach(sinkNode)
        engine.connect(input, to: sinkNode, format: fmt)
        engine.prepare()
        try engine.start()

        running.withLock { $0 = true }
        let t = Thread { [weak self] in self?.processLoop() }
        t.name = "rline.capture"
        t.qualityOfService = .userInteractive
        worker = t
        t.start()
        Log.audio.info("Capture démarrée : \(fmt.sampleRate) Hz, \(fmt.channelCount) canal(aux), codec \(self.codecName)")
    }

    func stop() {
        guard running.withLock({ let was = $0; $0 = false; return was }) || engine.isRunning else { return }
        signal.signal()
        engine.stop()
        if let s = sink {
            engine.disconnectNodeInput(s)
            engine.detach(s)
        }
        sink = nil
        worker = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        Log.audio.info("Capture arrêtée")
    }

    func setGain(db: Float) {
        let g = powf(10, max(-24, min(24, db)) / 20)
        gain.withLock { $0 = g }
    }

    func setBitrate(_ bps: Int) {
        config.bitrate = bps
        encoder?.setBitrate(bps)
    }

    // MARK: - Session audio

    private func configureSession(_ c: CaptureConfig) throws {
        let s = AVAudioSession.sharedInstance()
        try s.setCategory(.playAndRecord, mode: c.noiseReduction ? .voiceChat : .measurement,
                          options: [.mixWithOthers, .defaultToSpeaker])
        try? s.setPreferredSampleRate(48_000)
        try? s.setPreferredIOBufferDuration(0.005)
        try s.setActive(true)
        selectMic(c.micPosition, in: s)
    }

    /// Choisit le micro intégré bas / face / arrière via ses sources de données.
    private func selectMic(_ pos: MicPosition, in s: AVAudioSession) {
        guard let builtIn = s.availableInputs?.first(where: { $0.portType == .builtInMic }) else { return }
        try? s.setPreferredInput(builtIn)
        let wanted: AVAudioSession.Orientation = switch pos {
        case .bottom: .bottom
        case .front: .front
        case .back: .back
        }
        guard let source = builtIn.dataSources?.first(where: { $0.orientation == wanted }) else { return }
        if let patterns = source.supportedPolarPatterns {
            let pattern: AVAudioSession.PolarPattern = patterns.contains(.cardioid) ? .cardioid : .omnidirectional
            try? source.setPreferredPolarPattern(pattern)
        }
        try? builtIn.setPreferredDataSource(source)
        Log.audio.info("Micro : \(source.dataSourceName)")
    }

    // MARK: - Traitement (thread dédié)

    private func processLoop() {
        guard let fmt = inputFormat, let enc = encoder else { return }
        let frame = enc.frameSize
        var raw = [Float](repeating: 0, count: 4096)
        var mono48 = [Float]()
        mono48.reserveCapacity(8192)
        var pending = [Float]()
        pending.reserveCapacity(frame * 4)
        var timestamp: UInt32 = 0
        let convIn = AVAudioPCMBuffer(pcmFormat: AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: fmt.sampleRate,
                                                               channels: 1, interleaved: false)!, frameCapacity: 4096)!
        let monoInFormat = convIn.format
        let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false)!
        // Le convertisseur travaille sur le 1er canal déjà extrait (mono) : on le recrée en conséquence.
        let resampler = fmt.sampleRate == 48_000 ? nil : AVAudioConverter(from: monoInFormat, to: target)
        let convOut = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: 8192)!

        while running.withLock({ $0 }) {
            _ = signal.wait(timeout: .now() + .milliseconds(100))
            let n = raw.withUnsafeMutableBufferPointer { ring.read(into: $0.baseAddress!, max: $0.count) }
            guard n > 0 else { continue }

            // 1) Rééchantillonnage éventuel vers 48 kHz.
            mono48.removeAll(keepingCapacity: true)
            if let r = resampler {
                convIn.frameLength = AVAudioFrameCount(n)
                convIn.floatChannelData![0].update(from: raw, count: n)
                var fed = false
                convOut.frameLength = 0
                _ = r.convert(to: convOut, error: nil) { _, st in
                    if fed { st.pointee = .noDataNow; return nil }
                    fed = true
                    st.pointee = .haveData
                    return convIn
                }
                mono48.append(contentsOf: UnsafeBufferPointer(start: convOut.floatChannelData![0], count: Int(convOut.frameLength)))
            } else {
                mono48.append(contentsOf: raw[0..<n])
            }

            // 2) Gain + découpage en trames.
            let g = gain.withLock { $0 }
            if g != 1 { for i in mono48.indices { mono48[i] *= g } }
            pending.append(contentsOf: mono48)

            while pending.count >= frame {
                var peak: Float = 0
                for i in 0..<frame { peak = max(peak, abs(pending[i])) }
                onLevel?(min(1, peak))
                let data = pending.withUnsafeBufferPointer { enc.encode($0.baseAddress!) }
                if let data { onFrame?(data, timestamp) }
                timestamp &+= UInt32(frame)
                pending.removeFirst(frame)
            }
        }
    }

    // MARK: - Interruptions (appel, Siri…)

    @objc private func onInterruption(_ n: Notification) {
        guard let raw = n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
              let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        if type == .ended, isRunning {
            Log.audio.info("Fin d'interruption : relance du moteur")
            try? AVAudioSession.sharedInstance().setActive(true)
            try? engine.start()
        }
    }

    @objc private func onMediaReset() {
        guard isRunning else { return }
        Log.audio.warning("Services média réinitialisés : redémarrage de la capture")
        try? start(config: config)
    }

    enum CaptureError: LocalizedError {
        case noInput
        var errorDescription: String? { "Aucun micro disponible." }
    }
}

/// Anneau d'échantillons mono (écrit par le thread temps réel, lu par le worker).
final class SampleRing: @unchecked Sendable {
    private var buf: [Float]
    private var readIdx = 0
    private var writeIdx = 0
    private var count = 0
    private let lock = OSAllocatedUnfairLock()

    init(capacity: Int) { buf = [Float](repeating: 0, count: capacity) }

    func reset() { lock.withLockUnchecked { readIdx = 0; writeIdx = 0; count = 0 } }

    func write(_ src: UnsafePointer<Float>, count n: Int) {
        lock.withLockUnchecked {
            let cap = buf.count
            for i in 0..<n {
                buf[writeIdx] = src[i]
                writeIdx = (writeIdx + 1) % cap
            }
            count += n
            if count > cap { // débordement : on garde le plus récent
                readIdx = writeIdx
                count = cap
            }
        }
    }

    func read(into dst: UnsafeMutablePointer<Float>, max: Int) -> Int {
        lock.withLockUnchecked {
            let n = min(max, count)
            let cap = buf.count
            for i in 0..<n {
                dst[i] = buf[readIdx]
                readIdx = (readIdx + 1) % cap
            }
            count -= n
            return n
        }
    }
}
