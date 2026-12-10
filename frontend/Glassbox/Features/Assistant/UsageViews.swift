import GlassboxCore
import SwiftUI

/// The active agent's plan usage as two nested rings (outer: 5-hour window, inner: weekly).
/// Click for every agent's limits and when they reset.
struct UsageButton: View {
    let center: AgentCenter
    let provider: AgentProvider
    @State private var showsDetails = false

    var body: some View {
        let windows = center.rateLimits[provider] ?? []
        if !windows.isEmpty {
            Button {
                showsDetails.toggle()
            } label: {
                HStack(spacing: 5) {
                    UsageRings(windows: windows)
                        .frame(width: 15, height: 15)
                    if let tightest = windows.max(by: { $0.usedPercent < $1.usedPercent }) {
                        Text("\(Int(tightest.clampedPercent.rounded()))%")
                            .font(.caption2.weight(.semibold).monospacedDigit())
                            .foregroundStyle(tightest.clampedPercent >= 70 ? tightest.tone : .secondary)
                    }
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
                .background(.primary.opacity(showsDetails ? 0.1 : 0.05), in: .capsule)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .help(windows.map(\.summary).joined(separator: "\n"))
            .popover(isPresented: $showsDetails, arrowEdge: .bottom) {
                UsageDetails(center: center, active: provider)
            }
        }
    }
}

/// Concentric progress rings, outermost first.
struct UsageRings: View {
    let windows: [RateLimitWindow]
    var lineWidth: CGFloat = 2.2

    var body: some View {
        ZStack {
            ForEach(Array(windows.prefix(3).enumerated()), id: \.offset) { index, window in
                let inset = CGFloat(index) * (lineWidth + 1.4)
                ZStack {
                    Circle().stroke(.primary.opacity(0.13), lineWidth: lineWidth)
                    Circle()
                        .trim(from: 0, to: window.clampedPercent / 100)
                        .stroke(window.tone, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                }
                .padding(inset + lineWidth / 2)
            }
        }
        .animation(.smooth, value: windows.map(\.usedPercent))
    }
}

/// Popover: each agent's windows with a bar, the percentage and the reset time.
private struct UsageDetails: View {
    let center: AgentCenter
    let active: AgentProvider

    private var providers: [AgentProvider] {
        let known = AgentProvider.allCases.filter { !(center.rateLimits[$0] ?? []).isEmpty }
        return known.sorted { lhs, _ in lhs == active }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Plan Usage")
                .font(.headline)
            ForEach(providers, id: \.self) { provider in
                let windows = center.rateLimits[provider] ?? []
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 8) {
                        UsageRings(windows: windows, lineWidth: 3)
                            .frame(width: 26, height: 26)
                        Label(provider.displayName, systemImage: provider.symbolName)
                            .font(.callout.weight(.semibold))
                            .foregroundStyle(provider.tint)
                    }
                    ForEach(windows, id: \.label) { window in
                        UsageWindowRow(window: window)
                    }
                }
                if provider != providers.last {
                    Divider()
                }
            }
            Text("Limits update whenever an agent reports them. Usage for an agent appears after you chat with it.")
                .font(.caption)
                .foregroundStyle(.tertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(width: 300)
    }
}

private struct UsageWindowRow: View {
    let window: RateLimitWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline) {
                Text(window.title)
                    .font(.callout)
                Spacer()
                Text("\(Int(window.clampedPercent.rounded()))% used")
                    .font(.callout.monospacedDigit().weight(.medium))
                    .foregroundStyle(window.clampedPercent >= 70 ? window.tone : .primary)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(.primary.opacity(0.1))
                    Capsule()
                        .fill(LinearGradient(colors: [window.tone.opacity(0.75), window.tone], startPoint: .leading, endPoint: .trailing))
                        .frame(width: max(6, proxy.size.width * window.clampedPercent / 100))
                }
            }
            .frame(height: 6)
            if let reset = window.resetDate {
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    Text(resetText(reset, now: context.date))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func resetText(_ reset: Date, now: Date) -> String {
        guard reset > now else { return "Resets any moment" }
        let remaining = Duration.seconds(reset.timeIntervalSince(now))
        let span = remaining.formatted(.units(allowed: [.days, .hours, .minutes], width: .abbreviated, maximumUnitCount: 2))
        let sameDay = Calendar.current.isDate(reset, inSameDayAs: now)
        let when = sameDay ? reset.formatted(date: .omitted, time: .shortened)
            : reset.formatted(.dateTime.weekday(.abbreviated).hour().minute())
        return "Resets in \(span) · \(when)"
    }
}

extension RateLimitWindow {
    var clampedPercent: Double { min(max(usedPercent, 0), 100) }

    var tone: Color {
        clampedPercent >= 90 ? .red : clampedPercent >= 70 ? .orange : .green
    }

    var title: String {
        switch label {
        case "5-hour": "5-hour window"
        case "Weekly": "This week"
        default: label
        }
    }

    var summary: String {
        var text = "\(title): \(Int(clampedPercent.rounded()))% used"
        if let reset = resetDate {
            text += ", resets \(reset.formatted(.relative(presentation: .named)))"
        }
        return text
    }
}
