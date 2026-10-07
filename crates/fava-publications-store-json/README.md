# fava-publications-store-json

The JSON adapter for `fava-publications`. The app supplies a directory. Each
nonterminal publication has one `<publication-id>.json` file in it. Saving a
terminal record removes that file immediately. A missing directory loads as an
empty store.

Publication state transitions and terminal classification belong to
`fava-publications`; this crate owns only the file representation and its
retention choice.
