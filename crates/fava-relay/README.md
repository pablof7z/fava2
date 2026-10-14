# Fava relay

One relay's Nostr wire work: REQ and EVENT frames, and its NIP-11 document.

`Relay::nip11()` is a live value. It starts one HTTP fetch on first observation, retains the
document on the relay, and fetches again on each WebSocket connection opened afterwards; observing
it never opens a WebSocket. `Transport::document(url)` is the adapter boundary for that HTTP request.
