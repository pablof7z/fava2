//! Characterization and scaling tests for O(1) indexed relay routing in `fava-relay`.

use std::sync::Arc;
use std::time::Duration;

use fava_event_model::EventInput;
use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, PublicKey, RelayUrl};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, ClientMessage, Relay, RelayAuthState, RelayMessage, ReqOptions,
};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

fn pk(n: u32) -> PublicKey {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    PublicKey::from_byte_array(bytes)
}

fn noop_input() -> EventInput {
    EventInput {
        record: Arc::new(|_, _| {}),
        settled: Arc::new(|task| task()),
    }
}

#[tokio::test(start_paused = true)]
async fn sustained_cancellation_before_admission_still_closes_old_sub_at_captured_deadline() {
    let url: RelayUrl = "wss://sustained.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::from_millis(5))
        .build();

    // Expose O before the experiment.
    let old_req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
        ReqOptions::default(),
    );
    mock.next_connect().await.accept();
    tokio::time::advance(Duration::from_millis(5)).await;
    let old_id = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected REQ for O, got {other:?}"),
    };
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }

    // t=0: start sole pending P0 (sets first-write batch deadline = t+5ms).
    let mut pending_p = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(1000))],
        ReqOptions::default(),
    );
    tokio::task::yield_now().await;

    // t=1: drop O (no handoff) -> captures admit_at = t=5ms.
    tokio::time::advance(Duration::from_millis(1)).await;
    drop(old_req);
    tokio::task::yield_now().await;

    // t=4: drop P0 and place unrelated P1 before t=5 -> resets first-write deadline to t=9ms,
    // while O's captured admit_at stays t=5ms!
    tokio::time::advance(Duration::from_millis(3)).await;
    drop(pending_p);
    pending_p = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(1001))],
        ReqOptions::default(),
    );
    tokio::task::yield_now().await;

    // Advance 1ms to t=5ms: CLOSE O must fire while P1 is still pending!
    tokio::time::advance(Duration::from_millis(1)).await;
    let msg = mock.next_write().await.finish();
    assert!(
        matches!(msg, ClientMessage::Close { ref subscription_id } if subscription_id == &old_id),
        "expected CLOSE O at t=5ms, got {msg:?}"
    );

    // Continue sustained cancellations every 4ms for 101 iterations: no cancelled P ever writes!
    for i in 2..103u32 {
        tokio::time::advance(Duration::from_millis(4)).await;
        drop(pending_p);
        pending_p = relay.request(
            vec![FilterSnapshot::new()
                .kind(KIND_METADATA)
                .author(pk(1000 + i))],
            ReqOptions::default(),
        );
        tokio::task::yield_now().await;
    }

    // Finally let the last P mature (5ms) and verify ONLY the last P goes on the wire.
    tokio::time::advance(Duration::from_millis(5)).await;
    let final_msg = mock.next_write().await.finish();
    assert!(
        matches!(
            final_msg,
            ClientMessage::Req { ref filters, .. }
                if filters == &vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(1102))]
        ),
        "expected only final P on wire, got {final_msg:?}"
    );
    drop(pending_p);
}

#[tokio::test]
async fn blocked_write_freeze_and_writer_boundary_cancellation() {
    let url: RelayUrl = "wss://freeze.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .build();

    // Queue an earlier exclusive REQ and a later groupable `authors:[a]` REQ in the same pass.
    let exclusive_opts = ReqOptions {
        groupable: false,
        ..Default::default()
    };
    let _ex = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA)],
        exclusive_opts,
    );
    let req_a = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
        ReqOptions::default(),
    );

    mock.next_connect().await.accept();
    // Hold the earlier exclusive REQ write in flight!
    let ex_write = mock.next_write().await;

    // While `ex_write` is blocked, `req_a` was ALREADY selected & frozen: an independent
    // `authors:[b]` must NOT absorb into frozen `req_a`, it gets its own REQ!
    let _req_b = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(2))],
        ReqOptions::default(),
    );
    // Drop `req_a` BEFORE its writer claim: it is cancelled without REQ or CLOSE, and snapshot
    // drops it immediately!
    drop(req_a);
    assert!(
        !relay
            .subscriptions()
            .snapshot()
            .iter()
            .any(|s| s.filters == vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))]),
        "selected unexposed holderless row must drop from snapshot at release"
    );

    // Unblock `ex_write`: next wire frame must be REQ b (no REQ a, no CLOSE a)!
    let _ = ex_write.finish();
    let next = mock.next_write().await.finish();
    assert!(
        matches!(
            next,
            ClientMessage::Req { ref filters, .. }
                if filters == &vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(2))]
        ),
        "expected REQ b with no REQ a or CLOSE a, got {next:?}"
    );
}

