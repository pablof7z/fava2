# Captured public simple-group examples

Public read-only capture on 2026-11-09. Capture files were last written between
2026-11-09T11:17:15.074728Z and 2026-11-09T11:17:42.608836Z.
No events were published, signed, edited, or authenticated to a relay.

Each `.jsonl` contains exactly one original signed event, including all its tags.
All twelve captured events passed `nak verify` together after capture.
The `.stderr` files retain the connection output of the corresponding capture.
These are observed public records from the named sources, not a complete network snapshot.

## Identities

- `_@f7z.io`: `fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52`.
  Raw identity document: `nip05-f7z.json`, fetched from
  `https://f7z.io/.well-known/nostr.json?name=_`.
- `_@fiatjaf.com`: `3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d`.
  Raw identity document: `nip05-fiatjaf.json`, fetched from
  `https://fiatjaf.com/.well-known/nostr.json?name=_`.
- Setto: `3f11abb2e235da2d4dda5d6deb2f123173476a745a3ca56895a1d0f632a42f40`.
  `setto-profile.jsonl` is the signed kind-0 profile naming this pubkey `setto`.

## Complete example chains

1. `fiatjaf-follows.jsonl` follows Setto. Setto's kind-10009 bookmark event includes
   `goostublargh` at `wss://basspistol.org`. That host's kind-39001 and kind-39002
   state also names Setto as an admin and member of this group. The group's
   kind-39000 metadata names it “𝕸𝖎𝖝 𝕿𝖆𝖕𝖊”. Original kind-9 and kind-11 content
   events by Setto are included.
2. `f7z-follows.jsonl` follows fiatjaf. Fiatjaf's kind-10009 event bookmarks
   `oycleloughr` at `wss://pyramid.fiatjaf.com`; that host's kind-39001 and
   kind-39002 state names fiatjaf as an admin and member.

All eight identity-to-follow-to-bookmark/admin/member inclusion checks were checked
against the raw captured event tags. The root contact events contain 1,057 distinct
`p` keys for f7z and 200 for fiatjaf, as observed in these captures.

## Capture sources

| Files | Source | Request used for final capture |
| --- | --- | --- |
| `f7z-follows.jsonl` | `wss://purplepag.es` | kind 3, author f7z, limit 1 |
| `fiatjaf-follows.jsonl` | `wss://purplepag.es` | kind 3, author fiatjaf, limit 1 |
| `setto-bookmarks.jsonl` | `wss://purplepag.es` | kind 10009, author Setto, limit 1 |
| `fiatjaf-bookmarks.jsonl` | `wss://purplepag.es` | kind 10009, author fiatjaf, limit 1 |
| `setto-profile.jsonl` | `wss://purplepag.es` | kind 0, author Setto, limit 1 |
| `setto-admin-goostublargh.jsonl` | `wss://basspistol.org` | exact event ID `6471fb75a1dc2777b6525796fddf9d53e472e3009039fba421a555988178adf4` |
| `setto-member-goostublargh.jsonl` | `wss://basspistol.org` | exact event ID `1c3fd4649526140d69c8032f703643e2913598fee2a3b1c93a73334abf4b2e63` |
| `goostublargh-metadata.jsonl` | `wss://basspistol.org` | exact event ID `ab5237e95c27372a99c6a28fec4661a9050401be69394208d58798abc60e4a7f` |
| `goostublargh-content9.jsonl` | `wss://basspistol.org` | exact event ID `30d1eeeeac6d2b3e672842d028212e7a0a6e5ad76e88c2c3db6b5096a4376605` |
| `goostublargh-content11.jsonl` | `wss://basspistol.org` | exact event ID `2829fd1c553e32b19904b781c6cfe41f385c287fb7ba370679dd92a9e0ca7df1` |
| `fiatjaf-admin-oycleloughr.jsonl` | `wss://pyramid.fiatjaf.com` | exact event ID `c65a51d58ea01193af7f02d9c1e2196ddac42e0034077902971d49b4f6f03a63` |
| `fiatjaf-member-oycleloughr.jsonl` | `wss://pyramid.fiatjaf.com` | exact event ID `1d6cdb4d987529d13f38169b8fd1d58a1f748fe66d85f164f67b21475613d325` |

The first attempted exact-ID requests against `purplepag.es` returned no events.
Author-plus-kind requests returned the expected signed events and were used for
the final files; an ID-only fetch from that source is therefore not assumed to work.

For the first chain, the contact event is
`7b3dd219d292d47f0daf4b71f9d6606fb18e153a2c2d086284566ba8605eedd8`,
and the Setto bookmark event is
`a1f8e023fd3229b45fdc51da0328852f84db1e95e159db7cfd7c3d20a1c02061`.
For the second chain, the contact event is
`be253dc7d6e3bf646fb9ac612b17362eb22e4405bd49b72e6c42fb96d9eb1554`,
and the fiatjaf bookmark event is
`be88d1285078ae164a5b595fa85c762302f418d8c420e8c92c493e8d917994fb`.

Live availability may change. Serving these captured original events in a fixture
would be a replay of public records, not evidence of current remote relay policy or
authorization enforcement.

## Additional original events for the second content path

Read-only requests on 2026-11-09 before 16:58 UTC also fetched two unchanged original signed
events from `wss://pyramid.fiatjaf.com`, preserving the second identity-to-group content chain:

| File | Request | Event ID |
| --- | --- | --- |
| `oycleloughr-metadata.jsonl` | `nak req -k 39000 -t d=oycleloughr -l 1 wss://pyramid.fiatjaf.com` | `0fcb60b608ae22dd07a82d400bb99c37f04d75d20df645c7a335ddf24d956d7d` |
| `oycleloughr-content9.jsonl` | `nak req -k 9 -k 11 -t h=oycleloughr -l 2 wss://pyramid.fiatjaf.com` (first returned event) | `ae14759ca862bcebf10019d962a02c46e99ebb39632de08b17b9352e1e580a82` |

Together these fourteen original events exercise both public viewers in the native mock replay.
The mock is keyed by each source's original URL; signed bookmark host hints are never rewritten.
