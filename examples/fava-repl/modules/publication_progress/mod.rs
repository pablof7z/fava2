//! `fava_publications`: `PublicationState`, whose live value a terminal draws as a card, and
//! `PublicationRecord`.

pub(crate) mod publication_card;

use super::{params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::Value;
use publication_card::Card;

pub fn fava_publications() -> Module {
    Module::new("fava_publications")
        .with_type(TypeBinding::new("PublicationState", Vec::new()).with_widget(Card))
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
