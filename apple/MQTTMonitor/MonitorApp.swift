import SwiftUI

@main
struct MQTTMonitorApp: App {
    @FocusedValue(\.focusTopicSearch) private var focusTopicSearch

    var body: some Scene {
        WindowGroup("MQTT Monitor") {
            MonitorView()
            #if os(macOS)
                .frame(minWidth: 570, minHeight: 420)
            #endif
        }
        #if os(macOS)
        .defaultSize(width: 920, height: 660)
        .windowResizability(.contentMinSize)
        #endif
        .commands {
            CommandGroup(after: .textEditing) {
                Button("Find Topics") { focusTopicSearch?() }
                    .keyboardShortcut("f")
                    .disabled(focusTopicSearch == nil)
            }
        }
    }
}

extension FocusedValues {
    @Entry var focusTopicSearch: (() -> Void)?
}

enum WorkspaceAppearance: String, CaseIterable {
    case dark = "Dark"
    case light = "Light"
    case system = "System"

    var scheme: ColorScheme? {
        switch self {
        case .dark: .dark
        case .light: .light
        case .system: nil
        }
    }
}

enum InspectorSection: String, CaseIterable {
    case detail = "Message Detail"
    case history = "History"
    case publish = "Publish"
    case shortcuts = "Shortcuts"

    var icon: String {
        switch self {
        case .detail: "info.circle"
        case .history: "clock.arrow.circlepath"
        case .publish: "paperplane.fill"
        case .shortcuts: "bolt.fill"
        }
    }
}

struct MonitorView: View {
    @State private var model = MonitorModel()
    @State private var dashboard = DashboardModel()
    @AppStorage("workspaceAppearance") private var appearance = WorkspaceAppearance.dark
    @AppStorage("inspectorSplit") private var split = 0.5
    @State private var reviewingDashboard = false
    @State private var showingSettings = false
    @State private var confirmingClear = false
    @State private var compactInspector = false
    @State private var openSections: Set<InspectorSection> = [.detail]
    @Environment(\.colorScheme) private var systemScheme

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < 670
            VStack(spacing: 0) {
                if reviewingDashboard {
                    DashboardView(model: dashboard, monitor: model) { reviewingDashboard = false }
                } else {
                    WorkspaceToolbar(model: model, compact: compact,
                                     clear: { confirmingClear = true },
                                     dashboard: { reviewingDashboard = true },
                                     settings: { showingSettings = true })
                    Divider()
                    if compact {
                        if compactInspector { inspector } else { topics }
                        Picker("Workspace pane", selection: $compactInspector) {
                            Label("Topics", systemImage: "list.bullet.indent").tag(false)
                            Label("Inspector", systemImage: "info.circle").tag(true)
                        }
                        .pickerStyle(.segmented)
                        .padding(8)
                    } else {
                        WorkspaceSplit(width: geometry.size.width, fraction: $split) {
                            topics
                        } second: {
                            inspector
                        }
                    }
                }
                Divider()
                MonitorStatusBar(model: model)
            }
        }
        .background { palette.background.ignoresSafeArea() }
        .environment(\.workspacePalette, palette)
        .tint(palette.accent)
        .preferredColorScheme(appearance.scheme)
        .sheet(isPresented: $showingSettings) {
            WorkspaceSettings(model: model, appearance: $appearance)
                .preferredColorScheme(appearance.scheme)
        }
        .confirmationDialog("Clear the topic tree and local message history?", isPresented: $confirmingClear) {
            Button("Clear Topics", role: .destructive) { Task { await model.clearTopics() } }
        } message: { Text("Incoming messages will populate the tree again.") }
        .alert("MQTT Monitor", isPresented: Binding(get: { model.error != nil }, set: { if !$0 { model.error = nil } })) {
            Button("OK") { model.error = nil }
        } message: { Text(model.error ?? "") }
        .task {
            if ProcessInfo.processInfo.environment["MQTT_MONITOR_AUTO_CONNECT"] == "1", !model.connectionActive {
                model.connect()
            }
            while !Task.isCancelled {
                await model.refresh(showHistory: !reviewingDashboard && openSections.contains(.history))
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    private var palette: WorkspacePalette {
        WorkspacePalette(dark: (appearance.scheme ?? systemScheme) == .dark)
    }

    private var topics: some View {
        TopicTreeView(model: model) { topic in
            model.select(topic)
            openSections.insert(.detail)
            compactInspector = true
        } connect: {
            model.connect()
        }
    }

    private var inspector: some View {
        InspectorWorkspace(model: model, openSections: $openSections) { detail in
            dashboard.preparePin(broker: model.broker, message: detail)
            reviewingDashboard = true
        }
    }
}

struct WorkspaceSplit<First: View, Second: View>: View {
    @Environment(\.workspacePalette) private var palette
    let width: CGFloat
    @Binding var fraction: Double
    @ViewBuilder let first: First
    @ViewBuilder let second: Second
    @GestureState private var translation: CGFloat = 0

    var body: some View {
        HStack(spacing: 0) {
            first.frame(width: paneWidth(width * fraction + translation))
            Rectangle()
                .fill(palette.border)
                .frame(width: 1)
                .overlay {
                    Capsule()
                        .fill(palette.secondary.opacity(0.35))
                        .frame(width: 4, height: 40)
                        .frame(width: 11)
                        .contentShape(Rectangle())
                        .gesture(DragGesture(minimumDistance: 1)
                            .updating($translation) { drag, value, _ in value = drag.translation.width }
                            .onEnded { drag in resize(drag.translation.width) })
                        .accessibilityLabel("Resize topic and inspector panes")
                        .accessibilityAdjustableAction {
                            switch $0 {
                            case .increment: resize(24)
                            case .decrement: resize(-24)
                            @unknown default: break
                            }
                        }
                }
                .zIndex(1)
            second.frame(maxWidth: .infinity)
        }
    }

    private func paneWidth(_ proposed: CGFloat) -> CGFloat {
        min(max(245, proposed), width - 260)
    }

    private func resize(_ delta: CGFloat) {
        fraction = paneWidth(width * fraction + delta) / width
    }
}
