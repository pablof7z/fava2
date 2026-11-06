import Fava
import SwiftUI
import os

struct Tabs: View {
    var body: some View {
        TabView {
            Home().tabItem { Label("Home", systemImage: "house") }
            Account().tabItem { Label("Account", systemImage: "person") }
            Relays().tabItem { Label("Relays", systemImage: "antenna.radiowaves.left.and.right") }
        }
    }
}

/// The seed account's follows' notes. Rust owns the follow list; the input is a constant.
struct Home: View {
    var body: some View {
        NavigationStack {
            NotesList("home") { fava in fava.follows(.keys([seed])) }
                .navigationTitle("Home")
                .navigationDestination(for: PublicKey.self) { ProfileScreen(key: $0) }
        }
    }
}

/// Starts read-only, so it offers a key; once the session can sign it shows the logged-in key's own
/// notes and composes.
struct Account: View {
    @Environment(\.fava) private var fava
    @Live var canSign: Bool
    @State private var composing = false
    @State private var failure: String?

    init() {
        _canSign = Live("canSign") { fava in fava.canSign() }
    }

    var body: some View {
        NavigationStack {
            Group {
                if canSign {
                    NotesList("own") { fava in .live(fava.currentPubkey()) }
                } else {
                    VStack {
                        Button("Create a key") {
                            do {
                                let signer = LocalSigner.generate()
                                try signer.privateKeyBytes().write(to: keyFile)
                                fava?.logIn(.signer(signer: signer.signer()))
                            } catch {
                                failure = error.localizedDescription
                            }
                        }
                        if let failure { Text(failure).foregroundStyle(.red) }
                    }
                }
            }
            .navigationTitle("Account")
            .navigationDestination(for: PublicKey.self) { ProfileScreen(key: $0) }
            .toolbar {
                if canSign {
                    Button("Compose", systemImage: "square.and.pencil") { composing = true }
                }
            }
            .sheet(isPresented: $composing) { Compose() }
        }
    }
}

/// Marks each row appearance for the scroll measurement, which counts the profile subscriptions
/// (`Observed.init`) opened per appearance.
private let appearances = OSSignposter(subsystem: "fava2.showcase", category: "rows")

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
                .onAppear {
                    appearances.emitEvent("row appeared")
                    if rows.reachesBoundary(row) {
                        appearances.emitEvent("load older")
                        rows.feed.loadOlder(count: 100)
                    }
                }
        }
        .accessibilityIdentifier("notes")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Text("\(rows.items.count) notes").font(.caption).accessibilityIdentifier("count")
            }
        }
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
        .accessibilityElement(children: .contain)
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
            .accessibilityIdentifier("author")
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

/// How many REQs are open across the relays, as Rust counts them.
struct Relays: View {
    @Live var open: UInt64

    init() {
        _open = Live("openRequests") { fava in fava.openRequests() }
    }

    var body: some View {
        NavigationStack {
            List {
                LabeledContent("Open REQs") { Text(verbatim: String(open)).accessibilityIdentifier("open-requests") }
            }
            .navigationTitle("Relays")
        }
    }
}

/// Type a note and publish it; the publication's state shows the signature when signing is done and
/// each relay's answer as the relay sent it.
struct Compose: View {
    @Environment(\.fava) private var fava
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var published: LivePublication?
    @State private var failure: String?

    var body: some View {
        NavigationStack {
            Group {
                if let published {
                    PublicationStatus(published)
                } else {
                    Form {
                        TextField("What is on your mind?", text: $text, axis: .vertical)
                            .accessibilityIdentifier("note-text")
                        if let failure { Text(failure).foregroundStyle(.red).accessibilityIdentifier("failure") }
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
                            guard let fava else { return }
                            do {
                                let id = try fava.publish(.builder(EventBuilder().kind(1).setContent(text))).start()
                                published = fava.publication(id)
                            } catch {
                                failure = error.localizedDescription
                            }
                        }
                    }
                }
            }
        }
    }
}

struct PublicationStatus: View {
    @Live var state: PublicationState

    init(_ publication: LivePublication) {
        _state = Live(ObjectIdentifier(publication)) { _ in publication }
    }

    var body: some View {
        let record = state.record()
        List {
            Section("Note") { Text(record.event().content()) }
            Section("Signature") {
                Text(state.signature()).font(.caption.monospaced()).accessibilityIdentifier("signature")
            }
            Section("Relays") {
                ForEach(record.deliveries(), id: \.relay) { delivery in
                    Text(verbatim: "\(delivery.relay.asStr()): \(delivery.status)")
                        .accessibilityIdentifier("delivery")
                }
            }
        }
    }
}
