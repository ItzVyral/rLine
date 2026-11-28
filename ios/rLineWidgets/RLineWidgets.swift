//  RLineWidgets.swift — Live Activity (écran verrouillé + Dynamic Island) et contrôle du Centre de contrôle.

import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct RLineWidgetsBundle: WidgetBundle {
    var body: some Widget {
        RLineLiveActivity()
        if #available(iOS 18.0, *) {
            RLineMicControl()
        }
    }
}

// MARK: - Live Activity

struct RLineLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: RLineActivityAttributes.self) { ctx in
            LockScreenView(state: ctx.state, startedAt: ctx.attributes.startedAt)
                .activityBackgroundTint(RL.dark.opacity(0.85))
                .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { ctx in
            let s = ctx.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    HStack(spacing: 8) {
                        RLGlyph().frame(width: 26, height: 26)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(s.pcName).rlFont(14).lineLimit(1)
                            Text(statusText(s)).rlFont(11, .regular).foregroundStyle(.secondary)
                        }
                    }
                    .padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    if s.isConnected {
                        Text("\(s.latencyMs) ms").rlFont(15).monospacedDigit().padding(.trailing, 4)
                    }
                }
                DynamicIslandExpandedRegion(.bottom) {
                    HStack(spacing: 10) {
                        Button(intent: ToggleMuteIntent()) {
                            Label(s.isMuted ? "Rétablir" : "Couper", systemImage: s.isMuted ? "mic.fill" : "mic.slash.fill")
                                .rlFont(13)
                                .frame(maxWidth: .infinity)
                        }
                        .tint(s.isMuted ? RL.cerise : .gray)
                        Button(intent: StopMicIntent()) {
                            Label("Arrêter", systemImage: "stop.fill").rlFont(13).frame(maxWidth: .infinity)
                        }
                        .tint(.gray)
                    }
                    .padding(.top, 6)
                }
            } compactLeading: {
                RLGlyph(color: .white, bar: s.isMuted ? .gray : RL.cerise).frame(width: 18, height: 18)
            } compactTrailing: {
                if s.isMuted {
                    Image(systemName: "mic.slash.fill").foregroundStyle(.gray)
                } else if s.isConnected {
                    Text("\(s.latencyMs)ms").rlFont(11).monospacedDigit().foregroundStyle(RL.cerise)
                } else {
                    Image(systemName: "antenna.radiowaves.left.and.right").foregroundStyle(.orange)
                }
            } minimal: {
                RLGlyph(color: .white, bar: s.isMuted ? .gray : RL.cerise).frame(width: 16, height: 16)
            }
            .keylineTint(RL.cerise)
        }
    }
}

private func statusText(_ s: RLineActivityAttributes.ContentState) -> String {
    if !s.isConnected { return "Recherche du PC…" }
    return s.isMuted ? "Micro coupé · \(s.transport)" : "En direct · \(s.transport)"
}

struct LockScreenView: View {
    let state: RLineActivityAttributes.ContentState
    let startedAt: Date

    var body: some View {
        HStack(spacing: 14) {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(LinearGradient(colors: [Color(red: 0.15, green: 0.01, blue: 0.03), RL.velvet], startPoint: .top, endPoint: .bottom))
                .frame(width: 48, height: 48)
                .overlay(RLGlyph(color: .white).padding(12))
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    (Text("r").foregroundStyle(RL.cerise) + Text("Line")).rlFont(15)
                    Text("→ \(state.pcName)").rlFont(15).lineLimit(1)
                }
                Text(statusText(state)).rlFont(12, .regular).foregroundStyle(.secondary)
                Text(startedAt, style: .timer).rlFont(12, .regular).foregroundStyle(.secondary).monospacedDigit()
            }
            Spacer(minLength: 0)
            Button(intent: ToggleMuteIntent()) {
                Image(systemName: state.isMuted ? "mic.slash.fill" : "mic.fill")
                    .font(.system(size: 18, weight: .semibold))
                    .frame(width: 44, height: 44)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.white)
            .background(state.isMuted ? Color.gray.opacity(0.4) : RL.cerise, in: Circle())
        }
        .padding(16)
        .foregroundStyle(.white)
    }
}

// MARK: - Contrôle (Centre de contrôle / écran verrouillé, iOS 18)

@available(iOS 18.0, *)
struct RLineMicControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "com.rline.mic.control") {
            ControlWidgetButton(action: ToggleMicIntent()) {
                Label("rLine", systemImage: "mic.fill")
            }
        }
        .displayName("Micro rLine")
        .description("Active ou coupe le micro rLine.")
    }
}
