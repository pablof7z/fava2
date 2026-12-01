use std::collections::BTreeSet;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_primitives::RelayUrl;
use fava_scope::{Scope, Session};
use fava_test_support::TestAccount;

/// The scope under test and an optional saved base scope for immutability checks.
#[derive(Debug, Default, World)]
struct W {
    scope: Scope,
    base: Option<Scope>,
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn table_relays(step: &Step) -> BTreeSet<RelayUrl> {
    step.table
        .as_ref()
        .expect("the step needs a table of relay URLs")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("each relay table row must contain one URL");
            };
            RelayUrl::parse(cell).expect("valid relay URL")
        })
        .collect()
}

fn base_scope(w: &W) -> &Scope {
    w.base.as_ref().expect("save the base scope first")
}

#[given("a default scope")]
fn default_scope(w: &mut W) {
    w.scope = Scope::default();
    w.base = None;
}

#[when(expr = "{word}'s signer session is attached")]
fn attach_signer_session(w: &mut W, name: String) {
    let signer = account(&name).signer();
    w.scope = std::mem::take(&mut w.scope).with_session(signer);
}

#[when(expr = "{word}'s read-only session is attached")]
fn attach_read_only_session(w: &mut W, name: String) {
    let key = account(&name).public_key();
    w.scope = std::mem::take(&mut w.scope).with_session(key);
}

#[when("the additive relays are set to")]
fn set_on_relays(w: &mut W, step: &Step) {
    w.scope = std::mem::take(&mut w.scope).with_on_relays(table_relays(step));
}

#[when("the exclusive relays are set to")]
fn set_exclusive_relays(w: &mut W, step: &Step) {
    w.scope = std::mem::take(&mut w.scope).with_exclusive_relays(table_relays(step));
}

#[when("the exclusive relays are set to empty")]
fn set_empty_exclusive_relays(w: &mut W) {
    w.scope = std::mem::take(&mut w.scope).with_exclusive_relays(BTreeSet::new());
}

#[when("relay work is disabled")]
fn disable_relay_work(w: &mut W) {
    w.scope = std::mem::take(&mut w.scope).with_use_relays(false);
}

#[when("the current scope is saved as the base scope")]
fn save_base_scope(w: &mut W) {
    w.base = Some(w.scope.clone());
}

#[then("the scope has no session")]
fn scope_has_no_session(w: &mut W) {
    assert!(w.scope.session().is_none());
}

#[then("the scope has no signer")]
fn scope_has_no_signer(w: &mut W) {
    assert!(w.scope.signer().is_none());
}

#[then(expr = "the scope session public key is {word}")]
fn scope_session_pubkey(w: &mut W, name: String) {
    let expected = account(&name).public_key();
    assert_eq!(w.scope.session().map(Session::public_key), Some(expected));
}

#[then(expr = "the scope provides a signer for {word}")]
fn scope_provides_signer(w: &mut W, name: String) {
    let expected = account(&name).public_key();
    let signer = w.scope.signer().expect("expected a signing session");
    assert_eq!(signer.public_key(), expected);
}

#[then("relay work is enabled")]
fn relay_work_enabled(w: &mut W) {
    assert!(w.scope.uses_relays());
}

#[then("relay work is disabled")]
fn relay_work_disabled(w: &mut W) {
    assert!(!w.scope.uses_relays());
}

#[then("router discovery is enabled")]
fn routers_enabled(w: &mut W) {
    assert!(w.scope.uses_routers());
}

#[then("router discovery is disabled")]
fn routers_disabled(w: &mut W) {
    assert!(!w.scope.uses_routers());
}

#[then("the on-relays are empty")]
fn on_relays_empty(w: &mut W) {
    assert!(w.scope.on_relays().is_empty());
}

#[then("the on-relays are")]
fn on_relays_equal(w: &mut W, step: &Step) {
    assert_eq!(w.scope.on_relays(), &table_relays(step));
}

#[then("the work relays are empty")]
fn work_relays_empty(w: &mut W) {
    assert!(w.scope.work_relays().is_empty());
}

#[then("the work relays are")]
fn work_relays_equal(w: &mut W, step: &Step) {
    assert_eq!(w.scope.work_relays(), &table_relays(step));
}

#[then("read admission is unrestricted")]
fn admission_unrestricted(w: &mut W) {
    assert_eq!(w.scope.exclusive_relays(), None);
}

#[then("read admission is restricted to")]
fn admission_restricted(w: &mut W, step: &Step) {
    assert_eq!(w.scope.exclusive_relays(), Some(&table_relays(step)));
}

#[then("read admission is restricted to the empty set")]
fn admission_restricted_empty(w: &mut W) {
    assert_eq!(w.scope.exclusive_relays(), Some(&BTreeSet::new()));
}

#[then("the scope has a delivery path")]
fn has_delivery_path(w: &mut W) {
    assert!(w.scope.has_delivery_path());
}

#[then("the scope has no delivery path")]
fn has_no_delivery_path(w: &mut W) {
    assert!(!w.scope.has_delivery_path());
}

#[then(expr = "the base scope still has {word}'s signer session")]
fn base_scope_has_signer(w: &mut W, name: String) {
    let expected = account(&name).public_key();
    let base = base_scope(w);
    assert_eq!(base.session().map(Session::public_key), Some(expected));
    assert_eq!(
        base.signer()
            .expect("base scope keeps its signer")
            .public_key(),
        expected
    );
}

#[then("the base scope still has additive relays")]
fn base_scope_has_on_relays(w: &mut W, step: &Step) {
    assert_eq!(base_scope(w).on_relays(), &table_relays(step));
}

#[then("the base scope still has router discovery enabled")]
fn base_scope_routers_enabled(w: &mut W) {
    assert!(base_scope(w).uses_routers());
}

#[then("the base scope still has unrestricted read admission")]
fn base_scope_unrestricted_admission(w: &mut W) {
    assert_eq!(base_scope(w).exclusive_relays(), None);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
