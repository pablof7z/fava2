# Rewriting corpus tags forced an unrelated event content copy

Resolved on 2026-12-02 by deleting the standalone benchmark sample crate. Its `rewrite_tags`
helper used only kind and tags, but the caller cloned each template’s event content first.
