//  OnboardingView.swift — accueil + autorisations (micro, réseau local) + appairage.

import SwiftUI

struct OnboardingView: View {
    var onFinish: () -> Void
    @Environment(AppModel.self) private var model
    @State private var page = 0
    @State private var showScanner = false
    @State private var appeared = false

    var body: some View {
        ZStack {
            RLBackground(intensity: 0.35 + Double(page) * 0.15)
            VStack(spacing: 0) {
                TabView(selection: $page) {
                    welcome.tag(0)
                    permission(
                        symbol: "mic.fill",
                        title: "Ton micro,\nsans fil.",
                        text: "rLine capte ta voix avec le micro de l'iPhone et l'envoie à ton PC, chiffrée, en moins de 60 ms.",
                        button: model.micPermission == .granted ? "Micro autorisé ✓" : "Autoriser le micro"
                    ) {
                        _ = await model.requestMicPermission()
                        next()
                    }
                    .tag(1)
                    permission(
                        symbol: "wifi",
                        title: "Trouver\nton PC.",
                        text: "rLine cherche ton PC sur le réseau local. Rien ne sort de chez toi, rien ne passe par Internet.",
                        button: "Autoriser le réseau local"
                    ) {
                        model.prepareNetwork()
                        try? await Task.sleep(for: .milliseconds(600))
                        next()
                    }
                    .tag(2)
                    pairing.tag(3)
                }
                .tabViewStyle(.page(indexDisplayMode: .never))
                .animation(.smooth, value: page)

                dots.padding(.bottom, 12)
            }
        }
        .sheet(isPresented: $showScanner) {
            PairingScannerSheet { link in
                model.pair(with: link)
                showScanner = false
                onFinish()
            }
        }
        .onAppear { withAnimation(.smooth(duration: 1.2).delay(0.1)) { appeared = true } }
    }

    private func next() {
        Haptics.tap()
        withAnimation(.smooth) { page = min(page + 1, 3) }
    }

    // MARK: Pages

    private var welcome: some View {
        VStack(spacing: 28) {
            Spacer()
            ZStack {
                Circle().fill(RL.cerise.opacity(0.35)).frame(width: 220).blur(radius: 70)
                    .scaleEffect(appeared ? 1 : 0.6)
                RoundedRectangle(cornerRadius: 34, style: .continuous)
                    .fill(LinearGradient(colors: [Color(red: 0.15, green: 0.01, blue: 0.03), RL.velvet], startPoint: .top, endPoint: .bottom))
                    .frame(width: 128, height: 128)
                    .overlay(RLGlyph(color: Color(red: 0.96, green: 0.92, blue: 0.92)).padding(36))
                    .shadow(color: RL.cerise.opacity(0.5), radius: 30, y: 12)
                    .scaleEffect(appeared ? 1 : 0.8)
                    .opacity(appeared ? 1 : 0)
            }
            VStack(spacing: 10) {
                (Text("voici ") + Text("r").foregroundStyle(RL.cerise) + Text("Line."))
                    .rlFont(40)
                Text("Le micro de ton iPhone, sur ton PC.")
                    .rlFont(16, .regular)
                    .foregroundStyle(.secondary)
            }
            .opacity(appeared ? 1 : 0)
            .offset(y: appeared ? 0 : 16)
            Spacer()
            Button("Commencer") { next() }
                .buttonStyle(RLCapsuleButtonStyle())
                .padding(.horizontal, 32)
                .padding(.bottom, 24)
        }
    }

    private func permission(symbol: String, title: String, text: String, button: String,
                            action: @escaping () async -> Void) -> some View {
        VStack(alignment: .leading, spacing: 22) {
            Spacer()
            Image(systemName: symbol)
                .font(.system(size: 34, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 76, height: 76)
                .background(RL.accentGradient, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
                .shadow(color: RL.cerise.opacity(0.45), radius: 20, y: 10)
            Text(title).rlFont(40).fixedSize(horizontal: false, vertical: true)
            Text(text).rlFont(16, .regular).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Spacer()
            Button(button) { Task { await action() } }
                .buttonStyle(RLCapsuleButtonStyle())
            Button("Plus tard") { next() }
                .buttonStyle(RLCapsuleButtonStyle(prominent: false))
        }
        .padding(.horizontal, 32)
        .padding(.bottom, 24)
    }

    private var pairing: some View {
        VStack(alignment: .leading, spacing: 22) {
            Spacer()
            Image(systemName: "qrcode.viewfinder")
                .font(.system(size: 34, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 76, height: 76)
                .background(RL.accentGradient, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            Text("Scanne\nton PC.").rlFont(40)
            VStack(alignment: .leading, spacing: 12) {
                step(1, "Installe et ouvre rLine sur ton PC Windows.")
                step(2, "Un QR code s'affiche dans la fenêtre.")
                step(3, "Scanne-le : la clé de chiffrement passe par là, jamais par le réseau.")
            }
            Spacer()
            Button("Scanner le QR code") { showScanner = true }
                .buttonStyle(RLCapsuleButtonStyle())
            Button("Je le ferai plus tard") { onFinish() }
                .buttonStyle(RLCapsuleButtonStyle(prominent: false))
        }
        .padding(.horizontal, 32)
        .padding(.bottom, 24)
    }

    private func step(_ n: Int, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Text("\(n)").rlFont(13).foregroundStyle(.white)
                .frame(width: 24, height: 24)
                .background(RL.cerise, in: Circle())
            Text(text).rlFont(15, .regular).foregroundStyle(.secondary)
        }
    }

    private var dots: some View {
        HStack(spacing: 8) {
            ForEach(0..<4) { i in
                Capsule()
                    .fill(i == page ? RL.cerise : Color.secondary.opacity(0.3))
                    .frame(width: i == page ? 22 : 7, height: 7)
            }
        }
        .animation(.spring(response: 0.4, dampingFraction: 0.75), value: page)
    }
}
