//  ProtocolTests.swift — compatibilité binaire avec le PC (mêmes vecteurs que les tests Rust).

import XCTest
@testable import rLine

final class ProtocolTests: XCTestCase {
    private let key = Data((0..<32).map { UInt8($0) })

    private func hex(_ s: String) -> Data {
        var d = Data()
        var i = s.startIndex
        while i < s.endIndex {
            let j = s.index(i, offsetBy: 2)
            d.append(UInt8(s[i..<j], radix: 16)!)
            i = j
        }
        return d
    }

    func testSealMatchesRustVector() throws {
        let crypto = PacketCrypto(keyData: key)
        let header = PacketHeader(type: .audio, session: 0x0102_0304, seq: 7, timestamp: 960)
        let packet = try crypto.seal(header, payload: Data("rLine".utf8))
        XCTAssertEqual(packet, hex("724c01030102030400000007000003c0547d7bb8c7a43ddfaf316dcc07e50f770e3d086905"))
    }

    func testOpenPongFromPC() throws {
        let crypto = PacketCrypto(keyData: key)
        let (h, payload) = try crypto.open(hex("724c01050102030400000009000000008dad7d2629a654931927bdd3c3bb392fb9dc8c691503c3d21ac2e7e061"))
        XCTAssertEqual(h.type, .pong)
        XCTAssertEqual(h.session, 0x0102_0304)
        let pong = try XCTUnwrap(PongPayload(payload))
        XCTAssertEqual(pong.tMicros, 1234)
        XCTAssertEqual(pong.bufferMs, 30)
        XCTAssertEqual(pong.lossPermille, 12)
        XCTAssertTrue(pong.outputOK)
    }

    func testTamperedPacketIsRejected() {
        let crypto = PacketCrypto(keyData: key)
        var p = hex("724c01050102030400000009000000008dad7d2629a654931927bdd3c3bb392fb9dc8c691503c3d21ac2e7e061")
        p[p.count - 1] ^= 1
        XCTAssertThrowsError(try crypto.open(p))
    }

    func testHeaderRoundTrip() {
        let h = PacketHeader(type: .ping, session: 0xDEADBEEF, seq: 42, timestamp: 480)
        XCTAssertEqual(PacketHeader(h.bytes + Data(repeating: 0, count: 16)), h)
        XCTAssertNil(PacketHeader(Data("xx".utf8)))
    }

    func testPairingLink() throws {
        let k = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        let link = try XCTUnwrap(PairingLink(string: "rline://pair?v=1&id=a1b2c3d4e5f60718&n=PC%20de%20L%C3%A9a&h=192.168.1.20,10.0.0.4&p=47810&k=\(k)"))
        XCTAssertEqual(link.name, "PC de Léa")
        XCTAssertEqual(link.hosts, ["192.168.1.20", "10.0.0.4"])
        XCTAssertEqual(link.key, key)
        XCTAssertNil(PairingLink(string: "rline://pair?v=1&id=x"))
        XCTAssertNil(PairingLink(string: "https://example.com"))
    }

    func testPingEncoding() {
        let p = PingPayload(tMicros: 1, rttMicros: 2, muted: true).bytes
        XCTAssertEqual(p, Data([0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2, 1]))
    }

    func testPCM16Encoder() {
        let enc = PCM16FrameEncoder(frameSize: 4)
        let data = [Float](arrayLiteral: 0, 0.5, -1, 2).withUnsafeBufferPointer { enc.encode($0.baseAddress!) }!
        XCTAssertEqual(data.count, 8)
        XCTAssertEqual(Array(data.prefix(2)), [0, 0])
    }
}
