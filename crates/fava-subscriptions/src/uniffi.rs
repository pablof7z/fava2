//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! The module is public for the shared live wrappers another crate's projection names
//! ([`LiveBackfill`], [`LiveRelayRequests`]); the exported methods stay private to it.

use std::sync::Arc;

use fava_live::Live;
use fava_relay::Relay;
use fava_relay::uniffi::LiveReqProgress;

use crate::{Backfill, RelayRequest};

fava_uniffi::live!(
    /// A subscription's initial relay-read completion, live.
    pub LiveBackfill, copy Backfill
);

/// The relays a subscription is currently asking something of, live.
#[derive(::uniffi::Object)]
pub struct LiveRelayRequests {
    live: Live<Arc<[RelayRequest]>>,
}

impl LiveRelayRequests {
    /// Wraps the live relay-request list for the foreign side.
    pub fn new(live: Live<Arc<[RelayRequest]>>) -> Arc<Self> {
        Arc::new(Self { live })
    }
}

#[fava_uniffi::export]
impl LiveRelayRequests {
    /// The relay requests currently held by this subscription.
    pub fn snapshot(&self) -> Vec<Arc<RelayRequest>> {
        self.live.snapshot().iter().cloned().map(Arc::new).collect()
    }

    /// Wakes `listener` after each change until the returned `Listening` drops.
    pub fn listen(
        &self,
        listener: Arc<dyn fava_uniffi::LiveListener>,
    ) -> Arc<fava_uniffi::Listening> {
        fava_uniffi::listen(self.live.changes(), listener)
    }
}

#[fava_uniffi::export]
impl RelayRequest {
    /// The relay connection this REQ was opened on.
    #[uniffi::method(name = "relay")]
    fn uniffi_relay(&self) -> Arc<Relay> {
        Arc::new(self.relay.clone())
    }

    /// This relay's own `fava_relay::Req` progress, live.
    #[uniffi::method(name = "progress")]
    fn uniffi_progress(&self) -> Arc<LiveReqProgress> {
        LiveReqProgress::new(self.progress.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::time::Duration;

    use fava_live::Value;
    use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
    use fava_relay::{ClientMessage, Relay, RelayMessage, ReqProgress, ReqState};
    use fava_routing::FavaRouting;
    use fava_scope::Scope;
    use fava_transport_mock::MockTransport;
    use tokio::sync::Notify;

    use super::*;
    use crate::{FavaSubscriptions, SubscribeInput};

    struct Wakes(Notify);

    impl Wakes {
        fn new() -> Arc<Self> {
            Arc::new(Self(Notify::new()))
        }

        async fn next(&self) {
            tokio::time::timeout(Duration::from_secs(3), self.0.notified())
                .await
                .expect("listener woken in time");
        }
    }

    impl fava_uniffi::LiveListener for Wakes {
        fn changed<'life0, 'async_trait>(
            &'life0 self,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.0.notify_one();
            })
        }
    }

    fn owner_over(transport: &MockTransport) -> FavaSubscriptions {
        let transport = transport.clone();
        FavaSubscriptions::builder(
            Arc::new(move |url, _| {
                Relay::builder(
                    url.clone(),
                    Arc::new(transport.clone()),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
                .req_debounce(Duration::ZERO)
                .build()
            }),
            Arc::new(|task| task()),
        )
        .build()
    }

    #[test]
    fn live_backfill_reports_no_relays_when_relays_disabled() {
        let routing = FavaRouting::new();
        let owner = owner_over(&MockTransport::new());
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let mut input =
            SubscribeInput::new(filters.live(), Scope::default().with_use_relays(false));
        input.close_on_eose = true;

        let sub = owner.subscribe(input, &routing);
        assert_eq!(
            LiveBackfill::new(sub.backfill()).snapshot(),
            Backfill::NoRelays
        );
        assert!(LiveRelayRequests::new(sub.requests()).snapshot().is_empty());
    }

    #[tokio::test]
    async fn live_relay_requests_and_backfill_project_eose_and_close() {
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let routing = FavaRouting::new();
        let owner = owner_over(&transport);
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let mut input = SubscribeInput::new(
            filters.live(),
            Scope::default().with_exclusive_relays([relay_url.clone()]),
        );
        input.close_on_eose = true;

        let sub = owner.subscribe(input, &routing);
        let live_requests = LiveRelayRequests::new(sub.requests());
        let live_backfill = LiveBackfill::new(sub.backfill());

        assert_eq!(live_backfill.snapshot(), Backfill::Pending);
        let initial = live_requests.snapshot();
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].uniffi_relay().url(), &relay_url);
        let live_progress = initial[0].uniffi_progress();
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Pending,
                eose: false,
            }
        );

        let req_wakes = Wakes::new();
        let backfill_wakes = Wakes::new();
        let progress_wakes = Wakes::new();
        let _req_listening = live_requests.listen(req_wakes.clone());
        let _backfill_listening = live_backfill.listen(backfill_wakes.clone());
        let _progress_listening = live_progress.listen(progress_wakes.clone());

        let session = mock.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = mock.next_write().await.finish()
        else {
            panic!("expected REQ");
        };

        while live_progress.snapshot().state != ReqState::Active {
            progress_wakes.next().await;
        }
        assert!(!live_progress.snapshot().eose);

        session.reply(RelayMessage::Eose { subscription_id }).await;
        while live_backfill.snapshot() != Backfill::Complete {
            backfill_wakes.next().await;
        }
        while !live_requests.snapshot().is_empty() {
            req_wakes.next().await;
        }
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            }
        );
    }

    #[tokio::test]
    async fn live_relay_requests_projects_closed_reason_and_wakes_on_explicit_close() {
        let relay_url = RelayUrl::parse("wss://refusing.example").unwrap();
        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let routing = FavaRouting::new();
        let owner = owner_over(&transport);
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let mut input = SubscribeInput::new(
            filters.live(),
            Scope::default().with_exclusive_relays([relay_url.clone()]),
        );
        input.close_on_eose = true;

        let sub = owner.subscribe(input, &routing);
        let live_requests = LiveRelayRequests::new(sub.requests());
        let live_backfill = LiveBackfill::new(sub.backfill());
        let live_progress = live_requests.snapshot()[0].uniffi_progress();

        let req_wakes = Wakes::new();
        let progress_wakes = Wakes::new();
        let _req_listening = live_requests.listen(req_wakes.clone());
        let _progress_listening = live_progress.listen(progress_wakes.clone());

        let session = mock.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = mock.next_write().await.finish()
        else {
            panic!("expected REQ");
        };

        session
            .reply(RelayMessage::Closed {
                subscription_id,
                message: "restricted: members only".into(),
            })
            .await;
        while !matches!(live_progress.snapshot().state, ReqState::Closed(_)) {
            progress_wakes.next().await;
        }
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Closed("restricted: members only".into()),
                eose: false,
            }
        );
        assert_eq!(live_backfill.snapshot(), Backfill::Pending);
        assert_eq!(live_requests.snapshot().len(), 1);

        sub.close();
        while !live_requests.snapshot().is_empty() {
            req_wakes.next().await;
        }
    }
}
