use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, RwLock};

use fava_accounts::{AccountError, Accounts, AccountsSnapshot};
use fava_live::Live;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind, PublicKey};
use tokio::sync::{Mutex, mpsc};

const READERS: [&str; 2] = ["one", "two"];
type Names = Arc<RwLock<BTreeMap<String, PublicKey>>>;
type Output<W> = Arc<Mutex<W>>;

enum Input {
    Line(String),
    Failed(io::Error),
}

fn format_snapshot(
    reader: &str,
    snapshot: &AccountsSnapshot,
    names: &BTreeMap<String, PublicKey>,
) -> String {
    let current = match snapshot.current() {
        None => "-".to_owned(),
        Some(key) => names
            .iter()
            .find(|(_, value)| **value == key)
            .map_or_else(|| key.to_string(), |(name, _)| name.clone()),
    };
    let mut rendered = format!(
        "reader={reader} snapshot revision={} current={current}\n",
        snapshot.revision().get()
    );
    for account in snapshot.accounts() {
        let name = names
            .iter()
            .find(|(_, key)| **key == account.public_key())
            .map_or("?", |(name, _)| name.as_str());
        writeln!(
            rendered,
            "reader={reader} identity name={name} public_key={} can_sign={}",
            account.public_key(),
            account.can_sign()
        )
        .expect("writing to a String cannot fail");
    }
    rendered
}

async fn write_output<W: Write>(output: &Output<W>, text: &str) -> io::Result<()> {
    output.lock().await.write_all(text.as_bytes())
}

async fn render<W: Write>(
    reader: &str,
    snapshot: &AccountsSnapshot,
    names: &Names,
    output: &Output<W>,
) -> io::Result<()> {
    let names = names.read().expect("identity names lock poisoned").clone();
    write_output(output, &format_snapshot(reader, snapshot, &names)).await
}

async fn observe<W: Write + Send + 'static>(
    reader: &'static str,
    mut live: Live<AccountsSnapshot>,
    names: Names,
    output: Output<W>,
) -> io::Result<()> {
    render(reader, &live.snapshot(), &names, &output).await?;
    loop {
        match live.changed().await {
            Ok(()) => render(reader, &live.snapshot(), &names, &output).await?,
            Err(_) => {
                let snapshot = live.snapshot();
                write_output(
                    &output,
                    &format!(
                        "reader={reader} closed revision={} identities={}\n",
                        snapshot.revision().get(),
                        snapshot.accounts().len()
                    ),
                )
                .await?;
                return Ok(());
            }
        }
    }
}

fn account_result<T>(result: Result<T, AccountError>) -> io::Result<T> {
    result.map_err(|error| io::Error::other(format!("account operation failed: {error:?}")))
}

fn named_key(names: &Names, name: &str) -> Result<PublicKey, String> {
    names
        .read()
        .expect("identity names lock poisoned")
        .get(name)
        .copied()
        .ok_or_else(|| format!("unknown identity: {name}"))
}

async fn line<W: Write>(output: &Output<W>, text: impl AsRef<str>) -> io::Result<()> {
    write_output(output, &format!("{}\n", text.as_ref())).await
}

async fn run<W: Write + Send + 'static>(
    mut input: mpsc::Receiver<Input>,
    output: Output<W>,
) -> Result<(), Box<dyn Error>> {
    let accounts = Accounts::new();
    let names: Names = Arc::new(RwLock::new(BTreeMap::new()));
    let observers = READERS.map(|reader| {
        tokio::spawn(observe(
            reader,
            accounts.live(),
            Arc::clone(&names),
            Arc::clone(&output),
        ))
    });

    line(&output, "live identities; type help for commands").await?;

    while let Some(input) = input.recv().await {
        let line_input = match input {
            Input::Line(line) => line,
            Input::Failed(error) => return Err(error.into()),
        };
        let line_input = line_input.trim();
        if line_input.is_empty() {
            continue;
        }
        let (command, rest) = line_input
            .find(char::is_whitespace)
            .map_or((line_input, ""), |at| {
                (&line_input[..at], line_input[at..].trim())
            });
        let before = accounts.snapshot().revision();

        match command {
            "new" => {
                if rest.is_empty() || rest.chars().any(char::is_whitespace) {
                    line(&output, "error: usage: new <name>").await?;
                    continue;
                }
                if names
                    .read()
                    .expect("identity names lock poisoned")
                    .contains_key(rest)
                {
                    line(&output, format!("error: identity already exists: {rest}")).await?;
                    continue;
                }
                let keys = Keys::generate();
                let key = keys.public_key();
                names
                    .write()
                    .expect("identity names lock poisoned")
                    .insert(rest.to_owned(), key);
                account_result(accounts.add_signer(Arc::new(LocalSigner::new(keys))))?;
            }
            "select" => match named_key(&names, rest) {
                Ok(key) => account_result(accounts.select_account(key))?,
                Err(error) => {
                    line(&output, format!("error: {error}")).await?;
                    continue;
                }
            },
            "clear" if rest.is_empty() => accounts.clear_current_account(),
            "remove" => match named_key(&names, rest) {
                Ok(key) => {
                    account_result(accounts.remove_account(key))?;
                    names
                        .write()
                        .expect("identity names lock poisoned")
                        .remove(rest);
                }
                Err(error) => {
                    line(&output, format!("error: {error}")).await?;
                    continue;
                }
            },
            "sign" => {
                let Some((name, message)) = rest.split_once(char::is_whitespace) else {
                    line(&output, "error: usage: sign <name> <message>").await?;
                    continue;
                };
                match named_key(&names, name) {
                    Ok(key) => match accounts
                        .sign(EventBuilder::new(Kind::TextNote, message.trim()), Some(key))
                    {
                        Ok(event) => {
                            line(
                                &output,
                                format!("signed name={name} event_id={} published=false", event.id),
                            )
                            .await?
                        }
                        Err(error) => line(&output, format!("error: {error}")).await?,
                    },
                    Err(error) => line(&output, format!("error: {error}")).await?,
                }
                continue;
            }
            "list" if rest.is_empty() => {
                render("owner", &accounts.snapshot(), &names, &output).await?;
                continue;
            }
            "help" if rest.is_empty() => {
                line(
                    &output,
                    "new <name> | select <name> | clear | remove <name> | sign <name> <message> | list | help | quit",
                )
                .await?;
                continue;
            }
            "quit" if rest.is_empty() => break,
            _ => {
                line(&output, "error: unknown command").await?;
                continue;
            }
        }

        let after = accounts.snapshot().revision();
        if after == before {
            line(&output, format!("unchanged revision={}", before.get())).await?;
        }
    }

    drop(accounts);
    for observer in observers {
        observer.await??;
    }
    Ok(())
}

