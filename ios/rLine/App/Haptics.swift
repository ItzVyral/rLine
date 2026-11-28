//  Haptics.swift — retours haptiques de l'app.

import UIKit

@MainActor
enum Haptics {
    static func start() { UIImpactFeedbackGenerator(style: .heavy).impactOccurred(intensity: 0.9) }
    static func stop() { UIImpactFeedbackGenerator(style: .soft).impactOccurred() }
    static func tap() { UISelectionFeedbackGenerator().selectionChanged() }
    static func success() { UINotificationFeedbackGenerator().notificationOccurred(.success) }
    static func warning() { UINotificationFeedbackGenerator().notificationOccurred(.warning) }
}
