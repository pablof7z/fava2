# Concurrent writes can share the same unfinished cache file

**Confirmed shared destination in source.** The file-backed encryption store says a reader never
sees half a saved answer. It writes to a temporary path and then renames that path into place. In
one process, writes for the same stored answer choose the same temporary path. One write can
therefore rename that file while another write still uses it. The usual argument for a complete
rename assumes that each writer has its own unfinished file. The store also drops write errors,
as its optional-cache contract permits. The audit did not observe a partial file in a running app.
[File adapter](../../crates/encryption-store/fs/src/lib.rs#L43) ·
[Store contract](../../crates/fava-encryption-store/src/lib.rs#L23)

**Advice.** Let the file adapter own the complete-write guarantee. Give each overlapping write its
own temporary file, or make the adapter serialize writes for the same stored answer. Check the
chosen behavior with a controlled overlapping read and write. Keep the change local to the file
adapter. This concerns principles II and IV.
