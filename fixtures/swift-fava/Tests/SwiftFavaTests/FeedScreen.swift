import Fava
import SwiftUI

// What an app writes for a feed screen whose rows show their authors' names. Everything outside
// `body` is a line of Rust API; nothing here sorts, filters, dedupes or branches on event data.

struct FeedScreen: View {
    let authors: PublicKeyValues

    @Held var feed: Feed

    init(authors: PublicKeyValues) {
        self.authors = authors
        _feed = Held { fava in
            Feed(subscriptions: [
                fava.subscribe(filters: [Filter().kinds(kinds: [1]).limit(limit: 50).authors(authors: authors)])
            ])
        }
    }

    var body: some View { NoteList(feed: feed) }
}

struct NoteList: View {
    let feed: Feed
    @Held var rows: FeedRows

    init(feed: Feed) {
        self.feed = feed
        _rows = Held(ObjectIdentifier(feed)) { _ in FeedRows(feed) }
    }

    var body: some View {
        List(rows) { row in
            NoteRow(event: row.event)
                .onAppear { if row.id == rows.last?.id { feed.loadOlder(count: 100) } }
        }
    }
}

struct NoteRow: View {
    let event: Event

    var body: some View {
        VStack(alignment: .leading) {
            AuthorName(key: event.pubkey())
            Text(event.content())
        }
    }
}

struct AuthorName: View {
    let key: PublicKey
    @Live var author: Profile?

    init(key: PublicKey) {
        self.key = key
        _author = Live(key) { fava in profile(fava: fava, key: key) }
    }

    var body: some View {
        Text(author?.displayName() ?? author?.name() ?? String(((try? encode(value: .npub(key))) ?? "").prefix(12)))
    }
}
