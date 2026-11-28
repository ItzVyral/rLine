//  AppModel.swift — ViewModel racine (MVVM) : réglages, PC appairés, capture et transport.

import ActivityKit
import AVFoundation
import Observation
import SwiftUI

@MainActor
@Observable
final class AppModel {
    // MARK: État publié
    private(set) var pcs: [PairedPC] = PairedPCStore.load()
    var selectedPCID: String? { didSet { defaults.set(selectedPCID, forKey: "selectedPC") } }
    private(set) var isStreaming = false
    private(set) var isMuted = false
    private(set) var link = LinkStatus()
    private(set) var levels: [Float] = Array(repeating: 0, count: 48)
    private(set) var level: Float = 0
    private(set) var codec = "opus"
    var errorMessage: String?
    var micPermission: AVAudioApplication.recordPermission = AVAudioApplication.shared.recordPermission

    // MARK: Réglages (persistés)
    var gainDB: Float { didSet { defaults.set(gainDB, forKey: "gainDB"); capture.setGain(db: gainDB) } }
    var noiseReduction: Bool { didSet { defaults.set(noiseReduction, forKey: "nr"); restartCaptureIfNeeded() } }
    var micPosition: MicPosition { didSet { defaults.set(micPosition.rawValue, forKey: "mic"); restartCaptureIfNeeded() } }
    var bitrate: Int { didSet { defaults.set(bitrate, forKey: "bitrate"); capture.setBitrate(bitrate) } }
    var appearance: AppearanceMode { didSet { defaults.set(appearance.rawValue, forKey: "appearance") } }

    var selectedPC: PairedPC? { pcs.first { $0.id == selectedPCID } ?? pcs.first }

    // MARK: Services
    private let defaults = UserDefaults.standard
    private let capture = AudioCapture()
    private let client = StreamClient()
    private let liveActivity = LiveActivityController()
    private let levelBox = LevelBox()
    @ObservationIgnored private var meterTimer: Timer?

    init() {
        let d = UserDefaults.standard
        gainDB = d.object(forKey: "gainDB") as? Float ?? 0
        noiseReduction = d.object(forKey: "nr") as? Bool ?? true
        micPosition = MicPosition(rawValue: d.string(forKey: "mic") ?? "") ?? .bottom
        bitrate = d.object(forKey: "bitrate") as? Int ?? 64_000
        appearance = AppearanceMode(rawValue: d.string(forKey: "appearance") ?? "") ?? .dark
        selectedPCID = d.string(forKey: "selectedPC")

        let client = self.client, box = self.levelBox
        capture.onFrame = { data, ts in client.sendAudio(data, timestamp: ts) }
        capture.onLevel = { box.push($0) }
        client.onStatus = { [weak self] s in self?.linkChanged(s) }
        client.onRemoteBye = { [weak self] in self?.stop(reason: "Le PC a fermé la connexion.") }

        MicIntentBridge.handler = { [weak self] action in
            guard let self else { return }
            switch action {
            case .toggleMute: self.toggleMute()
            case .toggleStreaming: await self.toggleStreaming()
            case .stop: self.stop()
            }
        }
    }

    /// Démarre la découverte réseau (déclenche l'autorisation « Réseau local »).
    func prepareNetwork() { client.prepare() }

    // MARK: - Micro

    func requestMicPermission() async -> Bool {
        let ok = await AVAudioApplication.requestRecordPermission()
        micPermission = AVAudioApplication.shared.recordPermission
        return ok
    }

    func toggleStreaming() async {
        if isStreaming { stop() } else { await start() }
    }

