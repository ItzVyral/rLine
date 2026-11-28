//  StreamClient.swift — transport audio vers le PC.
//
//  - Wi-Fi : UDP (NWConnection) vers chaque candidat : service Bonjour du PC
//    appairé, IP mémorisées du QR, IP saisie à la main. Le 1er WELCOME gagne.
//  - USB : le PC ouvre un tunnel TCP via usbmuxd vers notre NWListener :47811 ;
//    s'il existe, il est prioritaire.
//  - PING toutes les 500 ms, reconnexion auto après 2,5 s sans PONG.
//  Tout l'état vit sur `queue` (série) ; les callbacks UI partent sur le main thread.

import Foundation
import Network

enum LinkState: String, Equatable {
    case idle, searching, connected, reconnecting
}

enum LinkTransport: String, Equatable {
    case wifi = "Wi-Fi"
    case usb = "USB"
}

struct LinkStatus: Equatable {
    var state: LinkState = .idle
    var pcName: String = ""
    var transport: LinkTransport = .wifi
    var latencyMs: Double = 0
    var rttMs: Double = 0
    var bufferMs: Double = 0
    var lossPct: Double = 0
    var outputOK = true
}

final class StreamClient {
    var onStatus: ((LinkStatus) -> Void)?
    /// Le PC a fermé la session (bouton « déconnecter »).
    var onRemoteBye: (() -> Void)?

    private let queue = DispatchQueue(label: "rline.net", qos: .userInteractive)
    private var pc: PairedPC?
    private var crypto: PacketCrypto?
    private var hello: HelloPayload?
    private var session: UInt32 = 0
    private var seq: UInt32 = 0
    private var muted = false
    private var frameMs: Double = 10

    private var udpCandidates: [String: NWConnection] = [:]
    private var bonjourEndpoints: [String: NWEndpoint] = [:]
    private var usbConnection: NWConnection?
    private var active: NWConnection?
    private var activeIsUSB = false

    private var timer: DispatchSourceTimer?
    private var lastPong: UInt64 = 0
    private var rttMicros: UInt32 = 0
    private var status = LinkStatus()

    private var browser: NWBrowser?
    private var listener: NWListener?

    // MARK: - API

    /// Lance la découverte Bonjour et l'écoute USB (déclenche aussi l'invite « Réseau local »).
    func prepare() {
        queue.async { [self] in
            startBrowser()
            startUSBListener()
        }
    }

    func start(pc: PairedPC, hello: HelloPayload) {
        queue.async { [self] in
            stopLocked(sendBye: true)
            self.pc = pc
            self.crypto = PacketCrypto(keyData: pc.key)
            self.hello = hello
            self.frameMs = Double(hello.frame) / 48.0
            session = UInt32.random(in: 1...UInt32.max)
            seq = 0
            lastPong = 0
            update { $0 = LinkStatus(state: .searching, pcName: pc.name) }
            startBrowser()
            startUSBListener()
            let t = DispatchSource.makeTimerSource(queue: queue)
            t.schedule(deadline: .now(), repeating: .milliseconds(500), leeway: .milliseconds(20))
            t.setEventHandler { [weak self] in self?.tick() }
            t.resume()
            timer = t
            Log.net.info("Session \(String(format: "%08x", self.session)) → \(pc.name)")
        }
    }

    func stop() {
        queue.async { [self] in stopLocked(sendBye: true) }
    }

    func setMuted(_ m: Bool) {
        queue.async { [self] in muted = m }
    }

    /// Appelé par le thread de capture pour chaque trame encodée.
    func sendAudio(_ frame: Data, timestamp: UInt32) {
        queue.async { [self] in
            guard let conn = active, !muted else { return }
            send(.audio, payload: frame, timestamp: timestamp, on: conn, usb: activeIsUSB)
        }
    }

    // MARK: - Boucle

    private func tick() {
        guard pc != nil else { return }
        let now = monotonicMicros()
        if let conn = active {
            if lastPong > 0, now - lastPong > 2_500_000 {
                Log.net.warning("Plus de PONG depuis 2,5 s : reconnexion")
                dropActive()
                return
            }
            let ping = PingPayload(tMicros: now, rttMicros: rttMicros, muted: muted)
            send(.ping, payload: ping.bytes, timestamp: 0, on: conn, usb: activeIsUSB)
            // Bascule Wi-Fi → USB dès qu'un tunnel apparaît.
            if !activeIsUSB, let usb = usbConnection { sendHello(on: usb, usb: true) }
        } else {
            refreshCandidates()
            if let usb = usbConnection { sendHello(on: usb, usb: true) }
            for c in udpCandidates.values { sendHello(on: c, usb: false) }
        }
    }

