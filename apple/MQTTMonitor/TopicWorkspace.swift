import SwiftUI

struct WorkspaceToolbar: View {
    @Environment(\.workspacePalette) private var palette
    @FocusState private var searchFocused: Bool
    @Bindable var model: MonitorModel
    let compact: Bool
    let clear: () -> Void
    let dashboard: () -> Void
    let settings: () -> Void

    var body: some View {
        VStack(spacing: 8) {
            if compact {
                HStack { search; treeActions }
                HStack { brokerMenu; Spacer(); connectionActions }
            } else {
                HStack(spacing: 7) {
                    search
                    treeActions
                    Spacer(minLength: 4)
                    brokerMenu
                    connectionActions
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 12)
        .focusedSceneValue(\.focusTopicSearch, { searchFocused = true })
    }

    private var search: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(palette.muted)
            TextField("Search…", text: $model.query)
                .textFieldStyle(.plain)
                .autocorrectionDisabled()
                .focused($searchFocused)
                .accessibilityLabel("Search topics and payload previews")
                .accessibilityIdentifier("topic-search")
            if !model.query.isEmpty {
                Button { model.query = "" } label: { Image(systemName: "xmark.circle.fill") }
                    .buttonStyle(.plain)
                    .foregroundStyle(palette.muted)
                    .accessibilityLabel("Clear search")
            }
            Divider().frame(height: 17)
            Menu {
                Picker("Match words", selection: $model.matchMode) {
                    Text("All words").tag(MatchMode.allWords)
                    Text("Any word").tag(MatchMode.anyWord)
                }
            } label: {
                if compact {
                    Image(systemName: "line.3.horizontal.decrease")
                } else {
                    Text(model.matchMode == .allWords ? "All words" : "Any word")
                }
            }
            .fixedSize()
            .accessibilityLabel("Search match mode")
            Divider().frame(height: 17)
            Menu {
                Picker("Search in", selection: $model.scope) {
                    Text("Topic").tag(SearchScope.topic)
                    Text("Payload preview").tag(SearchScope.payloadPreview)
                    Text("Topic and preview").tag(SearchScope.both)
                }
            } label: {
                Text(scopeTitle)
            }
            .fixedSize()
            .accessibilityLabel("Search scope")
        }
        .font(.system(size: 12))
        .padding(.horizontal, 10)
        .frame(height: WorkspaceMetrics.header)
        .modifier(WorkspaceSurface(radius: 11))
        .frame(maxWidth: 500)
    }

    private var scopeTitle: String {
        switch model.scope {
        case .topic: "Topic"
        case .payloadPreview: "Preview"
        case .both: "Both"
        }
    }

    private var treeActions: some View {
        HStack(spacing: 4) {
            Menu {
                Button("Expand All", systemImage: "arrow.down.right.and.arrow.up.left") { model.setExpanded(true) }
                Button("Collapse All", systemImage: "arrow.up.left.and.arrow.down.right") { model.setExpanded(false) }
            } label: {
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 12, weight: .semibold))
            }
            .fixedSize()
            .disabled(model.isFiltering)
            .accessibilityLabel("Expand or collapse topics")

            WorkspaceIconButton(title: "Clear topics", symbol: "trash", action: clear)
                .disabled(model.snapshot?.received ?? 0 == 0)
        }
    }

    private var brokerMenu: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(model.connection.color(palette))
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)
            Menu {
                Picker("Broker", selection: Binding(get: { model.brokerID }, set: { model.chooseBroker($0) })) {
                    ForEach(model.profiles) { broker in Text(broker.name).tag(broker.id) }
                }
                Divider()
                Button("Manage Brokers…", systemImage: "gearshape", action: settings)
            } label: {
                Text(model.broker.name)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
            }
            .accessibilityLabel("Broker, \(model.broker.name)")
            .accessibilityIdentifier("broker-menu")
        }
        .padding(.horizontal, 8)
        .frame(maxWidth: 172)
        .frame(height: WorkspaceMetrics.action)
        .modifier(WorkspaceSurface())
        .fixedSize(horizontal: true, vertical: false)
    }

    private var connectionActions: some View {
        HStack(spacing: 5) {
            WorkspaceIconButton(title: model.connectionActive ? "Disconnect" : "Connect",
                                symbol: model.connectionActive ? "bolt.slash.fill" : "bolt.fill") {
                if model.connectionActive { model.disconnect() } else { model.connect() }
            }
            WorkspaceIconButton(title: "Dashboard", symbol: "chart.bar.xaxis", action: dashboard)
            WorkspaceIconButton(title: "Settings", symbol: "slider.horizontal.3", action: settings)
        }
    }
}

