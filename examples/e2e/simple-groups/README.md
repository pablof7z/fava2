# simple-groups

NIP-29 groups on their host relays, driven from a REPL. You create a group, change its
metadata and members, post one event into several groups, watch what the host says the
group is, and see which relay sent what. The commands are the shared ones of
[`e2e-repl`](../../crates/e2e-repl/README.md) plus `/group`.

```sh
examples/e2e/simple-groups/run.sh                                 # a person types
examples/e2e/simple-groups/run.sh < examples/e2e/simple-groups/scripts/groups.txt
```

`run.sh` starts the fixture's relays: two independently keyed NIP-29 group relays and a
permissive relay whose NIP-11 document starts without a `self` key. It gives their addresses
to the REPL as `$env.FAVA_E2E_NIP29_RELAY_A_URL`, `$env.FAVA_E2E_NIP29_RELAY_B_URL` and
`$env.FAVA_E2E_NIP11_RELAY_URL`, the key the third will name as `$env.FAVA_E2E_NIP11_HOST_NSEC`,
and the socket that makes it name that key as `$env.FAVA_E2E_NIP11_CONTROL_SOCKET`.

## A session

```text
> $me = /key generate
> /account add-signer $me.secret_key
> /account select $me.public_key
> /group create photos $env.FAVA_E2E_NIP29_RELAY_A_URL
> /group state photos $env.FAVA_E2E_NIP29_RELAY_A_URL
{"states":[{"relay":"…","metadata_id":"…","metadata_author":"<the relay's own key>","name":"photos",…}],"revision":…}
> /group metadata photos $env.FAVA_E2E_NIP29_RELAY_A_URL --name "Photography"
> /group state photos $env.FAVA_E2E_NIP29_RELAY_A_URL --name Photography
> $post = /group post "hello" --kind 1 --group photos $env.FAVA_E2E_NIP29_RELAY_A_URL --group art $env.FAVA_E2E_NIP29_RELAY_B_URL
> /group content photos $env.FAVA_E2E_NIP29_RELAY_A_URL --kind 1 --event $post.event_id
```

The group relays ask for NIP-42 AUTH. Every REPL answers a challenge as the account the
relay requires, or else as the current account.

`/group state` opens the state operation the first time it names a group, and keeps it, so a
later call reads what the relay has sent since. `--now` reads without waiting, and a group with
no metadata yet reads `"states":[]`. Each host's state counts only events signed by the
key that host's NIP-11 document names.

## The Rust behind it

Group state and content are live values over a group's selected host relays; management events are
builders published to those hosts:

```rust
let group = SimpleGroup::new("photos", [host.as_str(), "wss://other.example"])?;

let states = state_of(&fava, BTreeSet::from([group.clone()]))?; // Live<Vec<SimpleGroupState>>
let notes = events_in(&fava, BTreeSet::from([group.clone()]), Filter::new().kind(Kind::TextNote))?;

// A management builder carries its group's `h` tag; a post gets one per group, added by `tag_value`.
fava.scoped(scope([&group]))?.publish(edit_metadata(&group, MetadataEdit { name: Some(name), ..Default::default() }))?;
let post = EventBuilder::new(Kind::TextNote, "hello").tag_value(a.clone())?.tag_value(b.clone())?;
fava.scoped(scope([&a, &b]))?.publish(post)?;

let saved = saved_by(&fava, Live::fixed(BTreeSet::from([author])))?; // Live<BTreeSet<SimpleGroup>>
```

Waiting is `e2e_repl::wait_until(&mut live, |value| ...)`. What one relay sent is
`e2e_repl::sent_by`, a subscription that asks only that relay. The relay's key is
`fava.relays().relay(url, None).nip11()`, whose value holds `self_key`.

## Commands

```text
/group create <id> <relay>
/group metadata <id> <relay> [--name <text>] [--about <text>]
/group put-user <id> <relay> <key>... [--role <name>]...
/group post <content> --kind <n> --group <id> <relay> [--group <id> <relay>]...
/group state <id> <relay> [--name <text>] [--member <key>] [--now]
/group release <id> <relay>
/group content <id> <relay> --kind <n> [--event <id>]
/group host-key <relay> [--absent]
/group sent-by <relay> <event>
/group saved <author> [--group <id> <relay>]... [--after <revision>]
/group enable-host-key <socket>
```

Plus `/key`, `/account` and `/event` from `e2e-repl`. A saved-groups list is an ordinary
kind-10009 event: `/event publish "" --kind 10009 --relay <url> --tags group <id> <relay>`.

## Automated run

`scripts/groups.txt` runs five scenarios against the `simple-groups` fixture profile:

- **Management.** Two groups on two relays are created and read back through their hosts'
  own keys; a metadata edit and a membership change appear in the state shown; each
  state event is signed by the key in its host's NIP-11 document, the host sent it and the
  other group relay did not.
- **One event, two groups.** One kind-1 event tagged for a group on each relay is accepted by
  both, appears in each group's content with its signature verified and both `h` tags, and
  each relay sent it.
- **Saved groups.** A newer kind-10009 list replaces the older one in `saved_by`, and its
  revision grows each time.
- **One group, two hosts.** One selected ID is created on both relays; its state result lists
  both relay identities and their distinct metadata names and authors. Use `--on-relay <url>`
  on a group command to select an additional host. `/group state` returns `states` and `revision`,
  with one entry per host that has usable state.
- **Qualification.** A host-signed and a foreign-signed kind-39000 event reach the third relay,
  which sends both, while the group shows nothing: its document has no `self`. The fixture then
  serves `self`; the state operation is released, so the relay's connection closes, and a new
  one connects anew, fetches the document again and shows only the host's event.

Cargo: `cargo test -p fava2-simple-groups --locked --test e2e`, with
`FAVA_E2E_ORDINARY_RELAY_BIN`, `FAVA_E2E_GROUP_RELAY_BIN` and `FAVA_E2E_NIP01_WIRE_BIN` naming
the prepared executables ([testing](../../../docs/testing.md)). Bazel:
`//examples/e2e/simple-groups:e2e`. Both pipe `scripts/groups.txt` to the binary under
`run-supervised.py` with the `simple-groups` profile, and fail if any script line did not run,
so a person runs what the suite checks.
