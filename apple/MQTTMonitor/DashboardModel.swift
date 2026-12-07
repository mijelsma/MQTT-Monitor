import CoreFoundation
import Foundation
import Observation

struct ChartCard: Codable, Equatable, Identifiable {
    var id = UUID()
    let brokerID: UUID
    var title = ""
    var topic = ""
    var pointer = ""
    var unit = ""
    var bars = false

    var sourceTitle: String {
        if let field = pointer.split(separator: "/").last {
            return field.replacingOccurrences(of: "~1", with: "/").replacingOccurrences(of: "~0", with: "~")
        }
        return topic.split(separator: "/").last.map(String.init) ?? topic
    }

    var displayTitle: String { title.isEmpty ? sourceTitle : title }
}

struct ChartPoint: Identifiable {
    var id: UInt64
    var time: Date
    var value: Double
    var segment: UInt64
}

private struct ChartSeries {
    var lastSequence: UInt64 = 0
    var segment: UInt64 = 0
    var points: [ChartPoint] = []

    mutating func append(_ samples: [ChartSample], pointer: String) {
        for sample in samples {
            lastSequence = sample.sequence
            guard let data = sample.payload, let value = ChartPayload.number(data, pointer: pointer) else {
                segment = sample.sequence
                continue
            }
            points.append(ChartPoint(id: sample.sequence,
                                     time: Date(timeIntervalSince1970: Double(sample.receivedAtMs) / 1000),
                                     value: value, segment: segment))
        }
        if points.count > 480 { points.removeFirst(points.count - 480) }
    }
}

enum ChartPayload {
    static func number(_ data: Data, pointer: String) -> Double? {
        let value: Double?
        if pointer.isEmpty {
            value = String(data: data, encoding: .utf8).flatMap {
                Double($0.trimmingCharacters(in: .whitespacesAndNewlines))
            }
        } else {
            guard pointer.hasPrefix("/"),
                  let root = try? JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed)
            else { return nil }
            let target = pointer.dropFirst().split(separator: "/", omittingEmptySubsequences: false)
                .reduce(root as Any?) { current, component in
                    let key = component.replacingOccurrences(of: "~1", with: "/").replacingOccurrences(of: "~0", with: "~")
                    if let object = current as? [String: Any] { return object[key] }
                    if let array = current as? [Any], let index = Int(key), array.indices.contains(index) { return array[index] }
                    return nil
                }
            if let number = target as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() {
                value = number.doubleValue
            } else {
                value = nil
            }
        }
        guard let value, value.isFinite else { return nil }
        return value
    }

    static func fieldSuggestions(_ preview: String) -> [String] {
        guard let root = try? JSONSerialization.jsonObject(with: Data(preview.utf8)) else { return [] }
        var keys: [String] = []
        func visit(_ current: Any, path: String, depth: Int) {
            guard keys.count < 24, depth < 8 else { return }
            if let object = current as? [String: Any] {
                for key in object.keys.sorted() {
                    let escaped = key.replacingOccurrences(of: "~", with: "~0").replacingOccurrences(of: "/", with: "~1")
                    if let value = object[key] { visit(value, path: path + "/" + escaped, depth: depth + 1) }
                }
            } else if let array = current as? [Any] {
                for (index, value) in array.prefix(20).enumerated() {
                    visit(value, path: path + "/\(index)", depth: depth + 1)
                }
            } else if let number = current as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() {
                keys.append(path)
            }
        }
        visit(root, path: "", depth: 0)
        return keys
    }
}

struct ChartEditorInput: Identifiable {
    var id: UUID { card.id }
    var card: ChartCard
    var fields: [String] = []
    var preview: String?
}

@MainActor
@Observable
final class DashboardModel {
    static let maxCards = 24
    private(set) var cards = WorkspacePreferences.read([ChartCard].self, key: "dashboardCards") ?? []
    private(set) var now = Date()
    private var series: [UUID: ChartSeries] = [:]
    var paused = false
    var editor: ChartEditorInput?
    @ObservationIgnored private weak var sourceSession: MonitorSession?

    func cards(for broker: SavedBroker) -> [ChartCard] {
        cards.filter { $0.brokerID == broker.id }
    }

    func points(for card: ChartCard, within seconds: TimeInterval) -> [ChartPoint] {
        let start = now.addingTimeInterval(-seconds)
        return (series[card.id]?.points ?? []).filter { $0.time >= start }
    }

    func preparePin(broker: SavedBroker, message: MessageDetail) {
        var card = ChartCard(brokerID: broker.id, topic: message.topic)
        let preview = message.binary || message.truncated ? nil : message.preview
        let fields = preview.map(ChartPayload.fieldSuggestions) ?? []
        if let field = fields.first { card.pointer = field }
        editor = ChartEditorInput(card: card, fields: fields, preview: preview)
    }

    func save(_ card: ChartCard) {
        if let index = cards.firstIndex(where: { $0.id == card.id }) {
            if cards[index].topic != card.topic || cards[index].pointer != card.pointer {
                series[card.id] = nil
            }
            cards[index] = card
        } else {
            guard cards.filter({ $0.brokerID == card.brokerID }).count < Self.maxCards else { return }
            cards.append(card)
        }
        WorkspacePreferences.write(cards, key: "dashboardCards")
    }

    func delete(_ card: ChartCard) {
        cards.removeAll { $0.id == card.id }
        series[card.id] = nil
        WorkspacePreferences.write(cards, key: "dashboardCards")
    }

    func refresh(session: MonitorSession?, broker: SavedBroker) async {
        if sourceSession !== session {
            series.removeAll()
            sourceSession = session
        }
        guard !paused else { return }
        now = Date()
        guard let session else { return }
        let requests = cards(for: broker).map { ($0, series[$0.id] ?? ChartSeries()) }
        let revisions = await Task.detached(priority: .utility) {
            requests.compactMap { card, existing -> (ChartCard, ChartSeries)? in
                let samples = session.chartSamples(topic: card.topic, after: existing.lastSequence)
                guard !samples.isEmpty else { return nil }
                var refreshed = existing
                refreshed.append(samples, pointer: card.pointer)
                return (card, refreshed)
            }
        }.value
        guard !Task.isCancelled, !paused, sourceSession === session else { return }
        for (card, refreshed) in revisions where cards.contains(card) {
            series[card.id] = refreshed
        }
    }
}
