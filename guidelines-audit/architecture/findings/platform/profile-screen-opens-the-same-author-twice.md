# The profile screen opens the same author twice

**Confirmed from source.** `ProfileScreen` owns a live profile to display the author's about
field. Its child `AuthorName` creates another live profile for the same key and `Fava`, solely to
display the name. Each call reaches `fava-profile` and starts an independent subscription with
its own retained newest event. Relay request sharing can combine network requests. It cannot
undo the second view, cache initialization, listener and projection the screen opens.
[Two Swift views and their lookups](../../../../examples/fava-showcase/ios/Sources/Tabs.swift#L121-L154) ·
[Swift lookup](../../../../crates/fava-profile/swift/FavaProfile.swift#L1-L9) ·
[Subscription ownership](../../../../crates/fava-profile/src/lib.rs#L40-L73)

**Keep or cut.** Keep `AuthorName`'s self-contained lookup where list rows need it on their own.
On the profile screen, draw the name and about field from the one profile the screen already
holds. Keep name selection with `fava-profile` and placeholder presentation in the Swift view.
This does not require a second library query API or a global profile-view cache. The existing
navigation test checks that requests are released. It does not distinguish two local views served
by one relay request.
[Navigation test](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L68-L115)
