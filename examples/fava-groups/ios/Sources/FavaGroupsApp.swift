import Fava
import SwiftUI

@main
struct FavaGroupsApp: App {
    var body: some Scene {
        WindowGroup { GroupRoot() }
    }
}

private struct GroupRoot: View {
    @AppStorage("relay") private var savedRelay = ""
    @AppStorage("group") private var savedGroup = ""
    @State private var relay = ""
    @State private var group = ""
    @State private var opened: GroupConnection?
    @State private var failure: String?
    @State private var started = false

    private let launch = ProcessInfo.processInfo.environment

    var body: some View {
        NavigationStack {
            if let opened {
                GroupScreen(connection: opened) { self.opened = nil }
                    .environment(\.fava, opened.fava)
            } else {
                Form {
                    Section {
                        TextField("Relay URL", text: $relay, prompt: Text("wss://relay.example"))
                            .keyboardType(.URL)
                            .textContentType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .accessibilityIdentifier("relay-url")
                        TextField("Group ID", text: $group)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .accessibilityIdentifier("group-id")
                    }
                    Section {
                        Button("Open Group", action: open)
                            .disabled(relay.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                      || group.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                    if let failure {
                        Text(failure).foregroundStyle(.red).accessibilityIdentifier("connection-error")
                    }
                }
                .navigationTitle("Groups")
            }
        }
        .task {
            guard !started else { return }
            started = true
            relay = launch["FAVA_GROUP_RELAY"] ?? savedRelay
            group = launch["FAVA_GROUP_ID"] ?? savedGroup
            if !relay.isEmpty, !group.isEmpty { open() }
        }
    }

    private func open() {
        do {
            let connection = try GroupConnection(
                relay: relay.trimmingCharacters(in: .whitespacesAndNewlines),
                id: group.trimmingCharacters(in: .whitespacesAndNewlines),
                testRun: launch["FAVA_GROUP_TEST_RUN"],
                testSigner: launch["FAVA_GROUP_SIGNER"]
            )
            failure = nil
            opened = connection
            if launch["FAVA_GROUP_TEST_RUN"] == nil {
                savedRelay = relay
                savedGroup = group
            }
        } catch {
            failure = error.localizedDescription
        }
    }
}

struct GroupConnection {
    let group: SimpleGroup
    let relay: String
    let account: PublicKey
    let fava: Fava

    init(relay: String, id: String, testRun: String?, testSigner: String?) throws {
        self.group = try SimpleGroup(id, [relay])
        self.relay = relay

        var directory = URL.applicationSupportDirectory
        if let testRun {
            guard let run = UUID(uuidString: testRun) else { throw ConfigurationError.invalidTestRun }
            directory = directory.appending(path: run.uuidString, directoryHint: .isDirectory)
        }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let signer = try Self.signer(directory: directory, testSigner: testRun == nil ? nil : testSigner)
        account = signer.publicKey()
        fava = try FavaBuilder(
            jsonPublicationStore(directory: directory.appending(path: "publications").path),
            sqliteEventStore(path: directory.appending(path: "events.sqlite").path),
            FavaRelayPoolsBuilder(transport: webSocketTransport())
        )
        .build()
        fava.logIn(.signer(signer: signer.signer()))
    }

    private static func signer(directory: URL, testSigner: String?) throws -> LocalSigner {
        let file = directory.appending(path: "private-key")
        if let testSigner {
            guard case .nsec(let bytes) = try decode(text: testSigner) else {
                throw ConfigurationError.invalidTestSigner
            }
            let signer = try LocalSigner.fromPrivateKeyBytes(bytes: bytes)
            try bytes.write(to: file, options: [.atomic, .completeFileProtection])
            return signer
        }
        do {
            return try LocalSigner.fromPrivateKeyBytes(bytes: Data(contentsOf: file))
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            let signer = LocalSigner.generate()
            try signer.privateKeyBytes().write(to: file, options: [.atomic, .completeFileProtection])
            return signer
        }
    }

    private enum ConfigurationError: LocalizedError {
        case invalidTestRun
        case invalidTestSigner

        var errorDescription: String? {
            switch self {
            case .invalidTestRun: "The test run identifier must be a UUID."
            case .invalidTestSigner: "The test account must use an nsec key."
            }
        }
    }
}
