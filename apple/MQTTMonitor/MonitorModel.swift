import Foundation
import Observation

@MainActor
@Observable
final class MonitorModel {
    static let pageSize: UInt32 = 500

    private(set) var profiles: [SavedBroker]
    private(set) var brokerID: UUID
    private(set) var connectedProfile: SavedBroker?
    private(set) var snapshot: MonitorSnapshot?
    private(set) var detail: MessageDetail?
    private(set) var history: TopicHistory?
    private(set) var historicalDetail: MessageDetail?
    private(set) var historicalSequence: UInt64?
    private(set) var selected: UInt32?
    private(set) var offset: UInt32 = 0
    private(set) var rate: UInt64 = 0
    private(set) var expandAll = false
    private(set) var shortcuts: [PublishShortcut]
    var error: String?
    var draft = PublishDraft()
    var publishFeedback: String?
    var query = "" { didSet { if query != oldValue { resetPage() } } }
    var scope: SearchScope = .topic { didSet { if scope != oldValue { resetPage() } } }
    var matchMode: MatchMode = .allWords { didSet { if matchMode != oldValue { resetPage() } } }

    @ObservationIgnored private var currentSession: MonitorSession?
    @ObservationIgnored private var expanded = Set<UInt32>()
    @ObservationIgnored private var outlineVersion: UInt64 = 0
    @ObservationIgnored private var presentedOutline: UInt64?
    @ObservationIgnored private var selectionVersion: UInt64 = 0
    @ObservationIgnored private var lastRateSample: (time: ContinuousClock.Instant, received: UInt64)?

    init() {
        let legacy = WorkspacePreferences.read(BrokerForm.self, key: "activeBroker") ?? BrokerForm()
        let initial = SavedBroker(name: legacy.host == "127.0.0.1" ? "Local broker" : legacy.host, settings: legacy)
        let saved = WorkspacePreferences.read([SavedBroker].self, key: "brokers") ?? []
        let id = WorkspacePreferences.read(UUID.self, key: "selectedBroker")
        let migratedProfiles = saved.isEmpty ? [initial] : saved
        let activeID = (migratedProfiles.first(where: { $0.id == id }) ?? migratedProfiles[0]).id
        profiles = migratedProfiles
        brokerID = activeID
        shortcuts = WorkspacePreferences.read([PublishShortcut].self, key: "publishShortcuts") ?? []
        if saved.isEmpty { WorkspacePreferences.write(migratedProfiles, key: "brokers") }
        if id != activeID { WorkspacePreferences.write(activeID, key: "selectedBroker") }
    }

    var broker: SavedBroker {
        profiles.first(where: { $0.id == brokerID }) ?? profiles[0]
    }

    var connection: ConnectionState {
        snapshot?.connection ?? (connectedProfile == nil ? .disconnected : .connecting)
    }

    var connectionActive: Bool {
        [.connecting, .subscribing, .connected, .retrying].contains(connection)
    }

    var isFiltering: Bool { !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    var rows: [TopicRow] { snapshot?.rows ?? [] }
    var session: MonitorSession? { currentSession }

    @discardableResult
    func save(_ profile: SavedBroker) -> Bool {
        guard !profile.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            error = "Enter a broker name."
            return false
        }
        guard profile.settings.profile() != nil else {
            error = "Enter a port between 1 and 65535."
            return false
        }
        if let index = profiles.firstIndex(where: { $0.id == profile.id }) {
            profiles[index] = profile
        } else {
            profiles.append(profile)
        }
        WorkspacePreferences.write(profiles, key: "brokers")
        return true
    }

    func chooseBroker(_ id: UUID) {
        guard id != brokerID, profiles.contains(where: { $0.id == id }) else { return }
        let reconnect = connectionActive
        disconnect()
        currentSession = nil
        connectedProfile = nil
        snapshot = nil
        resetWorkspace()
        brokerID = id
        WorkspacePreferences.write(id, key: "selectedBroker")
        if reconnect { connect() }
    }

    func deleteBroker(_ id: UUID) {
        guard profiles.count > 1, let replacement = profiles.first(where: { $0.id != id }) else { return }
        if brokerID == id { chooseBroker(replacement.id) }
        profiles.removeAll { $0.id == id }
        WorkspacePreferences.write(profiles, key: "brokers")
    }

