//! Account selection, signing, publication and a read whose author follows account selection.
//!
//! The session is fava's own API, evaluated at a prompt or from a script. This app adds one
//! module of its own, `account`, with `follow`: a live read needs a `Live::map` closure, which
//! no REPL line can write.
use std::collections::BTreeSet;
use std::process::ExitCode;
use std::sync::Arc;

use e2e_repl::{App, Collected, Function, Module, Native, Value, collect_events, params};
use fava::Scope;
use fava_primitives::{Kind, RelayUrl};

struct AccountApp;

impl App for AccountApp {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_primitives(),
            account(),
        ]
    }
}

fn account() -> Module {
    Module::new("account").function(Function::sync(
        "follow",
        None,
        params![("kind", "Kind"), ("relay", "RelayUrl")],
        "pub fn follow(kind: Kind, relay: RelayUrl) -> Subscription",
        "A subscription to one kind on one relay whose author is the default scope's current account; `$fava.apply(..)` with another signer changes the authors of the same subscription and its relay demand.",
        |call| {
            let kind: Kind = call.kind(0)?;
            let relay: RelayUrl = call.relay_url(1)?;
            let authors = call
                .fava()
                .defaults()
                .map(|defaults| defaults.account().into_iter().collect::<BTreeSet<_>>());
            let (subscription, events) = collect_events(
                &call
                    .fava()
                    .scoped(Scope::new().with_exclusive_relays([relay])),
                e2e_repl::live_author_filters(kind, authors),
            );
            Ok(Value::Native(Native::Subscription(Arc::new(
                Collected::new(subscription, events),
            ))))
        },
    ))
}

fn main() -> ExitCode {
    e2e_repl::run::<AccountApp>()
}
