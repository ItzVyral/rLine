//  Protocol.swift — protocole rLine v1 (voir docs/PROTOCOL.md).
//  En-tête 16 octets (AAD) + charge utile ChaCha20-Poly1305 + tag 16 octets.

import CryptoKit
import Foundation

enum RLProtocol {
    static let magic: [UInt8] = [0x72, 0x4C] // "rL"
    static let version: UInt8 = 1
    static let headerLength = 16
    static let tagLength = 16
    static let udpPort: UInt16 = 47810
    static let usbPort: UInt16 = 47811
    static let sampleRate: Double = 48_000
    static let bonjourType = "_rline._udp"
}

enum PacketType: UInt8 {
    case hello = 0x01, welcome = 0x02, audio = 0x03, ping = 0x04, pong = 0x05, bye = 0x06
}

enum PacketDirection: UInt8 {
    case phoneToPC = 1, pcToPhone = 2
}

struct PacketHeader: Equatable {
    var type: PacketType
    var session: UInt32
    var seq: UInt32
    var timestamp: UInt32

    var bytes: Data {
        var d = Data(RLProtocol.magic)
        d.append(RLProtocol.version)
        d.append(type.rawValue)
        d.appendBE(session)
        d.appendBE(seq)
        d.appendBE(timestamp)
        return d
    }

    init(type: PacketType, session: UInt32, seq: UInt32, timestamp: UInt32) {
        self.type = type
        self.session = session
        self.seq = seq
        self.timestamp = timestamp
    }

    init?(_ d: Data) {
        let b = [UInt8](d.prefix(RLProtocol.headerLength))
        guard b.count == RLProtocol.headerLength, b[0] == 0x72, b[1] == 0x4C, b[2] == RLProtocol.version,
              let t = PacketType(rawValue: b[3]) else { return nil }
        func u32(_ i: Int) -> UInt32 { UInt32(b[i]) << 24 | UInt32(b[i + 1]) << 16 | UInt32(b[i + 2]) << 8 | UInt32(b[i + 3]) }
        self.init(type: t, session: u32(4), seq: u32(8), timestamp: u32(12))
    }
}

enum ProtocolError: Error { case malformed, authentication }

/// Chiffrement des paquets avec la clé d'appairage (CryptoKit ChaChaPoly).
struct PacketCrypto {
    let key: SymmetricKey

    init(keyData: Data) { key = SymmetricKey(data: keyData) }

    private static func nonce(_ dir: PacketDirection, _ session: UInt32, _ seq: UInt32) throws -> ChaChaPoly.Nonce {
        var n = Data([dir.rawValue, 0, 0, 0])
        n.appendBE(session)
        n.appendBE(seq)
        return try ChaChaPoly.Nonce(data: n)
    }

    func seal(_ header: PacketHeader, payload: Data) throws -> Data {
        let aad = header.bytes
        let box = try ChaChaPoly.seal(payload, using: key, nonce: Self.nonce(.phoneToPC, header.session, header.seq), authenticating: aad)
        var out = aad
        out.append(box.ciphertext)
        out.append(box.tag)
        return out
    }

    func open(_ packet: Data) throws -> (PacketHeader, Data) {
        let p = Data(packet) // indices à partir de 0
        guard p.count >= RLProtocol.headerLength + RLProtocol.tagLength, let h = PacketHeader(p) else {
            throw ProtocolError.malformed
        }
        let aad = p.prefix(RLProtocol.headerLength)
        let ct = p.subdata(in: RLProtocol.headerLength ..< p.count - RLProtocol.tagLength)
        let tag = p.subdata(in: p.count - RLProtocol.tagLength ..< p.count)
        do {
            let box = try ChaChaPoly.SealedBox(nonce: Self.nonce(.pcToPhone, h.session, h.seq), ciphertext: ct, tag: tag)
            return (h, try ChaChaPoly.open(box, using: key, authenticating: aad))
        } catch {
            throw ProtocolError.authentication
        }
    }
}

struct HelloPayload: Codable {
    var device: String
    var codec: String
    var rate: Int = 48_000
    var frame: Int
    var channels: Int = 1
    var app: String
}

struct WelcomePayload: Codable {
    var name: String
    var id: String
    var output: String
}

struct PingPayload {
    var tMicros: UInt64
    var rttMicros: UInt32
    var muted: Bool

    var bytes: Data {
        var d = Data()
        d.appendBE(tMicros)
        d.appendBE(rttMicros)
        d.append(muted ? 1 : 0)
        return d
    }
}

struct PongPayload {
    var tMicros: UInt64
    var bufferMs: UInt16
    var lossPermille: UInt16
    var outputOK: Bool

    init?(_ d: Data) {
        let b = [UInt8](d)
        guard b.count >= 13 else { return nil }
        tMicros = b[0..<8].reduce(0) { $0 << 8 | UInt64($1) }
        bufferMs = UInt16(b[8]) << 8 | UInt16(b[9])
        lossPermille = UInt16(b[10]) << 8 | UInt16(b[11])
        outputOK = b[12] & 1 != 0
    }
}

/// Lien d'appairage scanné dans le QR code du PC.
struct PairingLink: Equatable {
    var id: String
    var name: String
    var hosts: [String]
    var port: UInt16
    var key: Data

    init?(url: URL) {
        guard url.scheme == "rline", url.host == "pair",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else { return nil }
        var dict: [String: String] = [:]
        items.forEach { dict[$0.name] = $0.value ?? "" }
        guard let id = dict["id"], !id.isEmpty, let k = dict["k"], let key = Data(base64URL: k), key.count == 32 else { return nil }
        self.id = id
        self.name = dict["n"] ?? "PC"
        self.hosts = (dict["h"] ?? "").split(separator: ",").map(String.init)
        self.port = UInt16(dict["p"] ?? "") ?? RLProtocol.udpPort
        self.key = key
    }

    init?(string: String) {
        guard let url = URL(string: string.trimmingCharacters(in: .whitespacesAndNewlines)) else { return nil }
        self.init(url: url)
    }
}

extension Data {
    mutating func appendBE<T: FixedWidthInteger>(_ v: T) {
        Swift.withUnsafeBytes(of: v.bigEndian) { append(contentsOf: $0) }
    }

    init?(base64URL s: String) {
        var b = s.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while b.count % 4 != 0 { b.append("=") }
        self.init(base64Encoded: b)
    }
}

/// Horloge monotone en microsecondes.
@inline(__always) func monotonicMicros() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1_000
}