    private func dropActive() {
        active = nil
        activeIsUSB = false
        lastPong = 0
        update { $0.state = .reconnecting }
    }

    private func stopLocked(sendBye: Bool) {
        if sendBye, let conn = active, crypto != nil {
            send(.bye, payload: Data(), timestamp: 0, on: conn, usb: activeIsUSB)
        }
        timer?.cancel()
        timer = nil
        udpCandidates.values.forEach { $0.cancel() }
        udpCandidates.removeAll()
        active = nil
        activeIsUSB = false
        pc = nil
        update { $0 = LinkStatus() }
    }

    // MARK: - Candidats Wi-Fi

    private func udpParameters() -> NWParameters {
        let p = NWParameters.udp
        p.serviceClass = .interactiveVoice           // priorité WMM « voix »
        p.prohibitedInterfaceTypes = [.cellular]
        return p
    }

    private func refreshCandidates() {
        guard let pc else { return }
        var wanted: [String: NWEndpoint] = [:]
        for (k, e) in bonjourEndpoints { wanted["bonjour:\(k)"] = e }
        for h in pc.hosts + [pc.manualHost].compactMap({ $0 }).filter({ !$0.isEmpty }) {
            wanted["host:\(h)"] = .hostPort(host: NWEndpoint.Host(h), port: NWEndpoint.Port(rawValue: pc.port) ?? 47810)
        }
        for (key, endpoint) in wanted where udpCandidates[key] == nil {
            let c = NWConnection(to: endpoint, using: udpParameters())
            c.stateUpdateHandler = { [weak self, weak c] st in
                guard let self, let c else { return }
                if case .failed = st { self.removeCandidate(c) }
                if case .waiting = st { self.removeCandidate(c) }
            }
            udpCandidates[key] = c
            c.start(queue: queue)
            receiveUDP(c)
        }
    }

    private func removeCandidate(_ c: NWConnection) {
        if let k = udpCandidates.first(where: { $0.value === c })?.key { udpCandidates[k] = nil }
        c.cancel()
        if active === c { dropActive() }
    }

    private func receiveUDP(_ c: NWConnection) {
        c.receiveMessage { [weak self, weak c] data, _, _, error in
            guard let self, let c else { return }
            if let data, !data.isEmpty { self.handle(data, from: c, usb: false) }
            if error == nil, c.state != .cancelled { self.receiveUDP(c) }
        }
    }

    // MARK: - Bonjour

    private func startBrowser() {
        guard browser == nil else { return }
        let params = NWParameters()
        params.includePeerToPeer = false
        let b = NWBrowser(for: .bonjourWithTXTRecord(type: RLProtocol.bonjourType, domain: nil), using: params)
        b.browseResultsChangedHandler = { [weak self] results, _ in
            guard let self else { return }
            var found: [String: NWEndpoint] = [:]
            for r in results {
                if case let .bonjour(txt) = r.metadata, let id = txt["id"], id == self.pc?.id {
                    found[id + "\(r.endpoint)"] = r.endpoint
                }
            }
            self.bonjourEndpoints = found
        }
        b.stateUpdateHandler = { st in
            if case let .failed(e) = st { Log.net.error("Bonjour : \(e.localizedDescription)") }
        }
        b.start(queue: queue)
        browser = b
    }

    // MARK: - USB (TCP via usbmuxd)

    private func startUSBListener() {
        guard listener == nil else { return }
        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        if let tcp = params.defaultProtocolStack.transportProtocol as? NWProtocolTCP.Options { tcp.noDelay = true }
        guard let l = try? NWListener(using: params, on: NWEndpoint.Port(rawValue: RLProtocol.usbPort)!) else {
            Log.net.error("Écoute USB impossible sur \(RLProtocol.usbPort)")
            return
        }
        l.newConnectionHandler = { [weak self] conn in
            guard let self else { return }
            // usbmuxd arrive par la boucle locale : on refuse tout le reste.
            guard Self.isLoopback(conn.endpoint) else {
                conn.cancel()
                return
            }
            Log.net.info("Tunnel USB ouvert par le PC")
            self.usbConnection?.cancel()
            self.usbConnection = conn
            conn.stateUpdateHandler = { [weak self, weak conn] st in
                guard let self, let conn else { return }
                switch st {
                case .failed, .cancelled:
                    if self.usbConnection === conn { self.usbConnection = nil }
                    if self.active === conn {
                        Log.net.info("Tunnel USB fermé : retour au Wi-Fi")
                        self.dropActive()
                    }
                default: break
                }
            }
            conn.start(queue: self.queue)
            self.receiveUSB(conn)
            if self.pc != nil { self.sendHello(on: conn, usb: true) }
        }
        l.stateUpdateHandler = { st in
            if case let .failed(e) = st { Log.net.error("Listener USB : \(e.localizedDescription)") }
        }
        l.start(queue: queue)
        listener = l
    }

