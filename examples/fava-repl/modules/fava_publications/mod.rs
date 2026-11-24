//! `fava_publications`: `PublicationState`, whose live value a terminal draws as a card, and
//! `PublicationRecord`.

pub(crate) mod publication_card;

use fava_publications::{PublicationState, RelayAnswer};

use super::{params, this};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::Value;
use publication_card::Card;

/// Whether this publication attempt has finished, including failure to sign.
fn finished(state: &PublicationState) -> bool {
    state.record.is_terminal() || state.signing_error.is_some()
}

pub fn fava_publications() -> Module {
    Module::new("fava_publications")
        .with_type(
            TypeBinding::new(
                "PublicationState",
                vec![
                    Function::sync(
                        "finished",
                        Some(Receiver::Ref),
                        params![],
                        "REPL only: fn finished(&self) -> bool",
                        "Whether the publication attempt finished or could not sign.",
                        |call| Ok(Value::Bool(finished(this!(call, PublicationState)))),
                    ),
                    Function::sync(
                        "require_accepted",
                        Some(Receiver::Ref),
                        params![("relay", "&RelayUrl")],
                        "REPL only: fn require_accepted(&self, relay: &RelayUrl)",
                        "Reports a signing failure, the selected relay's refusal or that it has not answered.",
                        |call| {
                            let relay = call.relay_url(0)?;
                            let state = this!(call, PublicationState);
                            if let Some(error) = &state.signing_error {
                                return Err(Failure::repl(format!("Signing failed: {error}")));
                            }
                            match state.record.answers.get(&relay) {
                                Some(RelayAnswer::Accepted { .. }) => Ok(Value::Null),
                                Some(answer) => Err(Failure::repl(format!("{relay}: {answer}"))),
                                None => Err(Failure::repl(format!("{relay}: no answer recorded"))),
                            }
                        },
                    ),
                ],
            )
            .with_widget(Card),
        )
        .with_type(TypeBinding::new(
            "PublicationRecord",
            vec![
                Function::sync(
                    "is_terminal",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn is_terminal(&self) -> bool",
                    "Whether delivery has ended: stopped, or signed with routing finished and every target answered.",
                    |call| Ok(Value::Bool(this!(call, PublicationRecord).is_terminal())),
                ),
                Function::sync(
                    "accepted_relays",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn accepted_relays(&self) -> BTreeSet<RelayUrl>",
                    "The relays whose answer is an acceptance.",
                    |call| {
                        Ok(Value::List(
                            this!(call, PublicationRecord)
                                .accepted_relays()
                                .iter()
                                .map(|relay| Value::Text(relay.to_string()))
                                .collect(),
                        ))
                    },
                ),
            ],
        ))
}
