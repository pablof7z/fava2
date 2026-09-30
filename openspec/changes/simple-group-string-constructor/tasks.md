## 1. Replace constructor and remove wrapper

- [ ] 1.1 Replace `SimpleGroup::new` with ID-string/relay-string inputs returning the existing Nostr error type, store the ID as String, and delegate relay conversion directly to `RelayUrl::parse`; verify literal construction, exact ID preservation, empty-ID refusal and parser-equivalent success/failure without local URL policy.
- [ ] 1.2 Remove `SimpleGroupId` and `SimpleGroupIdError`, change direct ID-bearing metadata/edit fields to ordinary strings, and adapt codecs/builders; verify saved/reference round trips, existing empty-row/parent/child omission, and unchanged tag ID text.

## 2. Migrate direct callers and verify the slice

- [ ] 2.1 Update package tests, README examples and the simple-groups e2e app to call the string constructor without prior wrapper construction or URL parsing solely for that call; verify all updated examples and e2e callers build, with no constructor aliases or input traits.
- [ ] 2.2 Run the documented targeted simple-groups package/README checks and e2e build; verify wrapper references are absent from source, tests and usage examples and that direct read/publish scope behavior is unchanged. Review the final diff against this constructor-only contract, retaining the separate settled multi-host requirement.
