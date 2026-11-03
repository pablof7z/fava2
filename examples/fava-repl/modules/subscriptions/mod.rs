//! The `subscriptions` showcase: no module of its own, since `Fava::subscribe`, its builder and
//! `Subscription` are the `fava` module. It holds the card a `Subscription` is drawn as, and the
//! scripts and README of the subscription showcase.

mod subscription_card;

pub(crate) use subscription_card::{Ending, SubscriptionCard};
