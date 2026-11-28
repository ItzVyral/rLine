//  Theme.swift — identité visuelle rLine (partagé app + widgets).
//  Couleurs : cerise #E5202D, velvet #A3141C, blanc, dark blue #0B0B10.
//  Police : Google Sans Code Medium, letter-spacing -0,04 em.

import SwiftUI

enum RL {
    // MARK: Couleurs
    static let cerise = Color(red: 0xE5 / 255, green: 0x20 / 255, blue: 0x2D / 255)
    static let velvet = Color(red: 0xA3 / 255, green: 0x14 / 255, blue: 0x1C / 255)
    static let white = Color.white
    static let dark = Color(red: 0x0B / 255, green: 0x0B / 255, blue: 0x10 / 255)
    static let card = Color(red: 0x1B / 255, green: 0x1B / 255, blue: 0x21 / 255)

    static let accentGradient = LinearGradient(colors: [cerise, velvet], startPoint: .topLeading, endPoint: .bottomTrailing)

    // MARK: Typographie
    enum Weight: String {
        case regular = "GoogleSansCode-Regular"
        case medium = "GoogleSansCode-Medium"
        case semibold = "GoogleSansCode-SemiBold"
    }

    /// Police de la charte, avec relativeTo pour respecter Dynamic Type.
    static func font(_ size: CGFloat, _ weight: Weight = .medium, relativeTo style: Font.TextStyle = .body) -> Font {
        .custom(weight.rawValue, size: size, relativeTo: style)
    }

    /// Letter-spacing -4 % de la taille.
    static func tracking(_ size: CGFloat) -> CGFloat { -0.04 * size }
}

extension View {
    /// Applique la police de la charte et son interlettrage.
    func rlFont(_ size: CGFloat, _ weight: RL.Weight = .medium, relativeTo style: Font.TextStyle = .body) -> some View {
        font(RL.font(size, weight, relativeTo: style)).tracking(RL.tracking(size))
    }
}

/// Mot-symbole « rLine » ; `ceriseR` = version alternative avec le r en cerise.
struct RLLogo: View {
    var size: CGFloat = 28
    var ceriseR: Bool = true
    var body: some View {
        (Text("r").foregroundStyle(ceriseR ? RL.cerise : .primary) + Text("Line").foregroundStyle(.primary))
            .font(RL.font(size, .medium))
            .tracking(RL.tracking(size))
            .accessibilityLabel("rLine")
    }
}

/// Glyphe de l'icône : « r » à empattements + petite barre rouge.
struct RLGlyph: View {
    var color: Color = .white
    var bar: Color = RL.cerise
    var body: some View {
        GeometryReader { geo in
            let s = min(geo.size.width, geo.size.height)
            ZStack(alignment: .topLeading) {
                RGlyphShape().fill(color)
                Rectangle().fill(bar)
                    .frame(width: s * 0.16, height: s * 0.53)
                    .offset(x: s * 0.84, y: s * 0.46)
            }
            .frame(width: s, height: s)
        }
        .aspectRatio(1, contentMode: .fit)
    }
}

/// Tracé du « r » (extrait de la planche design, normalisé sur 1×1).
struct RGlyphShape: Shape {
    func path(in rect: CGRect) -> Path {
        // Coordonnées d'origine : boîte x 1304.81…1359.97, y 132.46…186.42 (≈ 55×54)
        let ox = 1304.81, oy = 132.464, s = 55.16
        func p(_ x: Double, _ y: Double) -> CGPoint {
            CGPoint(x: rect.minX + (x - ox) / s * rect.width, y: rect.minY + (y - oy) / s * rect.height)
        }
        func box(_ x0: Double, _ y0: Double, _ x1: Double, _ y1: Double) -> CGRect {
            let a = p(x0, y0), b = p(x1, y1)
            return CGRect(x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y)
        }
        var path = Path()
        // Fût + épaule
        path.move(to: p(1317.36, 183.42))
        path.addLine(to: p(1317.36, 134.064))
        path.addLine(to: p(1325.36, 134.064))
        path.addLine(to: p(1325.36, 144.915))
        path.addLine(to: p(1325.81, 144.915))
        path.addCurve(to: p(1332.56, 135.714), control1: p(1327.41, 140.948), control2: p(1329.66, 137.881))
        path.addCurve(to: p(1342.56, 132.464), control1: p(1335.49, 133.547), control2: p(1338.83, 132.464))
        path.addCurve(to: p(1349.66, 134.064), control1: p(1345.26, 132.464), control2: p(1347.63, 132.997))
        path.addCurve(to: p(1355.51, 139.065), control1: p(1351.73, 135.098), control2: p(1353.68, 136.764))
        path.addLine(to: p(1348.96, 146.366))
        path.addCurve(to: p(1344.26, 142.365), control1: p(1347.43, 144.499), control2: p(1345.86, 143.165))
        path.addCurve(to: p(1338.76, 141.165), control1: p(1342.66, 141.565), control2: p(1340.83, 141.165))
        path.addCurve(to: p(1329.51, 145.966), control1: p(1334.83, 141.165), control2: p(1331.74, 142.765))
        path.addCurve(to: p(1326.16, 159.117), control1: p(1327.28, 149.133), control2: p(1326.16, 153.516))
        path.addLine(to: p(1326.16, 183.42))
        path.closeSubpath()
        // Empattement bas
        path.addRect(box(1304.81, 179.07, 1343.16, 186.421))
        // Empattement haut
        path.addRect(box(1305.81, 134.064, 1321.61, 141.415))
        return path
    }
}

/// Fond signature : dégradé radial noir → velvet, plus intense quand le micro est actif.
struct RLBackground: View {
    var intensity: Double = 0.4
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        ZStack {
            (scheme == .dark ? RL.dark : Color(red: 0.98, green: 0.96, blue: 0.96))
            RadialGradient(
                colors: [RL.cerise.opacity(0.55 * intensity), RL.velvet.opacity(0.35 * intensity), .clear],
                center: UnitPoint(x: 0.5, y: 1.08),
                startRadius: 10,
                endRadius: 560
            )
            RadialGradient(
                colors: [RL.velvet.opacity(scheme == .dark ? 0.25 : 0.10), .clear],
                center: UnitPoint(x: 0.95, y: -0.05),
                startRadius: 0,
                endRadius: 380
            )
        }
        .ignoresSafeArea()
        .animation(.easeInOut(duration: 0.8), value: intensity)
    }
}

/// Carte translucide : Liquid Glass sur iOS 26+, matériau sinon.
struct GlassCard: ViewModifier {
    var radius: CGFloat = 28
    func body(content: Content) -> some View {
        if #available(iOS 26.0, *) {
            content.glassEffect(.regular, in: .rect(cornerRadius: radius))
        } else {
            content
                .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(.white.opacity(0.08), lineWidth: 1)
                )
        }
    }
}

extension View {
    func glassCard(radius: CGFloat = 28) -> some View { modifier(GlassCard(radius: radius)) }
}

/// Bouton capsule de la charte.
struct RLCapsuleButtonStyle: ButtonStyle {
    var prominent = true
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .rlFont(16)
            .foregroundStyle(prominent ? .white : .primary)
            .padding(.horizontal, 24)
            .padding(.vertical, 15)
            .frame(maxWidth: .infinity)
            .background {
                if prominent {
                    Capsule().fill(RL.accentGradient)
                        .shadow(color: RL.cerise.opacity(0.45), radius: 18, y: 8)
                } else {
                    Capsule().fill(.white.opacity(0.08))
                }
            }
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .animation(.spring(response: 0.3, dampingFraction: 0.7), value: configuration.isPressed)
    }
}
