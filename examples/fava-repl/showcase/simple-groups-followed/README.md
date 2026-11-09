# Groups followed people use

List groups bookmarked or administered by followed people, enriched with optional metadata.
Merge content from their bookmarked, administered or membered groups into the native feed.
Every selected row retains the person and original relay-bound handle. Public bookmark rows and
published positive member rows describe what these sources disclose, rather than a complete
membership directory.

The normal signed-in application input is `$fava.current_pubkey()`; see the
[module example](../../modules/fava_simple_groups/). The bundled `simple-groups-followed`
command uses that native live input when `$view_as` is unset, following login, logout and
account changes. This remote showcase takes a public key as
a read-only view input. It creates no signer and performs no authentication or publication as
that person. It uses the native query, feed and traffic widgets.

Run from the repository root:

```sh
tools/fava-repl -c /dev/null --var view_as=fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52 examples/fava-repl/showcase/simple-groups-followed/simple-groups-followed.fava
tools/fava-repl -c /dev/null --var view_as=3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d examples/fava-repl/showcase/simple-groups-followed/simple-groups-followed.fava
```

These are the public keys resolved for `_@f7z.io` and `_@fiatjaf.com`; the original identity
documents are in `fixtures`. Contact and bookmark reads use `purplepag.es`; public administrator
and member reads use `basspistol.org` and `pyramid.fiatjaf.com`. Metadata and content use each
selected handle's actual relay hints. Relay availability, state and response times may change.

The deterministic scenario uses native `MockTransport` with those original relay URL keys. It
executes the same bundled `simple-groups-followed` command through the normal REPL evaluator,
with authentic signed public events, and exercises direct administrator/member/discovery reads.
It preserves unknown metadata rows and proves original post IDs for both view inputs:

```sh
tools/bazelw test //examples/fava-repl:tests --test_arg=bindings::fava_simple_groups::replay --test_output=errors
```

This is captured-data replay. The [capture provenance](fixtures/README.md) records original
requests, sources and identities. Signed kind-10009 host URLs, event IDs and signatures are
unchanged. The [recorded run](RUN.md) distinguishes remote observations from replay results.