    func connect() {
        let broker = broker
        guard let config = broker.settings.profile() else {
            error = "Enter a port between 1 and 65535."
            return
        }
        do {
            let session = try MonitorSession.connect(profile: config)
            currentSession?.disconnect()
            currentSession = session
            connectedProfile = broker
            snapshot = nil
            resetWorkspace()
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    func disconnect() {
        currentSession?.disconnect()
    }

    func toggle(_ id: UInt32) {
        if !expanded.insert(id).inserted { expanded.remove(id) }
        outlineVersion += 1
    }

    func setExpanded(_ value: Bool) {
        expandAll = value
        expanded.removeAll()
        resetPage()
    }

    func page(forward: Bool) {
        offset = forward ? offset + Self.pageSize : offset - min(Self.pageSize, offset)
        outlineVersion += 1
    }

    func clearTopics() async {
        guard let session = currentSession else { return }
        await Task.detached { session.clearTopics() }.value
        guard session === currentSession else { return }
        snapshot = nil
        resetWorkspace()
    }

    func refresh(showHistory: Bool) async {
        guard let session = currentSession else { return }
        let requestedOutline = outlineVersion
        let requestedSelection = selectionVersion
        let topic = selected
        let sequence = historicalSequence
        let request = OutlineRequest(query: query, expanded: Array(expanded), offset: offset,
                                     limit: Self.pageSize,
                                     sinceRevision: presentedOutline == requestedOutline ? snapshot?.revision : nil)
        let options = BrowserOptions(scope: scope, matchMode: matchMode, expandAll: expandAll)
        let detailRevision = detail?.revision
        let historyRevision = history?.revision
        let needsHistoricalDetail = sequence != nil && historicalDetail == nil
        let result = await Task.detached(priority: .userInitiated) {
            let outline = session.browse(request: request, options: options)
            let message = topic.flatMap { session.detail(id: $0, sinceRevision: detailRevision) }
            let history = showHistory ? topic.flatMap { session.history(id: $0, sinceRevision: historyRevision) } : nil
            let historical = needsHistoricalDetail ? topic.flatMap { id in
                sequence.flatMap { session.detailAt(id: id, sequence: $0) }
            } : nil
            return (outline, message, history, historical)
        }.value
        guard session === currentSession, !Task.isCancelled else { return }
        if requestedOutline == outlineVersion, let outline = result.0 {
            snapshot = outline
            presentedOutline = requestedOutline
        }
        updateRate()
        guard requestedSelection == selectionVersion else { return }
        if let message = result.1 { detail = message }
        if let history = result.2 { self.history = history }
        if needsHistoricalDetail, sequence == historicalSequence {
            historicalDetail = result.3
            if result.3 == nil {
                historicalSequence = nil
                error = "That message has aged out of the history buffer."
            }
        }
    }

    func select(_ id: UInt32?) {
        guard selected != id else { return }
        selected = id
        selectionVersion += 1
        detail = nil
        history = nil
        showHistorical(nil)
    }

    func showHistorical(_ sequence: UInt64?) {
        historicalSequence = sequence
        historicalDetail = nil
    }

    func payload(for message: MessageDetail) async -> Data? {
        guard let session = currentSession, let selected else { return nil }
        let sequence = message.sequence
        let data = await Task.detached(priority: .userInitiated) {
            session.payload(id: selected, sequence: sequence)
        }.value
        guard session === currentSession else { return nil }
        if data == nil { error = "This payload has aged out of the buffer." }
        return data
    }

    func publish(_ draft: PublishDraft) async {
        guard let session = currentSession, connection == .connected else {
            error = "Connect to a broker before publishing."
            return
        }
        let label = broker.name
        publishFeedback = nil
        do {
            try await Task.detached(priority: .userInitiated) {
                try session.publish(topic: draft.topic, payload: Data(draft.payload.utf8),
                                    qos: QoS(level: draft.qos), retained: draft.retained)
            }.value
            if session === currentSession { publishFeedback = "Queued for \(label)" }
        } catch {
            if session === currentSession { self.error = error.localizedDescription }
        }
    }

    func saveShortcut() {
        guard !draft.topic.isEmpty, !shortcuts.contains(where: { $0.draft == draft }) else { return }
        shortcuts.append(PublishShortcut(draft: draft))
        WorkspacePreferences.write(shortcuts, key: "publishShortcuts")
    }

    func deleteShortcut(_ id: UUID) {
        shortcuts.removeAll { $0.id == id }
        WorkspacePreferences.write(shortcuts, key: "publishShortcuts")
    }

    private func resetPage() {
        offset = 0
        outlineVersion += 1
    }

    private func resetWorkspace() {
        select(nil)
        expandAll = false
        expanded.removeAll()
        rate = 0
        lastRateSample = nil
        publishFeedback = nil
        resetPage()
    }

    private func updateRate() {
        guard let received = snapshot?.received else { return }
        let now = ContinuousClock.now
        guard let last = lastRateSample else {
            lastRateSample = (now, received)
            return
        }
        let elapsed = last.time.duration(to: now)
        guard elapsed >= .seconds(1) else { return }
        let parts = elapsed.components
        let seconds = Double(parts.seconds) + Double(parts.attoseconds) / 1e18
        rate = UInt64((Double(received - min(received, last.received)) / seconds).rounded())
        lastRateSample = (now, received)
    }
}
