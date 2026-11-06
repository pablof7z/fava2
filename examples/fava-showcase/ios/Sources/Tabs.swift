import Fava
import SwiftUI

struct Tabs: View {
    var body: some View {
        TabView {
            Home().tabItem { Label("Home", systemImage: "house") }
            Account().tabItem { Label("Account", systemImage: "person") }
        }
    }
}

/// The follows' notes of the logged-in account. Rust owns the follow list; the input is a constant.
struct Home: View {
    var body: some View {
        NavigationStack {
            NotesList("home") { fava in fava.follows(.live(fava.currentPubkey())) }
                .navigationTitle("Home")
                .navigationDestination(for: PublicKey.self) { ProfileScreen(key: $0) }
        }
    }
}

/// Starts read-only, so it offers a key; with a key it shows the account's own notes and composes.
struct Account: View {
    @Environment(\.fava) private var fava
    @State private var hasKey = FileManager.default.fileExists(atPath: keyFile.path)
    @State private var composing = false

    var body: some View {
        NavigationStack {
            Group {
                if hasKey {
                    NotesList("own") { fava in .live(fava.currentPubkey()) }
                } else {
                    Button("Create a key") {
                        let signer = LocalSigner.generate()
                        try! signer.privateKeyBytes().write(to: keyFile)
                        fava?.logIn(.signer(signer: signer.signer()))
                        hasKey = true
                    }
                }
            }
            .navigationTitle("Account")
            .navigationDestination(for: PublicKey.self) { ProfileScreen(key: $0) }
            .toolbar {
                if hasKey {
                    Button("Compose", systemImage: "square.and.pencil") { composing = true }
                }
            }
            .sheet(isPresented: $composing) { Compose() }
        }
    }
}

/// A list of kind 1 notes from the authors the closure names, newest first.
struct NotesList<Inputs: Hashable>: View {
    @Held var rows: FeedRows

    init(_ inputs: Inputs, authors: @escaping (Fava) -> PublicKeyValues) {
        _rows = Held(inputs) { fava in
            FeedRows(Feed(subscriptions: [
                fava.subscribe([Filter().kinds([1]).limit(50).authors(authors(fava))])
            ]))
        }
    }

    var body: some View {
        List(rows.items) { row in
            NavigationLink(value: row.event.pubkey()) { NoteRow(event: row.event) }
                .onAppear { if row.id == rows.items.last?.id { rows.feed.loadOlder(count: 100) } }
        }
        .accessibilityIdentifier("notes")
    }
}

struct NoteRow: View {
    let event: Event

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                AuthorName(key: event.pubkey()).font(.headline)
                Spacer()
                Text(Date(timeIntervalSince1970: TimeInterval(event.createdAt())), style: .relative)
                    .font(.caption).foregroundStyle(.secondary)
            }
            Text(event.content())
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("note")
    }
}

struct AuthorName: View {
    let key: PublicKey
    @Live var author: Profile?

    init(key: PublicKey) {
        self.key = key
        _author = Live(key) { fava in fava.profile(key) }
    }

    var body: some View {
        // The name is Rust's; the shortened npub is the app's choice.
        Text(author?.nameToShow() ?? String(((try? encode(value: .npub(key))) ?? "").prefix(12)))
    }
}

struct ProfileScreen: View {
    let key: PublicKey
    @Live var author: Profile?

    init(key: PublicKey) {
        self.key = key
        _author = Live(key) { fava in fava.profile(key) }
    }

    var body: some View {
        VStack(alignment: .leading) {
            AuthorName(key: key).font(.title2).padding(.horizontal)
            Text(author?.about() ?? "").foregroundStyle(.secondary).padding(.horizontal)
            NotesList(key) { _ in .keys([key]) }
        }
        .navigationTitle("Profile")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Type a note and publish it; the publication's state shows the signature when signing is done and
/// each relay's answer as the relay sent it.
struct Compose: View {
    @Environment(\.fava) private var fava
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var published: PublicationId?

    var body: some View {
        NavigationStack {
            Group {
                if let published {
                    PublicationStatus(id: published)
                } else {
                    Form {
                        TextField("What is on your mind?", text: $text, axis: .vertical)
                            .accessibilityIdentifier("note-text")
                    }
                }
            }
            .navigationTitle("Compose")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                if published == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Post") {
                            published = try! fava?.publish(
                                .builder(EventBuilder().kind(kind: 1).setContent(content: text))
                            ).start()
                        }
                    }
                }
            }
        }
    }
}

struct PublicationStatus: View {
    @Live var state: PublicationState

    init(id: PublicationId) {
        _state = Live(id) { fava in fava.publication(id)! }
    }

    var body: some View {
        let record = state.record()
        List {
            Section("Note") { Text(record.event().content()) }
            Section("Signature") {
                Text(record.event().sig()?.toHex() ?? state.signingError()?.description() ?? "unsigned")
                    .font(.caption.monospaced())
                    .accessibilityIdentifier("signature")
            }
            Section("Relays") {
                ForEach(record.targets(), id: \.self) { relay in
                    Text(relay.asStr())
                }
                ForEach(record.answers(), id: \.relay) { answer in
                    Text(verbatim: "\(answer.relay.asStr()): \(answer.answer.message)")
                        .accessibilityIdentifier("answer")
                }
            }
        }
    }
}

extension RelayAnswer {
    /// What to show: the verdict, then the relay's own text.
    var message: String {
        switch self {
        case .accepted(let message): "accepted \(message)"
        case .refused(let message): "refused \(message)"
        }
    }
}
