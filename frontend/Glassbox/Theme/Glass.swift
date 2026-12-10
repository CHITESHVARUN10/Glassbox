import SwiftUI

/// The window backdrop: a deep gradient with soft glows, which gives the Liquid Glass surfaces
/// something to refract.
struct GlassBackdrop: View {
    let theme: Theme

    var body: some View {
        ZStack {
            LinearGradient(
                colors: [theme.backgroundTop, theme.backgroundBottom],
                startPoint: .top,
                endPoint: .bottom
            )
            GeometryReader { proxy in
                let size = proxy.size
                Circle()
                    .fill(theme.glowPrimary)
                    .frame(width: size.width * 0.55)
                    .blur(radius: 140)
                    .position(x: size.width * 0.18, y: size.height * 0.12)
                Circle()
                    .fill(theme.glowSecondary)
                    .frame(width: size.width * 0.5)
                    .blur(radius: 160)
                    .position(x: size.width * 0.88, y: size.height * 0.92)
            }
        }
        .ignoresSafeArea()
        .animation(.easeInOut(duration: 0.4), value: theme.id)
    }
}

extension View {
    /// A rounded Liquid Glass panel.
    func glassPanel(cornerRadius: CGFloat = 20) -> some View {
        glassEffect(.regular, in: .rect(cornerRadius: cornerRadius))
    }
}
