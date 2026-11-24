# NIP-29 proof relay

This directory defines the isolated Croissant relay used by the iPhone proof. It listens only on
kind2 loopback port 3339 with fresh data at `/opt/fava-nip29-proof/data`. Caddy exposes it at
`wss://nip29.f7z.io/fava-proof` and leaves the existing `wss://nip29.f7z.io` relay unchanged.

The relay has its own generated identity. Test-client identities are local secret files outside
the checkout at `/Users/pablofernandez/.agents/home/fava2-nip29-proof/`; no secret material belongs
in this repository or service configuration.

The deployed Croissant binary has SHA-256
`31c715fa75571090385ee5c9be1de8dea369f399cdc4cff17464587152136f52`.

## Fixture

The active group is `iphone-proof-20261124-v2`. It is public, visible and open to joins, while
kind-9 chat posts require a member. Its allowed kinds include 9 and the NIP-29 group-management
kinds used to create the fixture and add the app signer.

`owner.nsec` owns the group, `member.nsec` is the app signer, and `outsider.nsec` is the independent
nonmember. The filenames are stable fixture paths. Their current contents are hex secret keys from
`nak key generate`, which `nak` accepts directly and the iPhone harness converts to nsec at launch.
The public keys can safely be read with `nak key public`, but private key values stay in the local
directory.

## Verification on 2026-11-24

- Caddy accepted the site configuration and both `caddy` and `fava-nip29-proof.service` were
  active. The service ran as `pablo` on loopback port 3339.
- `nak` read the NIP-11 document through `https://nip29.f7z.io/fava-proof` and a kind-9 `#h`
  query through the WSS endpoint returned the seeded message.
- `nak` created the group, set the member-write policy, added `member.nsec`, and read both owner
  and member records back through the relay.
- A signed kind-9 message from `member.nsec` was accepted and independently read over WSS.
- A signed kind-9 message from `outsider.nsec` was rejected by the relay with `blocked: unknown member`.
- The pre-existing root relay at `wss://nip29.f7z.io` passed NIP-11 and WebSocket checks before
  and after the proof route was installed.

Croissant also starts an internal pprof listener on loopback port 3337. That port is already used
by the root relay, so the proof service logs a bind diagnostic. Its NIP-29 listener on port 3339
and the public proof route remained healthy throughout verification.