#[tokio::test]
async fn zero_debounce_write_interleaving_keeps_close_ahead_of_later_unrelated_req() {
    let url: RelayUrl = "wss://interleave.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .build();

    let req_o = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
        ReqOptions::default(),
    );
    mock.next_connect().await.accept();
    let id_o = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected REQ O, got {other:?}"),
    };
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }

    // Place U1 and drop O before the pass runs, so O owes CLOSE before the pass and U1 is in
    // the same pass's REQ phase.
    let _u1 = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(2))],
        ReqOptions::default(),
    );
    drop(req_o);

    // Hold REQ U1 in flight.
    let u1_write = mock.next_write().await;
    assert!(matches!(u1_write.message(), ClientMessage::Req { .. }));

    // While REQ U1 is blocked, admit unrelated U2.
    let _u2 = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(3))],
        ReqOptions::default(),
    );
    tokio::task::yield_now().await;

    // Unblock U1 -> wire order must be CLOSE O, then REQ U2!
    let _ = u1_write.finish();
    let second = mock.next_write().await.finish();
    assert!(
        matches!(second, ClientMessage::Close { ref subscription_id } if subscription_id == &id_o),
        "expected CLOSE O before REQ U2, got {second:?}"
    );
    let third = mock.next_write().await.finish();
    assert!(
        matches!(
            third,
            ClientMessage::Req { ref filters, .. }
                if filters == &vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(3))]
        ),
        "expected REQ U2 after CLOSE O, got {third:?}"
    );
}

#[tokio::test]
async fn chained_handoffs_unstarted_and_started_b_before_c() {
    let url: RelayUrl = "wss://handoff.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .build();

    // Expose A.
    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
        ReqOptions::default(),
    );
    mock.next_connect().await.accept();
    let id_a = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected REQ A, got {other:?}"),
    };
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }

    // Move demand A -> B, hold REQ B in flight!
    req.set_filters(vec![
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(2)),
    ]);
    let b_write = mock.next_write().await;
    let id_b = match b_write.message() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id.clone(),
        other => panic!("expected REQ B, got {other:?}"),
    };

    // While B is started and blocked in transport, change demand to C!
    req.set_filters(vec![
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(3)),
    ]);
    tokio::task::yield_now().await;

    // Unblock B -> handoff for A was retargeted to C, and B now also waits for C!
    let _ = b_write.finish();

    let msg_c = mock.next_write().await.finish();
    assert!(
        matches!(
            msg_c,
            ClientMessage::Req { ref filters, .. }
                if filters == &vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(3))]
        ),
        "expected REQ C before CLOSE A and CLOSE B, got {msg_c:?}"
    );
    let close_1 = mock.next_write().await.finish();
    let close_2 = mock.next_write().await.finish();
    assert!(
        matches!(close_1, ClientMessage::Close { ref subscription_id } if subscription_id == &id_a),
        "expected CLOSE A first, got {close_1:?}"
    );
    assert!(
        matches!(close_2, ClientMessage::Close { ref subscription_id } if subscription_id == &id_b),
        "expected CLOSE B second, got {close_2:?}"
    );
}

#[tokio::test]
async fn publication_release_before_transport_completion_yields_none() {
    let url: RelayUrl = "wss://pub-race.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .build();

    let _keep_open = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
        ReqOptions::default(),
    );
    let event = TestAccount::new("alice").note("in-flight release", 1).await;
    let send = relay.send(event.clone(), None);

    mock.next_connect().await.accept();
    // EVENT phase runs before REQ phase, so the first write is the EVENT.
    let event_write = mock.next_write().await;
    assert!(matches!(event_write.message(), ClientMessage::Event(_)));

    // Release while the first write is still blocked in transport!
    let reply = send.release();
    let _ = event_write.finish();
    let _ = mock.next_write().await.finish(); // REQ

    mock.reply(RelayMessage::Ok {
        event_id: event.id,
        accepted: true,
        message: "stored".into(),
    })
    .await;

    assert_eq!(
        reply.await, None,
        "releasing before first successful transport write must yield None"
    );
}

