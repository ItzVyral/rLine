//  RLineApp.swift — point d'entrée. voici rLine.

import SwiftUI

@main
struct RLineApp: App {
    @State private var model = AppModel()
    @AppStorage("onboardingDone") private var onboardingDone = false

    var body: some Scene {
        WindowGroup {
            Group {
                if onboardingDone {
                    MainView()
                        .transition(.opacity.combined(with: .scale(scale: 1.02)))
                } else {
                    OnboardingView { withAnimation(.smooth(duration: 0.6)) { onboardingDone = true } }
                        .transition(.opacity)
                }
            }
            .environment(model)
            .tint(RL.cerise)
            .preferredColorScheme(model.appearance.colorScheme)
            .onOpenURL { model.handle(url: $0) }
            .task { if onboardingDone { model.prepareNetwork() } }
        }
    }
}

extension AppearanceMode {
    var colorScheme: ColorScheme? {
        switch self {
        case .dark: .dark
        case .light: .light
        case .system: nil
        }
    }
}
