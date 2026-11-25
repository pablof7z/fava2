---
audit_concern: Lifetime and state
audit_crates: ["fava-encryption-store-fs", "fava-encryption-store"]
audit_subsystem: "Filesystem Cache Writes"
audit_violation: non-atomic-write
audit_summary: "Concurrent writes for one cache entry share a temporary file and can expose it before writing finishes."
audit_severity: Medium
---

# Concurrent writes can share the same unfinished cache file

Simultaneous writes for one cached decryption use the same temporary file. One writer can rename
the file while another still writes to it. Give every write its own temporary file or serialize
writes for that entry in the filesystem adapter. No partial file was reproduced.

[File adapter](../../crates/encryption-store/fs/src/lib.rs#L43) ·
[Store contract](../../crates/fava-encryption-store/src/lib.rs#L23)
