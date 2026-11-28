//  PairingScannerSheet.swift — scanner de QR code (AVCaptureMetadataOutput) + collage du lien en secours.

import AVFoundation
import SwiftUI

struct PairingScannerSheet: View {
    var onPaired: (PairingLink) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var error: String?
    @State private var pasted = ""

    var body: some View {
        NavigationStack {
            ZStack {
                RL.dark.ignoresSafeArea()
                QRScannerView { code in
                    if let link = PairingLink(string: code) {
                        onPaired(link)
                    } else {
                        error = "Ce QR code n'est pas un code rLine."
                        Haptics.warning()
                    }
                }
                .ignoresSafeArea()

                // Viseur
                RoundedRectangle(cornerRadius: 36, style: .continuous)
                    .strokeBorder(RL.cerise, lineWidth: 3)
                    .frame(width: 250, height: 250)
                    .shadow(color: RL.cerise.opacity(0.6), radius: 20)

                VStack {
                    Spacer()
                    VStack(spacing: 12) {
                        Text(error ?? "Vise le QR code affiché par rLine sur ton PC")
                            .rlFont(15)
                            .multilineTextAlignment(.center)
                            .foregroundStyle(error == nil ? Color.white : RL.cerise)
                        HStack {
                            TextField("ou colle le lien rline://…", text: $pasted)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .rlFont(13, .regular)
                            Button("OK") {
                                if let link = PairingLink(string: pasted) { onPaired(link) } else { error = "Lien invalide." }
                            }
                            .rlFont(14)
                            .disabled(pasted.isEmpty)
                        }
                        .padding(12)
                        .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                    }
                    .padding(20)
                    .glassCard(radius: 28)
                    .padding(20)
                }
            }
            .navigationTitle("Appairer un PC")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Annuler") { dismiss() } }
            }
        }
        .preferredColorScheme(.dark)
    }
}

/// Aperçu caméra + détection QR.
struct QRScannerView: UIViewRepresentable {
    var onCode: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onCode: onCode) }

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        context.coordinator.configure(view)
        return view
    }

    func updateUIView(_ uiView: PreviewView, context: Context) {}

    static func dismantleUIView(_ uiView: PreviewView, coordinator: Coordinator) {
        coordinator.session.stopRunning()
    }

    final class PreviewView: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var previewLayer: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }

    final class Coordinator: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        let session = AVCaptureSession()
        let onCode: (String) -> Void
        private var lastCode: String?

        init(onCode: @escaping (String) -> Void) { self.onCode = onCode }

        func configure(_ view: PreviewView) {
            view.previewLayer.session = session
            view.previewLayer.videoGravity = .resizeAspectFill
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                guard granted, let self else { return }
                DispatchQueue.global(qos: .userInitiated).async { self.setup() }
            }
        }

        private func setup() {
            guard let device = AVCaptureDevice.default(for: .video),
                  let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return }
            session.beginConfiguration()
            session.addInput(input)
            let output = AVCaptureMetadataOutput()
            if session.canAddOutput(output) {
                session.addOutput(output)
                output.setMetadataObjectsDelegate(self, queue: .main)
                output.metadataObjectTypes = [.qr]
            }
            session.commitConfiguration()
            session.startRunning()
        }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
            guard let code = (objects.first as? AVMetadataMachineReadableCodeObject)?.stringValue, code != lastCode else { return }
            lastCode = code
            onCode(code)
        }
    }
}
