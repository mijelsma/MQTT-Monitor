import SwiftUI

struct WorkspacePalette: Sendable {
    let dark: Bool

    var background: Color { color(0x09090B, 0xF9FAFC) }
    var surface: Color { color(0x18181B, 0xFFFFFF) }
    var control: Color { color(0x1C1C20, 0xEFF1F5) }
    var border: Color { color(0x2E2E33, 0xDCE0E8) }
    var secondary: Color { color(0xAEAEB8, 0x565D6C) }
    var muted: Color { color(0x9494A2, 0x62697A) }
    var accent: Color { color(0x66A9FF, 0x145FC0) }
    var selection: Color { color(0x162947, 0xE2EEFE) }
    var success: Color { color(0x4ADE80, 0x14753E) }

    private func color(_ darkValue: UInt32, _ lightValue: UInt32) -> Color {
        let rgb = dark ? darkValue : lightValue
        return Color(red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
                     blue: Double(rgb & 255) / 255)
    }
}

extension EnvironmentValues {
    @Entry var workspacePalette = WorkspacePalette(dark: true)
}

enum WorkspaceMetrics {
    #if os(macOS)
    static let action: CGFloat = 34
    static let row: CGFloat = 35
    static let header: CGFloat = 40
    #else
    static let action: CGFloat = 44
    static let row: CGFloat = 44
    static let header: CGFloat = 44
    #endif
}

struct WorkspaceSurface: ViewModifier {
    @Environment(\.workspacePalette) private var palette
    var radius: CGFloat = 9

    func body(content: Content) -> some View {
        content
            .background(palette.surface, in: RoundedRectangle(cornerRadius: radius))
            .overlay { RoundedRectangle(cornerRadius: radius).strokeBorder(palette.border, lineWidth: 0.75) }
    }
}

struct WorkspaceIconButton: View {
    @Environment(\.workspacePalette) private var palette
    var title: String
    var symbol: String
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .semibold))
                .frame(width: WorkspaceMetrics.action, height: WorkspaceMetrics.action)
                .background(palette.control, in: RoundedRectangle(cornerRadius: 9))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .help(title)
    }
}

struct WorkspaceEmptyState: View {
    @Environment(\.workspacePalette) private var palette
    let icon: String
    let title: String
    let message: String

    var body: some View {
        VStack(spacing: 7) {
            Image(systemName: icon)
                .font(.system(size: 20, weight: .medium))
                .frame(width: 52, height: 52)
                .background(palette.accent.opacity(0.08), in: Circle())
                .padding(.bottom, 6)
                .accessibilityHidden(true)
            Text(title).font(.callout.weight(.medium))
            Text(message).font(.caption).foregroundStyle(palette.muted)
        }
        .foregroundStyle(palette.secondary)
        .multilineTextAlignment(.center)
        .frame(maxWidth: 260)
        .padding(20)
        .frame(maxWidth: .infinity)
    }
}

extension ConnectionState {
    var title: String {
        switch self {
        case .connecting: "Connecting"
        case .subscribing: "Subscribing"
        case .connected: "Connected"
        case .retrying: "Reconnecting"
        case .disconnected: "Disconnected"
        case .failed: "Connection failed"
        }
    }

    func color(_ palette: WorkspacePalette) -> Color {
        switch self {
        case .connected: palette.success
        case .connecting, .subscribing, .retrying: .orange
        case .failed: .red
        case .disconnected: palette.secondary
        }
    }
}
