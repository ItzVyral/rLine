//  PairedPCStore.swift — PC appairés, stockés dans le Trousseau (la clé ne quitte jamais l'appareil).

import Foundation
import Security

struct PairedPC: Codable, Identifiable, Equatable, Hashable {
    var id: String          // identifiant du PC (hex), aussi publié en Bonjour
    var name: String
    var hosts: [String]     // dernières IP connues (secours si Bonjour échoue)
    var port: UInt16
    var key: Data
    var manualHost: String? // saisie manuelle de secours
    var pairedAt: Date

    init(link: PairingLink) {
        id = link.id
        name = link.name
        hosts = link.hosts
        port = link.port
        key = link.key
        manualHost = nil
        pairedAt = .now
    }
}

enum PairedPCStore {
    private static let service = "com.rline.mic.pairing"
    private static let account = "paired-pcs"

    static func load() -> [PairedPC] {
        let q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return [] }
        return (try? JSONDecoder().decode([PairedPC].self, from: data)) ?? []
    }

    static func save(_ pcs: [PairedPC]) {
        guard let data = try? JSONEncoder().encode(pcs) else { return }
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        let attrs: [String: Any] = [
            kSecValueData as String: data,
            // Accessible écran verrouillé : la reconnexion auto doit marcher en poche.
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        if SecItemUpdate(base as CFDictionary, attrs as CFDictionary) == errSecItemNotFound {
            SecItemAdd(base.merging(attrs) { $1 } as CFDictionary, nil)
        }
    }
}

/// Réglages utilisateur (UserDefaults).
enum MicPosition: String, CaseIterable, Identifiable, Codable {
    case bottom, front, back
    var id: String { rawValue }
    var label: String {
        switch self {
        case .bottom: "Bas"
        case .front: "Face"
        case .back: "Arrière"
        }
    }
}

enum AppearanceMode: String, CaseIterable, Identifiable {
    case dark, light, system
    var id: String { rawValue }
    var label: String {
        switch self {
        case .dark: "Sombre"
        case .light: "Clair"
        case .system: "Auto"
        }
    }
}
