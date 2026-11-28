//  RLineActivity.swift — partagé entre l'app et l'extension widgets.
//  Live Activity (écran verrouillé + Dynamic Island) et intentions associées.

import ActivityKit
import AppIntents
import Foundation

struct RLineActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var pcName: String
        var isMuted: Bool
        var isConnected: Bool
        var latencyMs: Int
        var transport: String   // "Wi-Fi" | "USB"
    }
    var startedAt: Date
}

/// Actions que les intentions déclenchent dans l'app.
enum MicIntentAction: Sendable {
    case toggleMute
    case toggleStreaming
    case stop
}

/// Pont entre les AppIntents (compilés aussi dans l'extension) et le modèle de l'app.
/// L'app y branche son gestionnaire au lancement ; dans l'extension il reste nil.
@MainActor
enum MicIntentBridge {
    static var handler: (@MainActor (MicIntentAction) async -> Void)?
}

/// Bouton « muet » de la Live Activity : s'exécute dans le processus de l'app.
struct ToggleMuteIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = "Couper / rétablir le micro"
    static var description = IntentDescription("Coupe ou rétablit le micro rLine.")

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        await MicIntentBridge.handler?(.toggleMute)
        return .result()
    }
}

/// Bouton « arrêter » de la Live Activity.
struct StopMicIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = "Arrêter rLine"

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        await MicIntentBridge.handler?(.stop)
        return .result()
    }
}

/// Centre de contrôle / Raccourcis : ouvre rLine et bascule le micro.
struct ToggleMicIntent: AppIntent {
    static var title: LocalizedStringResource = "Micro rLine"
    static var description = IntentDescription("Active ou coupe le micro rLine.")
    static var openAppWhenRun: Bool = true

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        await MicIntentBridge.handler?(.toggleStreaming)
        return .result()
    }
}
