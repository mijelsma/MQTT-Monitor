import SwiftUI

#if os(macOS)
import AppKit
#else
import UIKit
#endif

struct InspectorWorkspace: View {
    @Environment(\.workspacePalette) private var palette
    @Bindable var model: MonitorModel
    @Binding var openSections: Set<InspectorSection>
    let pin: (MessageDetail) -> Void

    var body: some View {
        VStack(spacing: 0) {
            ForEach(InspectorSection.allCases, id: \.self) { section in
                header(section)
                if openSections.contains(section) {
                    body(for: section)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                }
            }
            if openSections.isEmpty { Spacer(minLength: 0) }
        }
        .background(palette.background)
    }

    private func header(_ section: InspectorSection) -> some View {
        let open = openSections.contains(section)
        return Button {
            if open { openSections.remove(section) } else { openSections.insert(section) }
        } label: {
            HStack(spacing: 9) {
                Image(systemName: section.icon)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(open ? palette.accent : palette.muted)
                    .frame(width: 24, height: 24)
                    .background((open ? palette.accent : palette.muted).opacity(0.12), in: RoundedRectangle(cornerRadius: 6))
                    .accessibilityHidden(true)
                Text(section.rawValue.uppercased())
                    .font(.system(size: 11, weight: .bold))
                    .tracking(0.8)
                Spacer()
                Image(systemName: open ? "chevron.down" : "chevron.right")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(palette.muted)
                    .accessibilityHidden(true)
            }
            .foregroundStyle(palette.secondary)
            .padding(.horizontal, 15)
            .frame(height: WorkspaceMetrics.header)
            .background(palette.surface)
            .overlay(alignment: .bottom) {
                Rectangle().fill(palette.border).frame(height: 0.5).allowsHitTesting(false)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(section.rawValue)
        .accessibilityValue(open ? "Expanded" : "Collapsed")
    }

    @ViewBuilder private func body(for section: InspectorSection) -> some View {
        switch section {
        case .detail:
            if let detail = model.historicalDetail ?? model.detail {
                MessageInspector(detail: detail, historical: model.historicalDetail != nil,
                                 showLatest: { model.showHistorical(nil) },
                                 populateDraft: { populate(topic: detail.topic) },
                                 pin: { pin(detail) },
                                 copyPayload: {
                    Task {
                        if let data = await model.payload(for: detail) {
                            if detail.binary { WorkspaceClipboard.copy(data) }
                            else if let text = String(data: data, encoding: .utf8) { WorkspaceClipboard.copy(text) }
                            else { WorkspaceClipboard.copy(data) }
                        }
                    }
                })
                .id(detail.topic)
            } else {
                noTopic
            }
        case .history:
            if model.selected != nil {
                HistoryPanel(entries: model.history?.entries ?? [], selected: model.historicalSequence) { sequence in
                    model.showHistorical(sequence)
                    openSections.insert(.detail)
                }
            } else {
                noTopic
            }
        case .publish:
            PublishPanel(model: model)
        case .shortcuts:
            if model.shortcuts.isEmpty {
                WorkspaceEmptyState(icon: "bolt", title: "No shortcuts", message: "Save a draft from Publish to reuse it here.")
                    .padding(.top, 8)
            } else {
                ScrollView {
                    LazyVStack(spacing: 8) {
                        ForEach(model.shortcuts) { shortcut in
                            HStack {
                                Button {
                                    model.draft = shortcut.draft
                                    model.publishFeedback = nil
                                    openSections.insert(.publish)
                                } label: {
                                    Label(shortcut.draft.topic, systemImage: "bolt.fill")
                                        .lineLimit(1)
                                }
                                .buttonStyle(.plain)
                                Spacer()
                                Button("Delete shortcut", systemImage: "trash", role: .destructive) {
                                    model.deleteShortcut(shortcut.id)
                                }
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                            }
                            .padding(9)
                            .modifier(WorkspaceSurface())
                        }
                    }
                    .padding(12)
                }
            }
        }
    }

    private var noTopic: some View {
        WorkspaceEmptyState(icon: "hand.tap.fill", title: "Select a topic to inspect",
                            message: "Choose a topic from the tree to view message details.")
            .padding(.top, 8)
    }

    private func populate(topic: String) {
        model.draft.topic = topic
        model.publishFeedback = nil
        openSections.insert(.publish)
    }
}

private struct MessageInspector: View {
    @Environment(\.workspacePalette) private var palette
    @State private var display = PayloadDisplay.raw
    @State private var formatted: String?
    let detail: MessageDetail
    let historical: Bool
    let showLatest: () -> Void
    let populateDraft: () -> Void
    let pin: () -> Void
    let copyPayload: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if historical {
                    HStack {
                        Label("Message \(detail.sequence.formatted())", systemImage: "clock.arrow.circlepath")
                            .foregroundStyle(palette.accent)
                        Spacer()
                        Button("Show Latest", action: showLatest)
                    }
                    .font(.caption.weight(.medium))
                }
                HStack(spacing: 8) {
                    Image(systemName: "number").foregroundStyle(palette.accent).accessibilityHidden(true)
                    Text(verbatim: detail.topic)
                        .font(.system(.callout, design: .monospaced).weight(.medium))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Copy topic", systemImage: "document.on.document") { WorkspaceClipboard.copy(detail.topic) }
                        .labelStyle(.iconOnly)
                    Menu {
                        Button("Use Topic in Publish", systemImage: "paperplane", action: populateDraft)
                        Button("Add to Dashboard…", systemImage: "chart.xyaxis.line", action: pin)
                    } label: { Image(systemName: "ellipsis.circle") }
                    .fixedSize()
                    .accessibilityLabel("Topic actions")
                }
                .buttonStyle(.borderless)
                .padding(10)
                .background(palette.accent.opacity(0.08), in: RoundedRectangle(cornerRadius: 9))
                properties
                payload
            }
            .padding(14)
        }
        .accessibilityIdentifier("message-inspector")
        .task(id: DisplayRequest(revision: detail.revision, display: display)) {
            formatted = nil
            guard display == .json, !detail.binary, !detail.truncated, let preview = detail.preview else { return }
            let pretty = await Task.detached(priority: .utility) {
                guard let object = try? JSONSerialization.jsonObject(with: Data(preview.utf8)),
                      let data = try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
                else { return nil as String? }
                return String(data: data, encoding: .utf8)
            }.value
            if !Task.isCancelled { formatted = pretty }
        }
    }

    private var properties: some View {
        VStack(spacing: 0) {
            property("QoS", icon: "arrow.up.arrow.down", value: detail.qos.level.formatted())
            Divider()
            property("Retained", icon: "pin", value: detail.retained ? "Yes" : "No")
            Divider()
            property("Received", icon: "clock", value: messageTime(detail.receivedAtMs))
            Divider()
            property("Size", icon: "doc", value: messageSize(detail.payloadSize))
        }
        .modifier(WorkspaceSurface())
    }

    private var payload: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(detail.binary ? "Payload Bytes" : "Payload").font(.callout.weight(.semibold))
                Spacer()
                if detail.preview != nil {
                    Button("Copy full payload", systemImage: "document.on.document", action: copyPayload)
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .help("Copy full payload")
                }
            }
            if let preview = detail.preview {
                if !detail.binary && !detail.truncated && !preview.isEmpty {
                    Picker("Payload format", selection: $display) {
                        Text("Raw").tag(PayloadDisplay.raw)
                        Text("Pretty JSON").tag(PayloadDisplay.json)
                    }
                    .pickerStyle(.segmented)
                }
                if detail.truncated {
                    Label("Preview of the first 8 KiB. Copy to get the full payload.", systemImage: "info.circle")
                        .font(.caption)
                        .foregroundStyle(palette.secondary)
                }
                Text(verbatim: preview.isEmpty ? "Empty payload" : formatted ?? preview)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(palette.background, in: RoundedRectangle(cornerRadius: 6))
                    .accessibilityIdentifier("payload-preview")
            } else {
                Text("Payload released from the buffer.").font(.caption).foregroundStyle(palette.secondary)
            }
        }
        .padding(11)
        .modifier(WorkspaceSurface())
    }

    private func property(_ name: String, icon: String, value: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: icon).foregroundStyle(palette.accent).frame(width: 18)
            Text(name).foregroundStyle(palette.secondary)
            Spacer()
            Text(value).monospacedDigit().textSelection(.enabled)
        }
        .font(.system(size: 12))
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
    }

    private enum PayloadDisplay: Hashable { case raw, json }

    private struct DisplayRequest: Hashable {
        let revision: UInt64
        let display: PayloadDisplay
    }
}

