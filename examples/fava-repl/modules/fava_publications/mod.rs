//! `fava_publications`: `PublicationState`, whose live value a terminal draws as a card, and
//! `PublicationRecord`.

pub(crate) mod publication_card;

use fava_publications::{PublicationState, RelayAnswer};

use super::{params, this};
use crate::convert;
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
                        "fail_on_refusal",
                        Some(Receiver::Ref),
                        params![("relay", "&RelayUrl"), ("messages", "&[String]"), ("error", "&str")],
                        "REPL only: fn fail_on_refusal(&self, relay: &RelayUrl, messages: &[String], error: &str)",
                        "Reports the supplied error when the selected relay refused with one of the exact messages.",
                        |call| {
                            let relay = call.relay_url(0)?;
                            let messages = call.convert(1, |value| convert::list(value, convert::text))?;
                            let error = call.convert(2, convert::text)?;
                            let state = this!(call, PublicationState);
                            if let Some(RelayAnswer::Refused { message }) = state.record.answers.get(&relay)
                                && messages.contains(message)
                            {
                                return Err(Failure::repl(error));
                            }
                            Ok(Value::Null)
                        },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::Console;
    use crate::engine::{Bindings, Engine};
    use crate::module::Registry;
    use crate::value::Native;
    use fava_publications::PublicationRecord;
    use fava_test_support::TestAccount;
    use std::sync::Arc;

    #[tokio::test]
    async fn fail_on_refusal_matches_the_selected_relays_exact_refusal_text() {
        let account = TestAccount::new("publication-refusal");
        let state = PublicationState {
            record: PublicationRecord {
                id: serde_json::from_str("\"00000000000000000000000000000001\"").unwrap(),
                event: Arc::new(account.note("Publication", 1).await),
                session: Some(account.public_key()),
                targets: Default::default(),
                answers: [
                    (
                        "wss://refusal.example".parse().unwrap(),
                        RelayAnswer::Refused {
                            message: "restricted: write denied".into(),
                        },
                    ),
                    (
                        "wss://acceptance.example".parse().unwrap(),
                        RelayAnswer::Accepted {
                            message: "restricted: write denied".into(),
                        },
                    ),
                    (
                        "wss://other.example".parse().unwrap(),
                        RelayAnswer::Refused {
                            message: "restricted: write denied until tomorrow".into(),
                        },
                    ),
                ]
                .into(),
                gave_up: Default::default(),
                routing_finished: true,
                stopped: false,
            },
            signing_error: None,
        };
        let bindings = Bindings::default();
        bindings.bind(
            "publication",
            Value::Native(Native::PublicationState(state)),
        );
        let mut engine = Engine::new(Arc::new(Registry::new(vec![fava_publications()])), bindings);
        let (console, _asks) = Console::new(false);
        for relay in ["refusal", "acceptance", "other", "unanswered"] {
            let line = format!(
                r#"$publication.fail_on_refusal("wss://{relay}.example", ["blocked", "restricted: write denied"], "Publication denied")"#
            );
            let result = engine
                .line(&line, 1, &console, true)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string());
            let expected = if relay == "refusal" {
                Err("Publication denied".to_owned())
            } else {
                Ok(())
            };
            assert_eq!(result, expected, "{relay}");
        }
        let original = engine
            .line(
                r#"$publication.require_accepted("wss://other.example")"#,
                1,
                &console,
                true,
            )
            .await
            .map(|_| ())
            .map_err(|error| error.to_string());
        assert_eq!(
            original,
            Err("wss://other.example: refused: restricted: write denied until tomorrow".into())
        );
    }
}