struct TopicTreeView: View {
    @Environment(\.workspacePalette) private var palette
    let model: MonitorModel
    let select: (UInt32) -> Void
    let connect: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            if model.rows.isEmpty {
                VStack(spacing: 0) {
                    emptyState.padding(.top, 14)
                    if !model.connectionActive && !model.isFiltering {
                        Button("Connect", systemImage: "bolt.fill", action: connect)
                            .buttonStyle(.borderedProminent)
                    }
                    Spacer()
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(model.rows, id: \.id) { row in
                            TopicTreeRow(row: row, selected: model.selected == row.id,
                                         filtering: model.isFiltering,
                                         select: { choose(row) }, toggle: { model.toggle(row.id) })
                        }
                    }
                }
                .accessibilityIdentifier("topic-tree")
                if model.offset > 0 || model.snapshot?.hasMore == true { pages }
            }
        }
        .background(palette.background)
    }

    @ViewBuilder private var emptyState: some View {
        if model.isFiltering && model.connectionActive {
            WorkspaceEmptyState(icon: "magnifyingglass", title: "No matches", message: "Try a different query or search scope.")
        } else if model.connection == .connected {
            WorkspaceEmptyState(icon: "antenna.radiowaves.left.and.right", title: "Waiting for messages",
                                message: "Topics appear when messages match \(model.broker.settings.filter).")
        } else if model.connectionActive {
            ProgressView(model.connection.title).padding(25)
        } else {
            WorkspaceEmptyState(icon: "network", title: "Connect to a broker",
                                message: model.snapshot?.notice ?? "Connect to \(model.broker.name) to start monitoring messages.")
        }
    }

    private var pages: some View {
        HStack {
            Button("Previous", systemImage: "chevron.left") { model.page(forward: false) }
                .labelStyle(.iconOnly)
                .disabled(model.offset == 0)
            Spacer()
            Text("\(model.offset + 1)–\(Int(model.offset) + model.rows.count)")
                .monospacedDigit()
                .foregroundStyle(palette.secondary)
            Spacer()
            Button("Next", systemImage: "chevron.right") { model.page(forward: true) }
                .labelStyle(.iconOnly)
                .disabled(model.snapshot?.hasMore != true)
        }
        .font(.caption)
        .padding(8)
        .background(palette.surface)
    }

    private func choose(_ row: TopicRow) {
        if row.hasMessage { select(row.id) }
        else if row.hasChildren && !model.isFiltering { model.toggle(row.id) }
    }
}

private struct TopicTreeRow: View {
    @Environment(\.workspacePalette) private var palette
    let row: TopicRow
    let selected: Bool
    let filtering: Bool
    let select: () -> Void
    let toggle: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            if row.hasChildren {
                Button(action: toggle) {
                    Image(systemName: row.expanded ? "chevron.down" : "chevron.right")
                        .font(.system(size: 9, weight: .semibold))
                        .frame(width: 24, height: WorkspaceMetrics.row)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(palette.muted)
                .disabled(filtering)
                .accessibilityLabel(row.expanded ? "Collapse \(title)" : "Expand \(title)")
            } else {
                Circle().fill(palette.accent.opacity(0.7)).frame(width: 5, height: 5)
                    .frame(width: 24)
                    .accessibilityHidden(true)
            }

            Button(action: select) {
                HStack(spacing: 5) {
                    HStack(spacing: 5) {
                        if row.label.isEmpty {
                            Text("/").foregroundStyle(palette.muted).accessibilityLabel(title)
                        } else {
                            Text(title).fontWeight(.semibold).layoutPriority(1)
                        }
                        if let preview = row.preview, !preview.isEmpty {
                            Text(verbatim: "= \(preview)")
                                .foregroundStyle(palette.secondary)
                        }
                    }
                    .lineLimit(1)
                    Spacer(minLength: 5)
                    if row.hasChildren {
                        CountBadge(text: "\(row.topics.formatted(.number.notation(.compactName))) topics", color: palette.secondary)
                    }
                    CountBadge(text: "\(row.messages.formatted(.number.notation(.compactName))) msgs", color: palette.accent)
                }
                .font(.system(size: 13))
                .frame(height: WorkspaceMetrics.row)
                .contentShape(Rectangle())
                .padding(.trailing, 11)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? .isSelected : [])
        }
        .padding(.leading, 7 + CGFloat(min(row.depth, 12)) * 14)
        .background(selected ? palette.selection : Color.clear)
    }

    private var title: String { row.label.isEmpty ? "Empty topic level" : row.label }
}

struct CountBadge: View {
    let text: String
    let color: Color

    var body: some View {
        Text(text)
            .font(.system(size: 10, weight: .semibold))
            .monospacedDigit()
            .lineLimit(1)
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(color.opacity(0.12), in: RoundedRectangle(cornerRadius: 5))
            .fixedSize(horizontal: true, vertical: false)
    }
}

struct MonitorStatusBar: View {
    @Environment(\.workspacePalette) private var palette
    let model: MonitorModel

    var body: some View {
        HStack(spacing: 7) {
            let color = model.connection.color(palette)
            Label(model.connection.title, systemImage: "circle.fill")
                .labelStyle(.titleAndIcon)
                .font(.system(size: 11, weight: .semibold))
                .padding(.horizontal, 7)
                .padding(.vertical, 4)
                .foregroundStyle(color)
                .background(color.opacity(0.12), in: Capsule())
            if let profile = model.connectedProfile {
                CountBadge(text: profile.settings.mqtt5 ? "MQTT 5" : "MQTT 3.1.1", color: palette.accent)
            }
            Text(model.connectedProfile?.settings.endpoint ?? model.broker.settings.endpoint)
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 4)
            if let dropped = model.snapshot?.untrackedMessages, dropped > 0 {
                Label("\(dropped.formatted()) untracked", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
                    .lineLimit(1)
            }
            Text("\((model.snapshot?.received ?? 0).formatted()) msgs · \(model.rate.formatted())/s")
                .monospacedDigit()
                .lineLimit(1)
                .layoutPriority(1)
                .accessibilityIdentifier("message-count")
        }
        .font(.system(size: 11))
        .foregroundStyle(palette.secondary)
        .padding(.horizontal, 13)
        .frame(height: 30)
        .background(palette.background)
    }
}
