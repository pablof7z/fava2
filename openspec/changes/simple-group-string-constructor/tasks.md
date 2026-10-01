## 1. Replace constructor and remove wrapper

- [x] 1.1 Replace `SimpleGroup::new` with an ID string and always a relay-string collection, store String ID and Vec<RelayUrl>, and delegate each string directly to `RelayUrl::parse` using its existing error; verify singleton/multiple construction, exact ID and first-occurrence host order, empty ID/collection refusal and parser-equivalent errors without local URL policy.
- [x] 1.2 Remove `SimpleGroupId` and `SimpleGroupIdError`, change metadata/edit IDs to ordinary strings, and adapt codecs/builders; verify saved rows become singleton selections without automatic merging, naddr round trips retain all selected hints, existing malformed-row omission remains, and tag ID text is unchanged.

## 2. Reconcile selected-host operations

- [x] 2.1 Flatten each selected host collection in group reads and publication scope while keeping existing tagging/publishing primitives; verify one ID is read from both selected hosts and the same tagged event is sent to all selected hosts without unselected routing. Do not include the separate cross-group filter-pairing repair.
- [x] 2.2 Project state per selected host and identify its relay in each result; verify divergent host metadata/membership remain separate, host key changes update only the corresponding projection, and a host lacking key/state does not hide the other host's result.

## 3. Migrate direct callers and verify the slice

- [x] 3.1 Update package tests, README examples and the simple-groups e2e app to use relay arrays, display per-host state and exercise a multi-host group; verify examples and direct callers build without ID wrappers, scalar overloads or custom input traits.
- [x] 3.2 Run documented targeted simple-groups package/README checks and the e2e multi-host scenario; verify no wrapper/scalar-host API remains, all selected hosts are read/published, and reference/state host information is preserved. Review the final diff against this bounded construction-and-direct-consumers contract.

Verification: fresh Bazel package tests (12), README doctests, simple-groups multi-host e2e and reactive-feed e2e passed. Scoped Bazel fmt-check and clippy passed. Independent source/design and final test-delta reviews approved. URL conversion remains delegated to the existing parser; repeated parsed hosts are selected once in first-occurrence order. No new public type or dependency replaces the two removed ID types.
