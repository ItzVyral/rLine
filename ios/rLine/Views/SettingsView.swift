//  SettingsView.swift — gain, réduction de bruit, choix du micro, qualité, PC appairés.

import SwiftUI

struct SettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var showScanner = false
    @State private var manualHost = ""

    var body: some View {
        @Bindable var model = model
        NavigationStack {
            ZStack {
                RLBackground(intensity: 0.25)
                ScrollView {
                    VStack(spacing: 16) {
                        section("Micro") {
                            VStack(alignment: .leading, spacing: 10) {
                                HStack {
                                    Text("Gain").rlFont(15)
                                    Spacer()
                                    Text(String(format: "%+.1f dB", model.gainDB)).rlFont(15).monospacedDigit().foregroundStyle(.secondary)
                                }
                                Slider(value: $model.gainDB, in: -12...18, step: 0.5)
                            }
                            Divider().opacity(0.4)
                            Toggle(isOn: $model.noiseReduction) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text("Réduction de bruit").rlFont(15)
                                    Text("Traitement voix d'Apple (bruit + écho)").rlFont(12, .regular).foregroundStyle(.secondary)
                                }
                            }
                            Divider().opacity(0.4)
                            VStack(alignment: .leading, spacing: 10) {
                                Text("Micro utilisé").rlFont(15)
                                Picker("Micro", selection: $model.micPosition) {
                                    ForEach(MicPosition.allCases) { Text($0.label).tag($0) }
                                }
                                .pickerStyle(.segmented)
                            }
                        }

                        section("Qualité") {
                            VStack(alignment: .leading, spacing: 10) {
                                Text("Débit Opus").rlFont(15)
                                Picker("Débit", selection: $model.bitrate) {
                                    Text("32 kb/s").tag(32_000)
                                    Text("64 kb/s").tag(64_000)
                                    Text("96 kb/s").tag(96_000)
                                    Text("128 kb/s").tag(128_000)
                                }
                                .pickerStyle(.segmented)
                                Text("Codec actif : \(model.codec == "opus" ? "Opus (natif iOS)" : "PCM 16 bits")")
                                    .rlFont(12, .regular).foregroundStyle(.secondary)
                            }
                        }

                        section("PC appairés") {
                            if model.pcs.isEmpty {
                                Text("Aucun PC. Scanne le QR code affiché par rLine sur Windows.")
                                    .rlFont(14, .regular).foregroundStyle(.secondary)
                            }
                            ForEach(model.pcs) { pc in
                                HStack {
                                    Image(systemName: pc.id == model.selectedPC?.id ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(pc.id == model.selectedPC?.id ? RL.cerise : .secondary)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(pc.name).rlFont(15)
                                        Text((pc.manualHost.map { [$0] } ?? pc.hosts).joined(separator: " · "))
                                            .rlFont(11, .regular).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                    Spacer()
                                    Button(role: .destructive) { model.remove(pc) } label: {
                                        Image(systemName: "trash").foregroundStyle(.secondary)
                                    }
                                    .buttonStyle(.plain)
                                }
                                .contentShape(Rectangle())
                                .onTapGesture { Haptics.tap(); model.select(pc) }
                            }
                            Button { showScanner = true } label: {
                                Label("Appairer un PC", systemImage: "qrcode.viewfinder").rlFont(15)
                            }
                            .buttonStyle(RLCapsuleButtonStyle())
                        }

                        if let pc = model.selectedPC {
                            section("Connexion manuelle (secours)") {
                                Text("Si la découverte automatique échoue, saisis l'IP du PC (affichée sous son QR code).")
                                    .rlFont(12, .regular).foregroundStyle(.secondary)
                                HStack {
                                    TextField("192.168.1.20", text: $manualHost)
                                        .keyboardType(.numbersAndPunctuation)
                                        .textInputAutocapitalization(.never)
                                        .autocorrectionDisabled()
                                        .rlFont(15)
                                        .padding(12)
                                        .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                                    Button("OK") {
                                        model.setManualHost(manualHost, for: pc)
                                        Haptics.success()
                                    }
                                    .rlFont(15)
                                }
                                .onAppear { manualHost = pc.manualHost ?? "" }
                            }
                        }

                        section("Apparence") {
                            Picker("Apparence", selection: $model.appearance) {
                                ForEach(AppearanceMode.allCases) { Text($0.label).tag($0) }
                            }
                            .pickerStyle(.segmented)
                        }

                        VStack(spacing: 6) {
                            RLLogo(size: 22)
                            Text("Version \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0")")
                                .rlFont(12, .regular).foregroundStyle(.secondary)
                        }
                        .padding(.top, 8)
                    }
                    .padding(20)
                }
            }
            .navigationTitle("Réglages")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("OK") { dismiss() }.rlFont(16) }
            }
            .sheet(isPresented: $showScanner) {
                PairingScannerSheet { link in
                    model.pair(with: link)
                    showScanner = false
                }
            }
        }
    }

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title.lowercased()).rlFont(13).foregroundStyle(RL.cerise)
            VStack(alignment: .leading, spacing: 14) { content() }
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
                .glassCard(radius: 24)
        }
    }
}
