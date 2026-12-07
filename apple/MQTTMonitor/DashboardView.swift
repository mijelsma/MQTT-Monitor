import Charts
import SwiftUI

struct DashboardView: View {
    @Environment(\.workspacePalette) private var palette
    @Bindable var model: DashboardModel
    let monitor: MonitorModel
    let back: () -> Void
    @State private var window: DashboardWindow = .automatic

    var body: some View {
        let broker = monitor.broker
        let cards = model.cards(for: broker)
        let bounds = timeBounds(for: cards)
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                WorkspaceIconButton(title: "Back to Monitor", symbol: "chevron.left", action: back)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Dashboard").font(.headline)
                    Text(broker.name).font(.caption).foregroundStyle(palette.secondary)
                }
                Spacer()
                Menu {
                    Picker("Time window", selection: $window) {
                        ForEach(DashboardWindow.allCases, id: \.self) { window in
                            Text(window.rawValue).tag(window)
                        }
                    }
                } label: { Text(window.rawValue) }
                .fixedSize()
                .accessibilityLabel("Time window")
                WorkspaceIconButton(title: model.paused ? "Resume Dashboard" : "Pause Dashboard",
                                    symbol: model.paused ? "play.fill" : "pause.fill") { model.paused.toggle() }
                WorkspaceIconButton(title: "Add Chart", symbol: "plus") {
                    model.editor = ChartEditorInput(card: ChartCard(brokerID: broker.id))
                }
                .disabled(cards.count >= DashboardModel.maxCards)
            }
            .padding(12)
            Divider()
            if cards.isEmpty {
                VStack(spacing: 8) {
                    WorkspaceEmptyState(icon: "chart.xyaxis.line", title: "No charts yet",
                                        message: "Add a numeric topic or a JSON field to track it over time.")
                    Button("Add Chart", systemImage: "plus") {
                        model.editor = ChartEditorInput(card: ChartCard(brokerID: broker.id))
                    }
                    .buttonStyle(.borderedProminent)
                    Spacer()
                }
                .padding(.top, 25)
            } else {
                ScrollView {
                    LazyVGrid(columns: columns(for: cards.count), spacing: 12) {
                        ForEach(cards) { card in
                            DashboardCardView(card: card, points: model.points(for: card, within: window.seconds),
                                              bounds: bounds,
                                              height: cards.count == 1 ? 220 : 155,
                                              edit: { model.editor = ChartEditorInput(card: card) },
                                              delete: { model.delete(card) })
                        }
                    }
                    .padding(13)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .sheet(item: $model.editor) { input in
            ChartEditor(input: input, save: model.save)
        }
        .task(id: monitor.session.map(ObjectIdentifier.init)) {
            while !Task.isCancelled {
                await model.refresh(session: monitor.session, broker: monitor.broker)
                try? await Task.sleep(for: .milliseconds(500))
            }
        }
    }

    private func columns(for count: Int) -> [GridItem] {
        count == 1 ? [GridItem(.flexible())] : [GridItem(.adaptive(minimum: 325), spacing: 12)]
    }

    private func timeBounds(for cards: [ChartCard]) -> ClosedRange<Date> {
        let now = model.now
        let start = now.addingTimeInterval(-window.seconds)
        guard window == .automatic,
              let earliest = cards.compactMap({ model.points(for: $0, within: window.seconds).first?.time }).min()
        else { return start...now }
        let span = max(6, now.timeIntervalSince(earliest) * 1.06)
        return max(start, now.addingTimeInterval(-span))...now
    }
}

private enum DashboardWindow: String, CaseIterable {
    case automatic = "Auto"
    case minute = "1 min"
    case fiveMinutes = "5 min"
    case fifteenMinutes = "15 min"

    var seconds: TimeInterval {
        switch self {
        case .minute: 60
        case .automatic, .fiveMinutes: 300
        case .fifteenMinutes: 900
        }
    }
}

