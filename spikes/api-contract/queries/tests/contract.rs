use std::time::Duration;

use fava_api_contract_queries::{Fava, Identity, Scope, SubscribeError, nip02};
use nostr::{event::Kind, key::PublicKey, types::RelayUrl};

fn key(hex: &str) -> PublicKey {
    PublicKey::from_hex(hex).unwrap()
}

fn local_only_scope() -> Scope {
    Scope {
        relays: Some(vec![]),
        use_relays: false,
        ..Scope::default()
    }
}

#[test]
fn scoped_and_unscoped_queries_compile_with_real_nostr_types() {
    let fava = Fava::new();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let scoped = fava
        .scoped(Scope {
            relays: Some(vec![relay]),
            reuse_checks: Some(Duration::from_secs(60 * 60)),
            from_stores: true,
            use_relays: true,
            only_those_relays: true,
            ..Scope::default()
        })
        .query()
        .kinds([1]);
    let unscoped = fava.query().kinds([Kind::TextNote]);

    assert_eq!(scoped.kinds_for_contract(), &[Kind::TextNote]);
    fava.subscribe(scoped).unwrap();
    fava.subscribe(unscoped).unwrap();
}

#[test]
fn scoped_views_share_fava_without_making_queries_cross_fava_policy() {
    let fava = Fava::new();
    let outer = fava.scoped(Scope {
        relays: Some(vec![RelayUrl::parse("wss://feed.example").unwrap()]),
        ..Scope::default()
    });
    let local = fava.scoped(local_only_scope());

    assert!(outer.shares_fava_with(&local));
}

#[test]
fn fixed_and_live_follow_queries_have_identical_scope_rules() {
    let fava = Fava::new();
    let outer_scope = Scope {
        relays: Some(vec![RelayUrl::parse("wss://feed.example").unwrap()]),
        ..Scope::default()
    };
    let other = key("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798");

    let live_default = nip02::followed_by(fava.sessions().current().public_key().live());
    let fixed_default = nip02::followed_by(other);
    let live_local = nip02::followed_by(fava.sessions().current().public_key().live())
        .scoped(local_only_scope());
    let fixed_local = nip02::followed_by(other).scoped(local_only_scope());

    assert!(matches!(
        live_default.identity_for_contract(),
        Some(Identity::Live(_))
    ));
    assert!(matches!(
        fixed_default.identity_for_contract(),
        Some(Identity::Fixed(_))
    ));

    let query = fava
        .scoped(outer_scope.clone())
        .query()
        .kinds([1])
        .authors([live_default, fixed_default, live_local, fixed_local]);

    let authors = query.author_union().unwrap();
    assert_eq!(authors.branches().len(), 4);
    assert_eq!(authors.branches()[0].scope(), &Scope::default());
    assert_eq!(authors.branches()[1].scope(), &Scope::default());
    assert_eq!(authors.branches()[2].scope(), &local_only_scope());
    assert_eq!(authors.branches()[3].scope(), &local_only_scope());
    assert_eq!(query.scope(), &outer_scope);
    fava.subscribe(query).unwrap();
}

#[test]
fn automatic_and_explicit_empty_relays_are_not_conflated() {
    let fava = Fava::new();
    fava.subscribe(fava.query().kinds([1])).unwrap();

    let explicit_empty = fava.scoped(Scope {
        relays: Some(vec![]),
        ..Scope::default()
    });
    assert!(matches!(
        fava.subscribe(explicit_empty.query().kinds([1])),
        Err(SubscribeError::EmptyExplicitRelays)
    ));

    fava.subscribe(fava.scoped(local_only_scope()).query().kinds([1]))
        .unwrap();
}
