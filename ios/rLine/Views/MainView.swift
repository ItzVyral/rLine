//  MainView.swift — écran principal : état de connexion, gros bouton micro, onde temps réel.

import SwiftUI

struct MainView: View {
    @Environment(AppModel.self) private var model
    @State private var showSettings = false
    @State private var showScanner = false

    var body: some View {
        ZStack {
            RLBackground(intensity: model.isStreaming ? 0.55 + Double(model.level) * 0.6 : 0.3)
            VStack(spacing: 18) {
                header
                ConnectionCard()
                Spacer(minLength: 8)
                MicButton()
                Spacer(minLength: 8)
                WaveformView(levels: model.levels, active: model.isStreaming && !model.isMuted)
                    .frame(height: 64)
                    .padding(.horizontal, 6)
                controls
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 12)
        }
        .sheet(isPresented: $showSettings) { SettingsView().presentationDragIndicator(.visible) }
        .sheet(isPresented: $showScanner) {
            PairingScannerSheet { link in
                model.pair(with: link)
                showScanner = false
            }
        }
        .alert("rLine", isPresented: Binding(get: { model.errorMessage != nil }, set: { if !$0 { model.errorMessage = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.errorMessage ?? "")
        }
    }

    private var header: some View {
        HStack {
            RLLogo(size: 28)
            Spacer()
            Button {
                Haptics.tap()
                showSettings = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .glassCard(radius: 22)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Réglages")
        }
        .padding(.top, 6)
    }

    private var controls: some View {
        HStack(spacing: 12) {
            Button {
                model.toggleMute()
            } label: {
                Label(model.isMuted ? "Muet" : "Couper", systemImage: model.isMuted ? "mic.slash.fill" : "mic.fill")
                    .rlFont(15)
                    .contentTransition(.symbolEffect(.replace))
                    .foregroundStyle(model.isMuted ? .white : .primary)
                    .frame(maxWidth: .infinity, minHeight: 54)
                    .background {
                        if model.isMuted { Capsule().fill(RL.accentGradient) }
                    }
                    .glassCard(radius: 27)
            }
            .buttonStyle(.plain)
            .disabled(!model.isStreaming)
            .opacity(model.isStreaming ? 1 : 0.5)

            if model.pcs.isEmpty {
                Button {
                    showScanner = true
                } label: {
                    Label("Appairer", systemImage: "qrcode.viewfinder")
                        .rlFont(15)
                        .frame(maxWidth: .infinity, minHeight: 54)
                        .glassCard(radius: 27)
                }
                .buttonStyle(.plain)
            }
        }
        .animation(.smooth, value: model.isMuted)
    }
}

// MARK: - Carte de connexion

struct ConnectionCard: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        HStack(spacing: 14) {
            ZStack {
                Circle().fill(dotColor.opacity(0.22)).frame(width: 40, height: 40)
                Image(systemName: icon)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(dotColor)
                    .symbolEffect(.pulse, isActive: model.link.state == .searching || model.link.state == .reconnecting)
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(model.selectedPC?.name ?? "Aucun PC appairé")
                    .rlFont(17)
                    .lineLimit(1)
                Text(subtitle)
                    .rlFont(13, .regular)
                    .foregroundStyle(.secondary)
                    .contentTransition(.numericText())
            }
            Spacer(minLength: 0)
            if model.link.state == .connected {
                VStack(alignment: .trailing, spacing: 3) {
                    Text("\(Int(model.link.latencyMs.rounded())) ms")
                        .rlFont(17)
                        .monospacedDigit()
                        .contentTransition(.numericText(value: model.link.latencyMs))
                        .foregroundStyle(model.link.latencyMs > 80 ? RL.cerise : .primary)
                    Text(model.link.transport.rawValue)
                        .rlFont(11)
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(model.link.transport == .usb ? RL.cerise.opacity(0.25) : Color.secondary.opacity(0.18), in: Capsule())
                }
                .transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .padding(16)
        .glassCard(radius: 26)
        .animation(.smooth, value: model.link.state)
    }

    private var icon: String {
        switch model.link.state {
        case .connected: "desktopcomputer"
        case .searching, .reconnecting: "antenna.radiowaves.left.and.right"
        case .idle: model.selectedPC == nil ? "qrcode" : "desktopcomputer"
        }
    }

    private var dotColor: Color {
        switch model.link.state {
        case .connected: RL.cerise
        case .searching, .reconnecting: .orange
        case .idle: .secondary
        }
    }

    private var subtitle: String {
        guard model.selectedPC != nil else { return "Scanne le QR code affiché sur ton PC" }
        switch model.link.state {
        case .idle: return "Prêt · touche le micro pour démarrer"
        case .searching: return "Recherche du PC…"
        case .reconnecting: return "Connexion perdue · reconnexion…"
        case .connected:
            if !model.link.outputOK { return "Connecté · sortie audio du PC indisponible" }
            return model.isMuted ? "Connecté · micro coupé" : "En direct · \(model.codec == "opus" ? "Opus" : "PCM")"
        }
    }
}

// MARK: - Gros bouton micro

struct MicButton: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let on = model.isStreaming
        let lvl = CGFloat(model.isMuted ? 0 : model.level)
        Button {
            Task { await model.toggleStreaming() }
        } label: {
            ZStack {
                // Halo réactif au niveau
                Circle()
                    .fill(RadialGradient(colors: [RL.cerise.opacity(on ? 0.55 : 0.0), .clear], center: .center, startRadius: 40, endRadius: 190))
                    .frame(width: 380, height: 380)
                    .scaleEffect(1 + lvl * 0.35)
                    .blur(radius: 10)

                // Anneaux qui pulsent quand c'est actif
                if on {
                    TimelineView(.animation) { ctx in
                        let t = ctx.date.timeIntervalSinceReferenceDate
                        ZStack {
                            ForEach(0..<3) { i in
                                let phase = (t * 0.45 + Double(i) / 3).truncatingRemainder(dividingBy: 1)
                                Circle()
                                    .stroke(RL.cerise.opacity((1 - phase) * 0.45), lineWidth: 1.5)
                                    .frame(width: 210 + phase * 120, height: 210 + phase * 120)
                            }
                        }
                    }
                    .transition(.opacity)
                }

                // Disque principal
                Circle()
                    .fill(on ? AnyShapeStyle(LinearGradient(colors: [RL.cerise, RL.velvet], startPoint: .topLeading, endPoint: .bottomTrailing))
                             : AnyShapeStyle(.ultraThinMaterial))
                    .frame(width: 200, height: 200)
                    .overlay(Circle().strokeBorder(.white.opacity(on ? 0.25 : 0.1), lineWidth: 1))
                    .shadow(color: on ? RL.cerise.opacity(0.6) : .black.opacity(0.25), radius: on ? 40 : 20, y: 14)
                    .scaleEffect(1 + lvl * 0.06)

                VStack(spacing: 10) {
                    RLGlyph(color: on ? .white : .primary, bar: on ? .white : RL.cerise)
                        .frame(width: 64, height: 64)
                    Text(on ? (model.isMuted ? "muet" : "en direct") : "activer")
                        .rlFont(14)
                        .foregroundStyle(on ? .white.opacity(0.85) : .secondary)
                }
            }
        }
        .buttonStyle(PressScaleStyle())
        .animation(.spring(response: 0.5, dampingFraction: 0.7), value: on)
        .animation(.linear(duration: 0.05), value: lvl)
        .accessibilityLabel(on ? "Arrêter le micro" : "Activer le micro")
    }
}

/// Léger enfoncement au toucher.
struct PressScaleStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.95 : 1)
            .animation(.spring(response: 0.25, dampingFraction: 0.6), value: configuration.isPressed)
    }
}

// MARK: - Onde temps réel (Canvas)

struct WaveformView: View {
    var levels: [Float]
    var active: Bool

    var body: some View {
        Canvas { ctx, size in
            let n = levels.count
            guard n > 0 else { return }
            let gap: CGFloat = 4
            let w = (size.width - gap * CGFloat(n - 1)) / CGFloat(n)
            for (i, v) in levels.enumerated() {
                let h = max(4, CGFloat(v) * size.height)
                let rect = CGRect(x: CGFloat(i) * (w + gap), y: (size.height - h) / 2, width: w, height: h)
                let alpha = 0.18 + 0.82 * Double(i) / Double(n)
                let color = active ? RL.cerise.opacity(alpha) : Color.secondary.opacity(alpha * 0.35)
                ctx.fill(Path(roundedRect: rect, cornerRadius: w / 2), with: .color(color))
            }
        }
        .animation(.linear(duration: 1.0 / 30), value: levels)
        .accessibilityHidden(true)
    }
}
