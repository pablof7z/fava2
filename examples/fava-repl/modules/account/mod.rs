//! `fava_signer_local`: `LocalSigner`; and the REPL's `account` module, whose `follow` is a read
//! whose author is the current account. It needs a `Live::map` closure no line can write until
//! fava has a reactive follows filter (`docs/specs/e2e-apps.md`, A75 item 4).

use std::collections::BTreeSet;
use std::sync::Arc;

use fava::Filter;
use fava_primitives::{Kind, RelayUrl};
use fava_signer::Signer;
use fava_signer_local::LocalSigner;

use super::{native, params, this};
use crate::collect::collect_events;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{Collected, Native, Value};

/// `account`: `follow`.
pub(super) fn account() -> Module {
    Module::new("account").function(Function::sync(
        "follow",
        None,
        params![("kind", "Kind"), ("relay", "RelayUrl")],
        "pub fn follow(kind: Kind, relay: RelayUrl) -> Subscription",
        "A subscription to one kind on one relay whose author is the logged-in key; `$fava.log_in(..)` with another signer changes the authors of the same subscription and its relay demand.",
        |call| {
            let kind: Kind = call.kind(0)?;
            let relay: RelayUrl = call.relay_url(1)?;
            let authors = call
                .fava()
                .current_pubkey()
                .map(|key| key.iter().copied().collect::<BTreeSet<_>>());
            let (subscription, events, conversation) = collect_events(
                call.fava()
                    .subscribe(Filter::new().kinds(kind).authors(authors))
                    .only_on_relays([relay]),
            );
            Ok(Value::Native(Native::Subscription(Arc::new(
                Collected::new(subscription, events, conversation),
            ))))
        },
    ))
}

pub fn fava_signer_local() -> Module {
    Module {
        name: "fava_signer_local",
        types: vec![TypeBinding {
            name: "LocalSigner",
            widget: None,
            functions: vec![
                Function::sync(
                    "generate",
                    None,
                    params![],
                    "pub fn generate() -> Self",
                    "Generates a new random key.",
                    |_| Ok(native!(Signer, LocalSigner::generate())),
                ),
                Function::asynchronous(
                    "try_from",
                    None,
                    params![("bytes", "[u8; 32]")],
                    "fn try_from(bytes: [u8; 32]) -> Result<Self, fava_signer_local::Error>",
                    "Wraps a private key given as hex, nsec or a password-protected ncryptsec1; an error when it is not a valid secp256k1 private key.",
                    |call| async move {
                        let bytes = call.private_key(0).await?;
                        LocalSigner::try_from(bytes)
                            .map(|signer| native!(Signer, signer))
                            .map_err(|error| Failure::call(&error))
                    },
                ),
                Function::sync(
                    "public_key",
                    Some(Receiver::Ref),
                    params![],
                    "fn public_key(&self) -> PublicKey",
                    "The wrapped key's public key.",
                    |call| Ok(native!(PublicKey, this!(call, Signer).public_key())),
                ),
                Function::asynchronous(
                    "sign",
                    Some(Receiver::Ref),
                    params![("draft", "impl Into<EventBuilder>")],
                    "pub fn sign(&self, draft: impl Into<EventBuilder>) -> impl Future<Output = Result<Event, SignError>>",
                    "Finalizes the EventBuilder (its explicit fields are kept) or Event (becomes a fresh draft: author, creation time, id and signature replaced) as this signer and returns it signed. Signing as the logged-in signer is `$fava.sign(..)`.",
                    |call| async move {
                        let draft = call.convert(0, convert::draft)?;
                        let signing = Signer::sign(this!(call, Signer), draft);
                        signing
                            .await
                            .map(|signed| native!(Event, signed))
                            .map_err(|error| Failure::call(&error))
                    },
                ),
                Function::sync(
                    "private_key_bytes",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn private_key_bytes(&self) -> [u8; 32]",
                    "The private key bytes, as hex.",
                    |call| {
                        Ok(Value::Text(
                            this!(call, Signer)
                                .private_key_bytes()
                                .iter()
                                .map(|byte| format!("{byte:02x}"))
                                .collect(),
                        ))
                    },
                ),
            ],
        }],
        functions: Vec::new(),
    }
}