struct AlwaysAuth(TestAccount);
impl AuthenticationPolicy for AlwaysAuth {
    fn decide(&self, _challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let signer = self.0.signer();
        Box::pin(async move { Some(AuthenticationDecision::Authenticate { signer }) })
    }
}

#[tokio::test]
async fn release_during_queued_auth_replay_cancels_replay_and_sends_close() {
    let account = TestAccount::new("alice");
    let url: RelayUrl = "wss://auth-cancel.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .auth_policies(vec![Arc::new(AlwaysAuth(account)) as Arc<dyn AuthenticationPolicy>])
        .build();

    let keep_open = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(1))],
        ReqOptions::default(),
    );
    let victim = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(2))],
        ReqOptions::default(),
    );

    mock.next_connect().await.accept();
    let id1 = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected REQ 1, got {other:?}"),
    };
    let id2 = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected REQ 2, got {other:?}"),
    };
    assert_ne!(id1, id2);
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }

    // Trigger AUTH; approve and write AUTH event.
    mock.reply(RelayMessage::Auth {
        challenge: "chal-1".into(),
    })
    .await;
    let auth_id = match mock.next_write().await.finish() {
        ClientMessage::Auth(event) => event.id,
        other => panic!("expected AUTH, got {other:?}"),
    };

    // Accept AUTH -> queues replay of id1 and id2. Hold replay of id1 in transport!
    mock.reply(RelayMessage::Ok {
        event_id: auth_id,
        accepted: true,
        message: "ok".into(),
    })
    .await;
    let mut auth_state = relay.authentication();
    while !matches!(*auth_state.snapshot(), RelayAuthState::Authenticated(_)) {
        auth_state.changed().await.unwrap();
    }

    let replay_1 = mock.next_write().await;
    assert!(
        matches!(replay_1.message(), ClientMessage::Req { subscription_id, .. } if subscription_id == &id1)
    );

    // Drop `victim` (id2) while its AUTH replay is still queued and unstarted!
    drop(victim);
    tokio::task::yield_now().await;

    // Unblock replay_1 -> id2's replay must be cancelled and CLOSE id2 must be sent!
    let _ = replay_1.finish();
    let next = mock.next_write().await.finish();
    assert!(
        matches!(next, ClientMessage::Close { ref subscription_id } if subscription_id == &id2),
        "expected CLOSE for released previously-exposed id2, got {next:?}"
    );
    drop(keep_open);
}

#[tokio::test]
async fn established_relay_scales_with_1000_unrelated_subscriptions() {
    let url: RelayUrl = "wss://scale.example".parse().unwrap();
    let transport = MockTransport::new();
    let mock = transport.relay(&url);
    mock.stepped(true);

    let relay = Relay::builder(url, Arc::new(transport), noop_input())
        .req_debounce(Duration::ZERO)
        .build();

    let mut unrelated = Vec::with_capacity(1000);
    for i in 0..1000u32 {
        unrelated.push(relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(i))],
            ReqOptions::default(),
        ));
    }
    mock.next_connect().await.accept();
    // All 1000 were absorbed into 1 batched REQ before first write!
    let batched = mock.next_write().await.finish();
    let batched_id = match batched {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected batched REQ, got {other:?}"),
    };
    mock.reply(RelayMessage::Eose {
        subscription_id: batched_id,
    })
    .await;

    // Now open an isolated channel, expand it, narrow it, no-op replan it, and drop it.
    let target = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(99_001))],
        ReqOptions::default(),
    );
    let target_id = match mock.next_write().await.finish() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected target REQ, got {other:?}"),
    };
    mock.reply(RelayMessage::Eose {
        subscription_id: target_id.clone(),
    })
    .await;
    let mut progress = target.progress();
    while !progress.snapshot().eose {
        progress.changed().await.unwrap();
    }

    // No-op replan should not change snapshot.
    let before_snap = relay.subscriptions().snapshot();
    target.set_filters(vec![FilterSnapshot::new()
        .kind(KIND_METADATA)
        .author(pk(99_001))]);
    assert_eq!(relay.subscriptions().snapshot(), before_snap);

    drop(target);
    let close = mock.next_write().await.finish();
    assert!(
        matches!(close, ClientMessage::Close { ref subscription_id } if subscription_id == &target_id),
        "expected CLOSE for target, got {close:?}"
    );
    drop(unrelated);
}
