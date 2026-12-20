use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_relay_nip29::Nip29Relay;
use fava_relay_server::{AuthConfig, RelayHandle, RelayInfo, RelayServer};
use fava_signer_local::LocalSigner;

#[derive(Debug, Parser)]
#[command(
    name = "fava-local-relay",
    about = "Minimal local Nostr relay built on fava-relay-server"
)]
struct Args {
    /// TCP bind address.
    #[arg(long, default_value = "127.0.0.1:0")]
    listen: String,

    /// Directory for SQLite event storage (uses in-memory storage if omitted).
    #[arg(long)]
    dir: Option<PathBuf>,

    /// NIP-11 relay name.
    #[arg(long, default_value = "fava-local-relay")]
    name: String,

    /// Enable server-side NIP-42 AUTH challenges on connect.
    #[arg(long)]
    auth: bool,

    /// Enforce NIP-29 group policy alongside ordinary events.
    #[arg(long)]
    nip29: bool,
}

fn open_store(dir: Option<&Path>) -> io::Result<Arc<dyn EventCache>> {
    match dir {
        Some(dir) => {
            std::fs::create_dir_all(dir)?;
            let backend = SqliteStoreBackend::open(dir.join("events.sqlite"))
                .map_err(|err| io::Error::other(err.to_string()))?;
            Ok(Arc::new(EventStore::new(backend)))
        }
        None => Ok(Arc::new(EventStore::new(MemoryStoreBackend::unbounded()))),
    }
}

fn write_ready_fifo(path: &Path, line: &str) -> io::Result<()> {
    let sanitized = line.replace(['\r', '\n'], " ");
    std::fs::write(path, format!("{sanitized}\n"))
}

async fn bind_relay(args: &Args) -> io::Result<RelayHandle> {
    let store = open_store(args.dir.as_deref())?;
    let info = RelayInfo {
        name: Some(args.name.clone()),
        software: Some("fava-relay-server".to_owned()),
        version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        ..Default::default()
    };
    let mut builder = RelayServer::builder(store).info(info);
    if args.nip29 {
        // A fixed fixture key keeps relay-signed group state readable after a --dir restart.
        let signer = LocalSigner::try_from([1; 32]).expect("valid fixture key");
        let policy = Nip29Relay::builder(builder.store(), Arc::new(signer))
            .build()
            .map_err(|err| io::Error::other(err.to_string()))?;
        builder = builder.policy(policy);
    }
    if args.auth {
        builder = builder.auth(AuthConfig::default());
    }

    builder.build().bind(&args.listen).await
}

async fn start_relay<T>(
    args: &Args,
    ready_fifo: Option<&Path>,
    setup: io::Result<T>,
) -> io::Result<(RelayHandle, T)> {
    let started: io::Result<_> = async {
        let setup = setup?;
        Ok((bind_relay(args).await?, setup))
    }
    .await;
    let (handle, setup) = match started {
        Ok(started) => started,
        Err(err) => {
            if let Some(path) = ready_fifo {
                let _ = write_ready_fifo(path, &format!("ERROR:{err}"));
            }
            return Err(err);
        }
    };

    if let Some(path) = ready_fifo
        && let Err(err) = write_ready_fifo(path, &format!("BOUND:{}", handle.local_addr()))
    {
        handle.shutdown().await;
        return Err(err);
    }

    Ok((handle, setup))
}

