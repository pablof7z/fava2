# Quickstart: Simple Groups and NIP-51 Correctness

## Verification Commands

Run affected crate tests, doctests, downstream callers, and REPL script tests under Bazel:

```bash
tools/bazelw test \
  //crates/fava-nip51:... \
  //crates/fava-simple-groups:... \
  //crates/fava-follows:... \
  //crates/fava-blossom:... \
  //examples/fava-repl/modules/fava_simple_groups:...
```

And under Cargo:

```bash
cargo test -p fava-nip51 -p fava-simple-groups -p fava-follows -p fava-blossom
```

## Key Behaviors to Confirm

1. **Metadata flag pairs (`fava-simple-groups`)**:
   - `.private(false)` strips `["private"]`/`["public"]` and emits `["public"]`; `.private(true)` strips both and emits `["private"]`.
   - `.closed(false)` strips `["closed"]`/`["open"]` and emits `["open"]`; `.closed(true)` strips both and emits `["closed"]`.
2. **NIP-51 tag matching (`fava-nip51`)**:
   - `["e", id, "wss://a"]` and `["e", id, "wss://b"]` match on both add and remove (public and private).
   - Malformed `["group", "pizza"]` neither blocks adding `["group", "pizza", "wss://pizza.example"]` nor gets deleted when removing it.
   - Bare 1-cell `["p"]` and `["group"]` rows still match only identical tags.
3. **Canonical relay matching and truthful private visibility (`fava-simple-groups::List`)**:
   - `wss://pizza.example`, `wss://pizza.example/`, and `WSS://Pizza.Example/` match and deduplicate identically across public and private `group` and `r` rows.
   - `List::from(&undecrypted_ciphertext)` returns public items from `groups()`/`relays()` and `None` from `private_groups()`/`private_relays()`.
   - `List::from(&decrypted)` returns `Some(...)` from `private_groups()`/`private_relays()`.
4. **`#p` wire pushdown & clean admin roles (`fava-simple-groups`)**:
   - `simple_groups_admined_by` and `simple_groups_membered_by` send `#p` on every host `REQ`, send no host `REQ` when `people` is empty, keep `follows` discovery in the outer relay context, and still exclude unrelated `p` tags from returned roster events.
   - `["p", hex, ""]` decodes to `roles == []`.
5. **Out-of-scope deferrals preserved**:
   - `restricted`/`hidden` clear markers and kind-9007 `create_group` subgroup `parent` remain untouched pending live Croissant probing.
