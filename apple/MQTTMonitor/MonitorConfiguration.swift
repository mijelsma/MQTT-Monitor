import Foundation

struct BrokerForm: Codable, Equatable {
    var host = "127.0.0.1"
    var port = "1884"
    var filter = "#"
    var mqtt5 = true
    var qos = 1

    func profile() -> BrokerProfile? {
        guard let port = UInt16(port), port > 0 else { return nil }
        return BrokerProfile(host: host, port: port, protocol: mqtt5 ? .mqtt5 : .mqtt311,
                             filter: filter, qos: QoS(level: qos))
    }

    var endpoint: String {
        let address = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        return "mqtt://\(address):\(port)"
    }
}

struct SavedBroker: Identifiable, Codable, Equatable {
    var id = UUID()
    var name = "Local broker"
    var settings = BrokerForm()
}

struct PublishDraft: Codable, Equatable {
    var topic = ""
    var payload = ""
    var qos = 0
    var retained = false
}

struct PublishShortcut: Identifiable, Codable {
    var id = UUID()
    var draft: PublishDraft
}

extension QoS {
    init(level: Int) {
        switch level {
        case 2: self = .exactlyOnce
        case 1: self = .atLeastOnce
        default: self = .atMostOnce
        }
    }

    var level: Int {
        switch self {
        case .atMostOnce: 0
        case .atLeastOnce: 1
        case .exactlyOnce: 2
        }
    }
}

enum WorkspacePreferences {
    static func read<Value: Decodable>(_ type: Value.Type, key: String) -> Value? {
        UserDefaults.standard.data(forKey: key).flatMap { try? JSONDecoder().decode(type, from: $0) }
    }

    static func write<Value: Encodable>(_ value: Value, key: String) {
        if let data = try? JSONEncoder().encode(value) {
            UserDefaults.standard.set(data, forKey: key)
        }
    }
}
