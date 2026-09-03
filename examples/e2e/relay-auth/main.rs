use fava::*;

/// The policy is where the app renders its prompt. This one always hands the
/// question to the human standing in front of the repl.
struct AskTheHuman;

impl AuthenticationPolicy for AskTheHuman {
    fn decide(&self, demand: &AuthenticationDemand) -> AuthenticationDecision {
        println!("{} is asking who you are.  `auth yes` / `auth no`", demand.connection.relay);
        AuthenticationDecision::Defer
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let transport = WebsocketTransport::new();

    let fava = Fava::builder()
        .transport(transport.clone())
        .authentication_policy(Arc::new(AskTheHuman))
        .build()?;

    let alice = PublicKey::parse("npub1…")?;
    fava.session().select_account(alice)?;

    // Goes out unauthenticated. The relay answers auth-required, and this write
    // parks on the connection's authentication. No timer, no attempt budget.
    let write = fava.publish(EventBuilder::new(Kind::TextNote).content("gm"))?;
    assert!(matches!(fava.receipt(write)?.status, PublishingStatus::Pending));

    // The transport says which connection is asking. The policy above already
    // printed the prompt; this is only how the app finds the connection to answer.
    let mut asking = transport.authentication_requests();
    let session = asking.blocking_recv()?;
    let connection = session.connection().borrow().identity.clone();

    // One ordinary command line from the human.
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let decision = match line.trim() {
        "auth yes" => AuthenticationDecision::Authenticate { as_of: alice },
        _ => AuthenticationDecision::Decline,
    };

    let authenticator = fava.authenticator();
    authenticator.answer(connection, decision)?;

    // Nobody retried the write. It resumes because the connection reached the
    // state it was waiting for.
    let mut receipts = fava.receipt_changes();
    loop {
        let (id, receipt) = receipts.blocking_recv()?;
        if id != write {
            continue;
        }
        match receipt.unwrap().status {
            PublishingStatus::Accepted => println!("published"),
            PublishingStatus::Failed => println!("authentication never happened"),
            _ => continue,
        }
        return Ok(());
    }
}