async fn run(args: Args, ready_fifo: Option<PathBuf>) -> io::Result<()> {
    #[cfg(unix)]
    let sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate());
    #[cfg(unix)]
    let (handle, mut sigterm) = start_relay(&args, ready_fifo.as_deref(), sigterm).await?;
    #[cfg(not(unix))]
    let (handle, ()) = start_relay(&args, ready_fifo.as_deref(), Ok(())).await?;

    #[cfg(unix)]
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = sigterm.recv() => {}
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    handle.shutdown().await;
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    let ready_fifo = std::env::var_os("FAVA_E2E_READY_FIFO")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);

    match run(args, ready_fifo).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("fava-local-relay: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    async fn fetch_nip11(addr: std::net::SocketAddr) -> String {
        let mut stream = TcpStream::connect(addr).await.expect("connect to relay");
        let request = format!(
            "GET / HTTP/1.1\r\nHost: {addr}\r\nAccept: application/nostr+json\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write HTTP request");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .await
            .expect("read HTTP response");
        response
    }

    #[tokio::test]
    async fn starts_memory_relay_writes_ready_file_and_serves_nip11() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ready = dir.path().join("ready");
        let args = Args::try_parse_from(["fava-local-relay", "--auth", "--name", "smoke-relay"])
            .expect("parse CLI args");

        let (handle, ()) = start_relay(&args, Some(&ready), Ok(()))
            .await
            .expect("bind relay");
        let addr = handle.local_addr();
        assert_eq!(
            std::fs::read_to_string(&ready).expect("read ready file"),
            format!("BOUND:{addr}\n")
        );

        let response = fetch_nip11(addr).await;
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.contains("\"name\":\"smoke-relay\""), "{response}");
        assert!(response.contains("42"), "{response}");

        handle.shutdown().await;
    }

    #[tokio::test]
    async fn nip29_is_opt_in_and_advertised() {
        for (arguments, expected) in [
            (vec!["fava-local-relay"], false),
            (vec!["fava-local-relay", "--nip29"], true),
        ] {
            let args = Args::try_parse_from(arguments).expect("parse CLI args");
            assert_eq!(args.nip29, expected);
            let (handle, ()) = start_relay(&args, None, Ok(())).await.expect("bind relay");
            let response = fetch_nip11(handle.local_addr()).await;
            let body = response.split_once("\r\n\r\n").expect("HTTP body").1;
            let info: serde_json::Value = serde_json::from_str(body).expect("NIP-11 JSON");
            let supported = info["supported_nips"].as_array().expect("supported NIPs");
            assert_eq!(supported.contains(&serde_json::json!(29)), expected);
            handle.shutdown().await;
        }
    }

    #[tokio::test]
    async fn starts_sqlite_relay_and_persists_database_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_dir = dir.path().join("db");
        let args = Args::try_parse_from([
            "fava-local-relay",
            "--listen",
            "127.0.0.1:0",
            "--dir",
            db_dir.to_str().expect("utf8 path"),
        ])
        .expect("parse CLI args");

        let (handle, ()) = start_relay(&args, None, Ok(()))
            .await
            .expect("bind sqlite relay");
        let response = fetch_nip11(handle.local_addr()).await;
        assert!(
            response.contains("\"name\":\"fava-local-relay\""),
            "{response}"
        );

        handle.shutdown().await;
        assert!(db_dir.join("events.sqlite").exists());
    }

    #[tokio::test]
    async fn writes_error_to_ready_file_on_bind_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ready = dir.path().join("ready");
        let args = Args::try_parse_from(["fava-local-relay", "--listen", "invalid:addr"])
            .expect("parse CLI args");

        let err = start_relay(&args, Some(&ready), Ok(()))
            .await
            .err()
            .expect("invalid listen address must fail");
        assert!(!err.to_string().is_empty());
        let line = std::fs::read_to_string(&ready).expect("read error line");
        assert!(line.starts_with("ERROR:"), "{line}");
    }

    #[tokio::test]
    async fn writes_error_to_ready_file_on_setup_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ready = dir.path().join("ready");
        let args = Args::try_parse_from(["fava-local-relay"]).expect("parse CLI args");
        let setup = Err::<(), _>(io::Error::other("could not register signal"));

        assert!(start_relay(&args, Some(&ready), setup).await.is_err());
        assert_eq!(
            std::fs::read_to_string(&ready).expect("read ready file"),
            "ERROR:could not register signal\n"
        );
    }
}