    private static func isLoopback(_ e: NWEndpoint) -> Bool {
        guard case let .hostPort(host, _) = e else { return false }
        switch host {
        case let .ipv4(a): return a.isLoopback
        case let .ipv6(a): return a.isLoopback || a.asIPv4?.isLoopback == true
        default: return "\(host)" == "localhost"
        }
    }

    private func receiveUSB(_ c: NWConnection) {
        c.receive(minimumIncompleteLength: 2, maximumLength: 2) { [weak self, weak c] lenData, _, done, error in
            guard let self, let c, let lenData, lenData.count == 2, error == nil else { return }
            let n = Int(lenData[lenData.startIndex]) << 8 | Int(lenData[lenData.startIndex + 1])
            guard n > 0 else { return }
            c.receive(minimumIncompleteLength: n, maximumLength: n) { [weak self, weak c] body, _, _, err in
                guard let self, let c else { return }
                if let body, body.count == n { self.handle(body, from: c, usb: true) }
                if err == nil, !done { self.receiveUSB(c) }
            }
        }
    }

    // MARK: - Émission / réception

    private func sendHello(on c: NWConnection, usb: Bool) {
        guard let hello, let body = try? JSONEncoder().encode(hello) else { return }
        send(.hello, payload: body, timestamp: 0, on: c, usb: usb)
    }

    private func send(_ type: PacketType, payload: Data, timestamp: UInt32, on c: NWConnection, usb: Bool) {
        guard let crypto else { return }
        seq &+= 1
        let header = PacketHeader(type: type, session: session, seq: seq, timestamp: timestamp)
        guard var packet = try? crypto.seal(header, payload: payload) else { return }
        if usb {
            var framed = Data([UInt8(packet.count >> 8), UInt8(packet.count & 0xFF)])
            framed.append(packet)
            packet = framed
        }
        c.send(content: packet, completion: .idempotent)
    }

    private func handle(_ data: Data, from c: NWConnection, usb: Bool) {
        guard let crypto, let opened = try? crypto.open(data), opened.0.session == session else { return }
        let (h, payload) = opened
        let now = monotonicMicros()
        switch h.type {
        case .welcome:
            guard let w = try? JSONDecoder().decode(WelcomePayload.self, from: payload) else { return }
            // USB prioritaire : un WELCOME Wi-Fi ne remplace pas un lien USB actif.
            if active == nil || (usb && !activeIsUSB) {
                active = c
                activeIsUSB = usb
                lastPong = now
                Log.net.info("Connecté à \(w.name) via \(usb ? "USB" : "Wi-Fi")")
                // On libère les autres candidats Wi-Fi.
                for (k, other) in udpCandidates where other !== c {
                    other.cancel()
                    udpCandidates[k] = nil
                }
                if let pc, pc.name != w.name { self.pc?.name = w.name }
                update {
                    $0.state = .connected
                    $0.pcName = w.name
                    $0.transport = usb ? .usb : .wifi
                }
            }
        case .pong:
            guard c === active, let pong = PongPayload(payload) else { return }
            lastPong = now
            let rtt = now > pong.tMicros ? now - pong.tMicros : 0
            rttMicros = UInt32(min(rtt, UInt64(UInt32.max)))
            let rttMs = Double(rtt) / 1000
            update {
                $0.state = .connected
                $0.rttMs = rttMs
                $0.bufferMs = Double(pong.bufferMs)
                $0.lossPct = Double(pong.lossPermille) / 10
                $0.outputOK = pong.outputOK
                // micro iPhone (~5 ms) + trame + réseau + tampon PC + sortie Windows (~12 ms)
                $0.latencyMs = 5 + frameMs + rttMs / 2 + Double(pong.bufferMs) + 12
            }
        case .bye:
            guard c === active else { return }
            Log.net.info("Le PC a fermé la session")
            stopLocked(sendBye: false)
            DispatchQueue.main.async { self.onRemoteBye?() }
        default:
            break
        }
    }

    private func update(_ change: (inout LinkStatus) -> Void) {
        var s = status
        change(&s)
        guard s != status else { return }
        status = s
        DispatchQueue.main.async { [weak self] in self?.onStatus?(s) }
    }
}
