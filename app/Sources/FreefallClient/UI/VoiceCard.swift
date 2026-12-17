import SwiftUI

/// Silent voice feedback in the existing click-through overlay.
struct VoiceCard: View {
    let caption: BuddyModel.VoiceCaption
    let time: Double
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.accessibilityReduceTransparency) private var opaque

    private var badge: (String, Color) {
        switch caption.stage {
        case "DONE": return ("checkmark", Theme.Palette.mint)
        case "CLARIFY": return ("questionmark", Theme.Palette.canopyHi)
        case "CHECK", "STOPPED": return ("exclamationmark", Color.orange)
        case "HEARD", "PREVIEW": return ("mic.fill", Theme.Palette.lilac)
        default: return ("waveform", Color(red: 0.64, green: 0.83, blue: 1))
        }
    }

    var body: some View {
        let (symbol, tint) = badge
        let visible = caption.visible(at: time, reduce: reduce)
        let shape = RoundedRectangle(cornerRadius: 23, style: .continuous)
        HStack(spacing: 14) {
            Image(systemName: symbol)
                .font(.system(size: 19, weight: .bold))
                .foregroundStyle(tint)
                .frame(width: 40, height: 40)
                .background(tint.opacity(0.13), in: Circle())
                .overlay(Circle().stroke(tint.opacity(0.18)))
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(caption.stage).tracking(1.1).foregroundStyle(tint)
                    Spacer()
                    Text("YOCHAT").tracking(1).foregroundStyle(.white.opacity(0.65))
                }
                .font(.system(size: 10, weight: .bold))
                if !caption.heard.isEmpty {
                    Text(verbatim: caption.heard).font(.system(size: 13))
                        .foregroundStyle(.white.opacity(0.75)).lineLimit(2)
                }
                // Reserve final line breaks so the panel stays still during typing.
                (Text(verbatim: visible).foregroundColor(.white) +
                 Text(verbatim: String(caption.status.dropFirst(visible.count))).foregroundColor(.clear))
                    .font(.system(size: 17, weight: .semibold)).lineLimit(4)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 18).padding(.vertical, 14)
        .background(Theme.Palette.stratos.opacity(opaque ? 1 : 0.96), in: shape)
        .overlay(shape.stroke(.white.opacity(0.18)))
        .shadow(color: .black.opacity(0.24), radius: 12, y: 4)
        .opacity(reduce ? 1 : max(0, min(1, (caption.until - time) / 0.22)))
    }
}