    func start() async {
        guard !isStreaming else { return }
        guard let pc = selectedPC else {
            errorMessage = "Appaire d'abord ton PC en scannant son QR code."
            Haptics.warning()
            return
        }
        if micPermission != .granted {
            guard await requestMicPermission() else {
                errorMessage = "rLine a besoin du micro. Active-le dans Réglages › rLine."
                Haptics.warning()
                return
            }
        }
        do {
            try capture.start(config: captureConfig)
        } catch {
            errorMessage = "Impossible de démarrer le micro : \(error.localizedDescription)"
            Haptics.warning()
            return
        }
        codec = capture.codecName
        let hello = HelloPayload(device: UIDevice.current.name, codec: capture.codecName, frame: capture.frameSize,
                                 app: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0")
        client.start(pc: pc, hello: hello)
        client.setMuted(isMuted)
        isStreaming = true
        startMeter()
        liveActivity.start(pcName: pc.name, muted: isMuted)
        UIApplication.shared.isIdleTimerDisabled = false
        Haptics.start()
    }

    func stop(reason: String? = nil) {
        guard isStreaming else { return }
        capture.stop()
        client.stop()
        isStreaming = false
        stopMeter()
        liveActivity.end()
        if let reason { errorMessage = reason }
        Haptics.stop()
    }

    func toggleMute() {
        isMuted.toggle()
        client.setMuted(isMuted)
        liveActivity.update(link: link, muted: isMuted)
        Haptics.tap()
    }

    private var captureConfig: CaptureConfig {
        CaptureConfig(gainDB: gainDB, noiseReduction: noiseReduction, micPosition: micPosition, bitrate: bitrate)
    }

    private func restartCaptureIfNeeded() {
        guard isStreaming else { return }
        do { try capture.start(config: captureConfig) } catch { errorMessage = error.localizedDescription }
    }

    private func linkChanged(_ s: LinkStatus) {
        let wasConnected = link.state == .connected
        link = s
        if s.state == .connected, !wasConnected { Haptics.success() }
        if isStreaming { liveActivity.update(link: s, muted: isMuted) }
        // Le PC peut renvoyer un nom plus à jour que celui du QR.
        if s.state == .connected, let i = pcs.firstIndex(where: { $0.id == selectedPC?.id }), pcs[i].name != s.pcName, !s.pcName.isEmpty {
            pcs[i].name = s.pcName
            PairedPCStore.save(pcs)
        }
    }

    // MARK: - Vumètre (30 Hz)

    private func startMeter() {
        meterTimer?.invalidate()
        meterTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 30, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.meterTick() }
        }
    }

    private func stopMeter() {
        meterTimer?.invalidate()
        meterTimer = nil
        level = 0
        levels = Array(repeating: 0, count: levels.count)
    }

    private func meterTick() {
        let peak = isMuted ? 0 : levelBox.take()
        // Attaque instantanée, retombée douce ; échelle perceptive.
        let v = powf(peak, 0.6)
        level = v > level ? v : level * 0.82 + v * 0.18
        levels.removeFirst()
        levels.append(level)
    }

    // MARK: - Appairage

    @discardableResult
    func pair(with link: PairingLink) -> PairedPC {
        var pc = PairedPC(link: link)
        if let i = pcs.firstIndex(where: { $0.id == link.id }) {
            pc.manualHost = pcs[i].manualHost
            pcs[i] = pc
        } else {
            pcs.append(pc)
        }
        PairedPCStore.save(pcs)
        selectedPCID = pc.id
        Haptics.success()
        Log.app.info("PC appairé : \(pc.name)")
        return pc
    }

    func handle(url: URL) {
        guard let link = PairingLink(url: url) else { return }
        pair(with: link)
    }

    func remove(_ pc: PairedPC) {
        if selectedPC?.id == pc.id { stop() }
        pcs.removeAll { $0.id == pc.id }
        PairedPCStore.save(pcs)
        if selectedPCID == pc.id { selectedPCID = pcs.first?.id }
    }

    func setManualHost(_ host: String, for pc: PairedPC) {
        guard let i = pcs.firstIndex(where: { $0.id == pc.id }) else { return }
        let h = host.trimmingCharacters(in: .whitespaces)
        pcs[i].manualHost = h.isEmpty ? nil : h
        PairedPCStore.save(pcs)
    }

    func select(_ pc: PairedPC) {
        guard pc.id != selectedPC?.id else { return }
        let wasStreaming = isStreaming
        stop()
        selectedPCID = pc.id
        if wasStreaming { Task { await start() } }
    }
}

/// Crête partagée entre le thread de capture et le main thread.
final class LevelBox: @unchecked Sendable {
    private let lock = NSLock()
    private var peak: Float = 0
    func push(_ v: Float) { lock.lock(); peak = max(peak, v); lock.unlock() }
    func take() -> Float { lock.lock(); defer { peak = 0; lock.unlock() }; return peak }
}

/// Live Activity (écran verrouillé + Dynamic Island) pendant que le micro est actif.
@MainActor
final class LiveActivityController {
    private var activity: Activity<RLineActivityAttributes>?
    private var lastState: RLineActivityAttributes.ContentState?
    private var lastPush = Date.distantPast

    func start(pcName: String, muted: Bool) {
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        end()
        let state = RLineActivityAttributes.ContentState(pcName: pcName, isMuted: muted, isConnected: false, latencyMs: 0, transport: "Wi-Fi")
        do {
            activity = try Activity.request(attributes: RLineActivityAttributes(startedAt: .now),
                                            content: .init(state: state, staleDate: nil))
            lastState = state
        } catch {
            Log.app.error("Live Activity : \(error.localizedDescription)")
        }
    }

    func update(link: LinkStatus, muted: Bool) {
        guard let activity else { return }
        let state = RLineActivityAttributes.ContentState(
            pcName: link.pcName.isEmpty ? (lastState?.pcName ?? "PC") : link.pcName,
            isMuted: muted,
            isConnected: link.state == .connected,
            latencyMs: Int((link.latencyMs / 5).rounded() * 5),
            transport: link.transport.rawValue
        )
        guard state != lastState else { return }
        // Les changements d'état passent tout de suite ; la latence seule, au plus toutes les 5 s.
        let onlyLatency = lastState.map { $0.isMuted == state.isMuted && $0.isConnected == state.isConnected && $0.transport == state.transport } ?? false
        if onlyLatency, Date().timeIntervalSince(lastPush) < 5 { return }
        lastState = state
        lastPush = Date()
        Task { await activity.update(.init(state: state, staleDate: nil)) }
    }

    func end() {
        guard let a = activity else { return }
        activity = nil
        lastState = nil
        Task { await a.end(nil, dismissalPolicy: .immediate) }
    }
}
