import Fava
import SwiftUI

// What an app writes for a feed screen whose rows show their authors' names. Everything outside
// `body` is a line of Rust API; nothing here sorts, filters, dedupes or branches on event data.

struct FeedScreen: View {
    @Held var rows: FeedRows

    /// The authors are the screen's input: another list makes another feed.
    init(authors: [PublicKey]) {
        _rows = Held(authors) { fava in
            FeedRows(Feed(subscriptions: [
                fava.subscribe([Filter().kinds([1]).limit(50).authors(.keys(authors))])
            ]))
        }
    }

    var body: some View {
        List(rows.items) { row in
            NoteRow(event: row.event)
                .onAppear { if row.id == rows.items.last?.id { rows.feed.loadOlder(count: 100) } }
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
        _author = Live(key) { fava in fava.profile(key) }
    }

    var body: some View {
        // The name is Rust's (`nameToShow`); the placeholder is the app's choice of shortening.
        Text(author?.nameToShow() ?? String(((try? encode(value: .npub(key))) ?? "").prefix(12)))
    }
}
