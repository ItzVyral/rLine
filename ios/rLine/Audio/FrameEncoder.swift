//  FrameEncoder.swift — encodage des trames : Opus natif (AudioToolbox) avec repli PCM 16 bits.

import AVFoundation
import AudioToolbox

protocol FrameEncoder: AnyObject {
    /// "opus" ou "pcm16" (annoncé dans le HELLO).
    var codecName: String { get }
    /// Échantillons par trame à 48 kHz.
    var frameSize: Int { get }
    func encode(_ samples: UnsafePointer<Float>) -> Data?
    func setBitrate(_ bps: Int)
}

/// Encodeur Opus d'Apple via `AVAudioConverter` (`kAudioFormatOpus`) : aucune lib tierce.
final class OpusFrameEncoder: FrameEncoder {
    let codecName = "opus"
    let frameSize: Int
    private let converter: AVAudioConverter
    private let input: AVAudioPCMBuffer
    private let output: AVAudioCompressedBuffer

    init(frameSize: Int, bitrate: Int) throws {
        guard let inFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false) else {
            throw EncoderError.unsupported
        }
        var asbd = AudioStreamBasicDescription(
            mSampleRate: 48_000, mFormatID: kAudioFormatOpus, mFormatFlags: 0, mBytesPerPacket: 0,
            mFramesPerPacket: UInt32(frameSize), mBytesPerFrame: 0, mChannelsPerFrame: 1, mBitsPerChannel: 0, mReserved: 0
        )
        guard let outFormat = AVAudioFormat(streamDescription: &asbd),
              let conv = AVAudioConverter(from: inFormat, to: outFormat),
              let inBuf = AVAudioPCMBuffer(pcmFormat: inFormat, frameCapacity: AVAudioFrameCount(frameSize)) else {
            throw EncoderError.unsupported
        }
        conv.bitRate = bitrate
        let maxPacket = max(conv.maximumOutputPacketSize, 1500)
        self.frameSize = frameSize
        converter = conv
        input = inBuf
        output = AVAudioCompressedBuffer(format: outFormat, packetCapacity: 1, maximumPacketSize: maxPacket)
    }

    func setBitrate(_ bps: Int) { converter.bitRate = bps }

    func encode(_ samples: UnsafePointer<Float>) -> Data? {
        input.frameLength = AVAudioFrameCount(frameSize)
        input.floatChannelData![0].update(from: samples, count: frameSize)
        output.packetCount = 0
        output.byteLength = 0
        var fed = false
        var error: NSError?
        let status = converter.convert(to: output, error: &error) { _, outStatus in
            if fed {
                outStatus.pointee = .noDataNow
                return nil
            }
            fed = true
            outStatus.pointee = .haveData
            return self.input
        }
        guard status != .error, output.packetCount > 0 else { return nil }
        let size = output.packetDescriptions.map { Int($0[0].mDataByteSize) } ?? Int(output.byteLength)
        guard size > 0 else { return nil }
        return Data(bytes: output.data, count: size)
    }

    enum EncoderError: Error { case unsupported }
}

/// Repli sans compression (≈ 768 kb/s, parfait en USB ou sur un bon Wi-Fi).
final class PCM16FrameEncoder: FrameEncoder {
    let codecName = "pcm16"
    let frameSize: Int
    private var scratch: [Int16]

    init(frameSize: Int) {
        self.frameSize = frameSize
        scratch = [Int16](repeating: 0, count: frameSize)
    }

    func setBitrate(_ bps: Int) {}

    func encode(_ samples: UnsafePointer<Float>) -> Data? {
        for i in 0..<frameSize {
            scratch[i] = Int16(max(-1, min(1, samples[i])) * 32767).littleEndian
        }
        return scratch.withUnsafeBytes { Data($0) }
    }
}

enum EncoderFactory {
    /// Opus 10 ms → Opus 20 ms → PCM. Chaque config Opus est validée en encodant du silence.
    static func make(bitrate: Int) -> FrameEncoder {
        for frame in [480, 960] {
            guard let enc = try? OpusFrameEncoder(frameSize: frame, bitrate: bitrate) else { continue }
            let silence = [Float](repeating: 0, count: frame)
            // L'encodeur peut avoir besoin de quelques trames d'amorçage.
            let works = (0..<4).contains { _ in silence.withUnsafeBufferPointer { enc.encode($0.baseAddress!) } != nil }
            if works {
                Log.audio.info("Encodeur Opus natif actif (\(frame) échantillons, \(bitrate / 1000) kb/s)")
                return enc
            }
        }
        Log.audio.warning("Encodeur Opus indisponible : repli PCM 16 bits")
        return PCM16FrameEncoder(frameSize: 480)
    }
}