private struct DashboardCardView: View {
    @Environment(\.workspacePalette) private var palette
    @State private var cursor: Date?
    @State private var confirmingDelete = false
    let card: ChartCard
    let points: [ChartPoint]
    let bounds: ClosedRange<Date>
    let height: CGFloat
    let edit: () -> Void
    let delete: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(card.displayTitle).font(.headline).lineLimit(1)
                    Text(card.pointer.isEmpty ? card.topic : "\(card.topic) · \(card.pointer)")
                        .font(.caption)
                        .foregroundStyle(palette.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 4)
                Menu {
                    Button("Edit Chart", systemImage: "pencil", action: edit)
                    Button("Delete Chart", systemImage: "trash", role: .destructive) { confirmingDelete = true }
                } label: { Image(systemName: "ellipsis.circle") }
                .fixedSize()
                .accessibilityLabel("Chart actions")
            }
            if let point = visiblePoint {
                HStack(alignment: .firstTextBaseline, spacing: 5) {
                    Text(point.value.formatted(.number.precision(.fractionLength(0...3))))
                        .font(.title2.weight(.semibold))
                        .monospacedDigit()
                    if !card.unit.isEmpty { Text(card.unit).font(.caption).foregroundStyle(palette.secondary) }
                    Spacer()
                    if cursor != nil { Text(point.time.formatted(date: .omitted, time: .standard)).font(.caption) }
                }
                Chart {
                    ForEach(points) { point in
                        if card.bars {
                            BarMark(x: .value("Time", point.time), y: .value("Value", point.value), width: .fixed(3))
                                .foregroundStyle(palette.accent)
                        } else {
                            LineMark(x: .value("Time", point.time), y: .value("Value", point.value),
                                     series: .value("Series segment", point.segment))
                                .foregroundStyle(palette.accent)
                            if points.count == 1 {
                                PointMark(x: .value("Time", point.time), y: .value("Value", point.value))
                                    .foregroundStyle(palette.accent)
                            }
                        }
                    }
                    if cursor != nil {
                        RuleMark(x: .value("Selected time", point.time))
                            .foregroundStyle(palette.secondary.opacity(0.7))
                    }
                }
                .chartXScale(domain: bounds)
                .chartXSelection(value: $cursor)
                .frame(height: height)
                .accessibilityLabel("\(card.displayTitle) time series")
            } else {
                Text("Waiting for numeric messages").font(.caption)
                    .foregroundStyle(palette.secondary)
                    .frame(maxWidth: .infinity, minHeight: height + 33)
            }
        }
        .padding(12)
        .modifier(WorkspaceSurface(radius: 12))
        .confirmationDialog("Delete this chart?", isPresented: $confirmingDelete) {
            Button("Delete Chart", role: .destructive, action: delete)
        }
    }

    private var visiblePoint: ChartPoint? {
        guard let cursor else { return points.last }
        return points.min { abs($0.time.timeIntervalSince(cursor)) < abs($1.time.timeIntervalSince(cursor)) }
    }
}

private struct ChartEditor: View {
    @Environment(\.dismiss) private var dismiss
    @State var input: ChartEditorInput
    let save: (ChartCard) -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section("Source") {
                    TextField("Topic", text: $input.card.topic).autocorrectionDisabled()
                    if !input.fields.isEmpty {
                        Picker("JSON field", selection: $input.card.pointer) {
                            ForEach(input.fields, id: \.self) { Text($0).tag($0) }
                        }
                    } else {
                        TextField("JSON path", text: $input.card.pointer, prompt: Text("Optional, e.g. /metrics/temperature"))
                            .autocorrectionDisabled()
                    }
                    if let preview = input.preview,
                       let value = ChartPayload.number(Data(preview.utf8), pointer: input.card.pointer) {
                        LabeledContent("Latest value", value: value.formatted())
                    }
                }
                Section("Appearance") {
                    TextField("Title", text: $input.card.title, prompt: Text(input.card.sourceTitle))
                    TextField("Unit", text: $input.card.unit)
                    Picker("Chart", selection: $input.card.bars) {
                        Text("Line").tag(false)
                        Text("Bars").tag(true)
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle("Chart")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        save(input.card)
                        dismiss()
                    }
                    .disabled(input.card.topic.isEmpty || (!input.card.pointer.isEmpty && !input.card.pointer.hasPrefix("/")))
                    .keyboardShortcut(.defaultAction)
                }
            }
            #if os(macOS)
            .frame(width: 440, height: 370)
            #endif
        }
    }
}
