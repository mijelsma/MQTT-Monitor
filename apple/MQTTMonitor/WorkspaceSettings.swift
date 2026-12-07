import SwiftUI

struct WorkspaceSettings: View {
    @Environment(\.dismiss) private var dismiss
    let model: MonitorModel
    @Binding var appearance: WorkspaceAppearance
    @State private var editor: SavedBroker?

    var body: some View {
        NavigationStack {
            Form {
                Section("Brokers") {
                    ForEach(model.profiles) { broker in
                        Button { editor = broker } label: {
                            HStack {
                                Image(systemName: broker.id == model.brokerID ? "checkmark.circle.fill" : "circle")
                                    .foregroundStyle(broker.id == model.brokerID ? Color.accentColor : .secondary)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(broker.name).fontWeight(.semibold)
                                    Text(broker.settings.endpoint)
                                        .font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                Image(systemName: "chevron.right").foregroundStyle(.secondary)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    Button("Add Broker", systemImage: "plus") {
                        editor = SavedBroker(name: "", settings: BrokerForm())
                    }
                }
                Section("Appearance") {
                    Picker("Theme", selection: $appearance) {
                        ForEach(WorkspaceAppearance.allCases, id: \.self) { option in
                            Text(option.rawValue).tag(option)
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle("Settings")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .sheet(item: $editor) { broker in
                BrokerEditor(model: model, draft: broker)
            }
            #if os(macOS)
            .frame(minWidth: 480, minHeight: 400)
            #endif
        }
    }
}

private struct BrokerEditor: View {
    @Environment(\.dismiss) private var dismiss
    let model: MonitorModel
    @State var draft: SavedBroker
    @State private var confirmingDelete = false
    @State private var validation: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("Connection") {
                    TextField("Name", text: $draft.name)
                    TextField("Host", text: $draft.settings.host).autocorrectionDisabled()
                    TextField("Port", text: $draft.settings.port)
                    Picker("Protocol", selection: $draft.settings.mqtt5) {
                        Text("MQTT 5").tag(true)
                        Text("MQTT 3.1.1").tag(false)
                    }
                }
                Section("Subscription") {
                    TextField("Topic filter", text: $draft.settings.filter).autocorrectionDisabled()
                    Picker("QoS", selection: $draft.settings.qos) {
                        ForEach(0...2, id: \.self) { Text(String($0)).tag($0) }
                    }
                }
                if model.profiles.count > 1, model.profiles.contains(where: { $0.id == draft.id }) {
                    Button("Delete Broker", role: .destructive) { confirmingDelete = true }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(draft.name.isEmpty ? "Add Broker" : "Edit Broker")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        if model.save(draft) { dismiss() }
                        else {
                            validation = model.error
                            model.error = nil
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
            .confirmationDialog("Delete this broker profile?", isPresented: $confirmingDelete) {
                Button("Delete Broker", role: .destructive) {
                    model.deleteBroker(draft.id)
                    dismiss()
                }
            }
            .alert("Broker settings", isPresented: Binding(get: { validation != nil }, set: { if !$0 { validation = nil } })) {
                Button("OK") { validation = nil }
            } message: { Text(validation ?? "") }
            #if os(macOS)
            .frame(width: 470, height: 420)
            #endif
        }
    }
}
