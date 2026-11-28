//  Log.swift — journaux unifiés (visibles dans Console.app, sous-système com.rline.mic).

import os

enum Log {
    static let audio = Logger(subsystem: "com.rline.mic", category: "audio")
    static let net = Logger(subsystem: "com.rline.mic", category: "net")
    static let app = Logger(subsystem: "com.rline.mic", category: "app")
}
