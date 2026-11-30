# Napplets resolution showcase

Self-contained end-to-end walkthrough of [`fava_napplets`](../../modules/fava_napplets/README.md)
composed with `fava_nip19`, `fava_follows`, and `fava_blossom` against disposable local Nostr
relays and disposable loopback Blossom servers (no external network required).

Run it from the repository root:

```sh
tools/fava-repl examples/fava-repl/showcase/napplets-resolve/napplets-resolve.fava
```

Or piped headless:

```sh
tools/fava-repl -c /dev/null < examples/fava-repl/showcase/napplets-resolve/napplets-resolve.fava
```

## What it proves

1. **Pure decoding & NIP-5D hardening (`NappletManifest::from_event`)**: decodes `35129` named,
   `15129` root, and `5129` snapshot manifests with `R`/`O` capabilities, `z` archetypes, `i`
   intents, normalized `server` origins, `icon` (`.extension`), `screenshot`, `preview`,
   `source`/`source-commit`/`source-archive`, `5129` `a`/`A` lineage, and preserved unknown tags;
   rejects wrong kinds, NIP-5A `aggregate` `x` markers, and invalid `d` tags; ignores malformed
   optional tags and non-origin `server` URLs.
2. **NAP-INTENT & shell policy helpers**: proves `NappletConvention`, `eligible_intents`,
   `supports_intent`, `missing_capabilities`, `is_supported_by`, `exposed_capabilities`,
   `is_intent_handler_for`, and colored `napplet_card` / `napplet_check_card`.
3. **Live resolution, replacement, and NIP-09 deletion**: resolves a `35129` manifest live with
   `NappletWidget`, verifies live replacement (`v1 -> v2` updates `artifact_hash`), and verifies
   NIP-09 kind `5` deletion retracts a manifest cleanly.
4. **NIP-19 relay-hint resolution & lineage queries**: resolves a `5129` snapshot hosted only on a
   hint relay via `Nip19::encode_event` -> `parse_napplet_target` ->
   `$fava.napplet($ref).on_relays($hints).start()`, and queries `napplet_snapshots(parent)` (`#a`)
   and `napplet_lineage(root)` (`#A`).
5. **Composable discovery & reactive follow graph**: proves `napplets_by` (living `15129` +
   `35129` only), `napplets(manifest_filter()...)` (all 3 kinds), `NappletFilterExt`
   (`.archetypes`, `.intents`, `.required_capabilities`, `.optional_capabilities`), reactive
   `$fava.napplets_by($fava.follows($bob))` follow/unfollow, and cache-only `$fava.query($ref.filter())`.
6. **Blossom artifact handoff with fallback**: downloads and SHA-256-verifies the resolved
   manifest's `/index.html` through `$fava.blossom_download($m.artifact_hash).servers($m.servers).author($m.pubkey).bytes()`,
   falling back automatically from a 503 manifest `server` hint to the publisher's kind `10063`
   Blossom server list.
