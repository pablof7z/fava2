import Fava
import SwiftUI

struct GroupScreen: View {
    let connection: GroupConnection
    let changeGroup: () -> Void

    @Held private var rows: FeedRows
    @Live private var metadata: SimpleGroupMetadata?
    @State private var sheet: Sheet?

    init(connection: GroupConnection, changeGroup: @escaping () -> Void) {
        self.connection = connection
        self.changeGroup = changeGroup
        let group = connection.group
        let source = [connection.relay, group.id()]
        _rows = Held(source) { fava in
            FeedRows(Feed(subscriptions: [group.contentSubscribe(fava, [9], 50)]))
        }
        _metadata = Live(source) { fava in group.metadata(fava)[0].start().live() }
    }

    var body: some View {
        List {
            if let about = metadata?.about(), !about.isEmpty {
                Text(about)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("group-description")
            }
            if rows.items.isEmpty {
                ContentUnavailableView("No messages yet", systemImage: "text.bubble")
            }
            ForEach(rows.items) { row in
                MessageRow(event: row.event)
                    .onAppear { rows.appeared(row, pageSize: 50) }
            }
        }
        .listStyle(.plain)
        .accessibilityIdentifier("group-messages")
        .navigationTitle(metadata?.name() ?? connection.group.id())
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    sheet = .post
                } label: {
                    Label("New Message", systemImage: "square.and.pencil")
                }
                .accessibilityIdentifier("new-message")

                Menu {
                    Button("Join Group", systemImage: "person.badge.plus") { sheet = .join }
                    Button("Connection", systemImage: "info.circle") { sheet = .connection }
                    Button("Change Group", systemImage: "arrow.left.arrow.right", action: changeGroup)
                } label: {
                    Label("Group Actions", systemImage: "ellipsis.circle")
                }
                .accessibilityIdentifier("group-actions")
            }
        }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .post:
                GroupPublicationSheet(group: connection.group, purpose: .message)
            case .join:
                GroupPublicationSheet(group: connection.group, purpose: .join)
            case .connection:
                ConnectionDetails(connection: connection)
            }
        }
    }

    private enum Sheet: String, Identifiable {
        case post, join, connection
        var id: Self { self }
    }
}

private struct MessageRow: View {
    let event: Event

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline) {
                    author
                    Spacer()
                    date
                }
                VStack(alignment: .leading, spacing: 3) {
                    author
                    date
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            Text(event.content())
                .textSelection(.enabled)
                .accessibilityIdentifier("group-message")
        }
        .padding(.vertical, 6)
    }

    private var author: some View {
        let hex = event.pubkey().toHex()
        return Text("\(hex.prefix(8))…\(hex.suffix(4))")
            .accessibilityLabel("Author \(hex)")
    }

    private var date: some View {
        let time = Date(timeIntervalSince1970: TimeInterval(event.createdAt()))
        return Text(time, format: .dateTime.month(.abbreviated).day().hour().minute())
    }
}

private struct ConnectionDetails: View {
    let connection: GroupConnection
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section("Relay") {
                    Text(connection.relay).textSelection(.enabled)
                }
                Section("Group ID") {
                    Text(connection.group.id()).textSelection(.enabled)
                }
                Section("Account Public Key") {
                    Text(connection.account.toHex())
                        .font(.footnote.monospaced())
                        .textSelection(.enabled)
                        .accessibilityIdentifier("account-key")
                }
            }
            .navigationTitle("Connection")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
    }
}

struct GroupPublicationSheet: View {
    enum Purpose {
        case message, join

        var title: String { self == .message ? "New Message" : "Join Group" }
        var submit: String { self == .message ? "Post" : "Request to Join" }
    }

    let group: SimpleGroup
    let purpose: Purpose
    @Environment(\.dismiss) private var dismiss
    @Environment(\.fava) private var fava
    @State private var input = ""
    @State private var publication: LivePublication?
    @State private var failure: String?

    private var trimmed: String { input.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            Group {
                if let publication {
                    PublicationResult(publication)
                } else {
                    Form {
                        if purpose == .message {
                            TextField("Message", text: $input, axis: .vertical)
                                .lineLimit(3...8)
                                .accessibilityIdentifier("message-input")
                        } else {
                            TextField("Invite code (optional)", text: $input)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .accessibilityIdentifier("invite-code")
                        }
                        if let failure { Text(failure).foregroundStyle(.red) }
                    }
                }
            }
            .navigationTitle(purpose.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(publication == nil ? "Cancel" : "Done") { dismiss() }
                }
                if publication == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(purpose.submit, action: submit)
                            .disabled(purpose == .message && trimmed.isEmpty)
                            .accessibilityIdentifier("submit-publication")
                    }
                }
            }
        }
    }

    private func submit() {
        guard let fava else { return }
        do {
            let draft: EventBuilder
            switch purpose {
            case .message:
                draft = EventBuilder().kind(9).setContent(trimmed)
            case .join:
                draft = group.joinRequest(trimmed.isEmpty ? nil : trimmed)
            }
            let id = try group.publish(fava, draft).start()
            publication = fava.publication(id)
        } catch {
            failure = error.localizedDescription
        }
    }
}

private struct PublicationResult: View {
    @Live private var state: PublicationState

    init(_ publication: LivePublication) {
        _state = Live(publication)
    }

    var body: some View {
        let record = state.record()
        let accepted = !record.acceptedRelays().isEmpty
        let rejected = !accepted && record.isTerminal()
        List {
            if accepted {
                Label("Accepted by relay", systemImage: "checkmark.circle")
                    .accessibilityIdentifier("publication-accepted")
            } else if rejected {
                Label("Relay did not accept", systemImage: "exclamationmark.circle")
                    .accessibilityIdentifier("publication-rejected")
            } else {
                Text("Waiting for relay").accessibilityIdentifier("publication-waiting")
            }
            ForEach(record.deliveries(), id: \.relay) { delivery in
                VStack(alignment: .leading, spacing: 4) {
                    Text(delivery.relay.asStr()).font(.caption).foregroundStyle(.secondary)
                    if rejected {
                        Text(delivery.status).accessibilityIdentifier("relay-delivery")
                    }
                }
            }
        }
    }
}