private struct HistoryPanel: View {
    @Environment(\.workspacePalette) private var palette
    let entries: [HistoryEntry]
    let selected: UInt64?
    let select: (UInt64?) -> Void

    var body: some View {
        if entries.isEmpty {
            WorkspaceEmptyState(icon: "clock", title: "Waiting for history", message: "Messages on the selected topic appear here.")
        } else {
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(entries, id: \.sequence) { item in
                        Button {
                            select(item.sequence == entries.first?.sequence ? nil : item.sequence)
                        } label: {
                            HStack {
                                Text(messageTime(item.receivedAtMs)).monospacedDigit()
                                if item.sequence == entries.first?.sequence {
                                    CountBadge(text: "Latest", color: palette.accent)
                                }
                                Spacer()
                                Text(messageSize(item.payloadSize)).foregroundStyle(palette.secondary)
                                Text("QoS \(item.qos.level)").foregroundStyle(palette.secondary)
                            }
                            .font(.caption)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 8)
                            .background(item.sequence == selected ? palette.selection : Color.clear)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(item.sequence == selected ? .isSelected : [])
                    }
                }
            }
        }
    }
}

private struct PublishPanel: View {
    @Environment(\.workspacePalette) private var palette
    @Bindable var model: MonitorModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                TextField("Topic", text: $model.draft.topic)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("publish-topic")
                Text("Payload").font(.caption).foregroundStyle(palette.secondary)
                TextEditor(text: $model.draft.payload)
                    .font(.system(.caption, design: .monospaced))
                    .frame(minHeight: 76)
                    .accessibilityLabel("Publish payload")
                    .modifier(WorkspaceSurface())
                HStack {
                    Picker("QoS", selection: $model.draft.qos) {
                        ForEach(0...2, id: \.self) { Text(String($0)).tag($0) }
                    }
                    .fixedSize()
                    Toggle("Retain", isOn: $model.draft.retained).toggleStyle(.switch).fixedSize()
                }
                HStack {
                    Button("Save Shortcut", systemImage: "bolt") { model.saveShortcut() }
                        .disabled(model.draft.topic.isEmpty || model.shortcuts.contains { $0.draft == model.draft })
                    Spacer(minLength: 4)
                    Button("Publish", systemImage: "paperplane.fill") {
                        let draft = model.draft
                        Task { await model.publish(draft) }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(model.connection != .connected || model.draft.topic.isEmpty)
                }
                if let feedback = model.publishFeedback {
                    Label(feedback, systemImage: "checkmark.circle").font(.caption).foregroundStyle(palette.success)
                } else if model.connection != .connected {
                    Text("Connect to a broker to publish.").font(.caption).foregroundStyle(palette.secondary)
                }
            }
            .font(.callout)
            .padding(12)
        }
    }
}

private func messageTime(_ milliseconds: UInt64) -> String {
    Date(timeIntervalSince1970: Double(milliseconds) / 1000)
        .formatted(.dateTime.hour().minute().second().secondFraction(.fractional(3)))
}

private func messageSize(_ bytes: UInt64) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .binary)
}

private enum WorkspaceClipboard {
    static func copy(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }

    static func copy(_ data: Data) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setData(data, forType: .init("public.data"))
        #else
        UIPasteboard.general.setData(data, forPasteboardType: "public.data")
        #endif
    }
}