fn read_stdin(input: mpsc::Sender<Input>) {
    for line in io::stdin().lock().lines() {
        let message = match line {
            Ok(line) => Input::Line(line),
            Err(error) => Input::Failed(error),
        };
        if input.blocking_send(message).is_err() {
            return;
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let (input_tx, input_rx) = mpsc::channel(16);
    std::thread::spawn(move || read_stdin(input_tx));
    run(input_rx, Arc::new(Mutex::new(io::stdout()))).await
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, RwLock};

    use fava_accounts::Accounts;
    use fava_signer_local::LocalSigner;
    use nostr::prelude::Keys;
    use tokio::sync::{Mutex, mpsc};

    #[tokio::test]
    async fn burst_updates_coalesce_to_independent_final_state_and_closure() {
        let (input_tx, input_rx) = mpsc::channel(16);
        for command in [
            "new alice",
            "select alice",
            "new bob",
            "select bob",
            "clear",
            "select alice",
            "sign alice hello from alice",
            "quit",
        ] {
            input_tx
                .send(super::Input::Line(command.to_owned()))
                .await
                .unwrap();
        }
        drop(input_tx);
        let output = Arc::new(Mutex::new(Vec::new()));

        super::run(input_rx, Arc::clone(&output)).await.unwrap();

        let output = String::from_utf8(output.lock().await.clone()).unwrap();
        for reader in super::READERS {
            assert!(output.contains(&format!(
                "reader={reader} snapshot revision=6 current=alice"
            )));
            assert!(output.contains(&format!("reader={reader} identity name=alice")));
            assert!(output.contains(&format!("reader={reader} identity name=bob")));
            assert_eq!(
                output
                    .matches(&format!("reader={reader} closed revision=6 identities=2"))
                    .count(),
                1
            );
        }
        assert!(output.contains("signed name=alice event_id="));
        assert!(output.contains("published=false"));
    }

    #[test]
    fn selected_identity_falls_back_to_its_public_key_when_name_is_absent() {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        let public_key = keys.public_key();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        accounts.select_account(public_key).unwrap();

        let rendered = super::format_snapshot("reader", &accounts.snapshot(), &BTreeMap::new());

        assert!(rendered.contains(&format!("current={public_key}")));
    }

    #[tokio::test]
    async fn readers_progress_while_command_input_remains_open_and_idle() {
        let accounts = Accounts::new();
        let names = Arc::new(RwLock::new(BTreeMap::new()));
        let output = Arc::new(Mutex::new(Vec::new()));
        let first = tokio::spawn(super::observe(
            "one",
            accounts.live(),
            Arc::clone(&names),
            Arc::clone(&output),
        ));
        let second = tokio::spawn(super::observe(
            "two",
            accounts.live(),
            names,
            Arc::clone(&output),
        ));

        tokio::task::yield_now().await;
        accounts.add_account(Keys::generate().public_key()).unwrap();
        tokio::task::yield_now().await;
        drop(accounts);
        first.await.unwrap().unwrap();
        second.await.unwrap().unwrap();

        let output = String::from_utf8(output.lock().await.clone()).unwrap();
        for reader in super::READERS {
            assert!(output.contains(&format!("reader={reader} snapshot revision=1")));
            assert!(output.contains(&format!("reader={reader} closed revision=1 identities=1")));
        }
    }
}
