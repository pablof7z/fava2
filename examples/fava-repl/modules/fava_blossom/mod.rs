//! `fava_blossom`: BUD-01/02/03 Blossom media support (`FavaBlossom`, `ServerList`, `ServerUrl`,
//! `BlobHash`, `BlossomUrl`, `AuthAction`, `UploadSource`, `UploadBuilder`, `DownloadBuilder`,
//! `DownloadStream`, `DownloadChunk`, `ListBuilder`, `DeleteBuilder`, `BlobDescriptor`, `Bytes`,
//! `CancellationToken`), plus REPL-only presentation helpers (`blob_card`, `blob_list_card`,
//! `server_list_card`, `download_to_file`).

mod blob_cards;
mod server_list_card;

use std::any::Any;
use std::collections::BTreeMap;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::sync::Arc;

use bytes::Bytes;
use fava_blossom::{
    AuthAction, BlobDescriptor, BlobHash, BlossomUrl, CancellationToken, DeleteBuilder,
    DownloadBuilder, DownloadChunk, DownloadStream, DownloadTarget, FavaBlossom, ListBuilder,
    ServerList, ServerUrl, UploadBuilder, UploadSource, auth_event,
};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use serde_json::json;
use tokio::sync::Mutex as AsyncMutex;

use super::{
    native,
    objects::{Once, app, moved_object, take},
    params, presentation, this,
};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Latest;
use crate::value::{AppObject, LiveView, Native, Value};
use server_list_card::{LiveServerListCard, ServerListCard, detached_card};

pub fn fava_blossom() -> Module {
    Module::new("fava_blossom")
        .with_extension(fava_extension())
        .function(auth_event_function())
        .function(blob_card_function())
        .function(blob_list_card_function())
        .function(server_list_card_function())
        .function(download_to_file_function())
        .with_type(server_url_type())
        .with_type(blob_hash_type())
        .with_type(blossom_url_type())
        .with_type(server_list_type())
        .with_type(auth_action_type())
        .with_type(upload_source_type())
        .with_type(upload_builder_type())
        .with_type(download_builder_type())
        .with_type(download_stream_type())
        .with_type(download_chunk_type())
        .with_type(list_builder_type())
        .with_type(delete_builder_type())
        .with_type(blob_descriptor_type())
        .with_type(bytes_type())
        .with_type(cancellation_token_type())
}

fn fava_extension() -> TypeBinding {
    TypeBinding::new(
        "Fava",
        vec![
            Function::sync(
                "blossom_servers",
                Some(Receiver::Ref),
                params![("author", "PublicKey")],
                "fn blossom_servers(&self, author: PublicKey) -> LatestQuery<ServerList>",
                "A lazy read of `author`'s newest kind 10063 media server list. Chain options and call `.start()` (or `.start().live()`).",
                |call| {
                    let author = call.public_key(0)?;
                    let query = this!(call, Fava).blossom_servers(author);
                    Ok(native!(
                        LatestQuery,
                        Latest::new(query, move |live| {
                            let live = Arc::new(live);
                            let card = LiveServerListCard::new(author, Arc::downgrade(&live));
                            let read_live = Arc::clone(&live);
                            let watch_live = live;
                            LiveView::changing(
                                move || {
                                    read_live
                                        .snapshot()
                                        .as_ref()
                                        .clone()
                                        .map_or(Value::Null, |list| app(ServerListObject(list)))
                                },
                                move || vec![watch_live.changes()],
                            )
                            .with_widget(card)
                        })
                    ))
                },
            ),
            Function::sync(
                "blossom_upload",
                Some(Receiver::Ref),
                params![
                    ("server", "ServerUrl"),
                    ("source", "impl Into<UploadSource>")
                ],
                "fn blossom_upload(&self, server: ServerUrl, source: impl Into<UploadSource>) -> UploadBuilder",
                "Starts a BUD-02 `PUT /upload` request targeting one Blossom server.",
                |call| {
                    let server = call.convert(0, convert_server_url)?;
                    let source = call.convert(1, convert_upload_source)?;
                    let builder = this!(call, Fava).blossom_upload(server, source);
                    Ok(app(UploadBuilderObject(Once::new(builder))))
                },
            ),
            Function::sync(
                "blossom_download",
                Some(Receiver::Ref),
                params![("target", "impl Into<DownloadTarget>")],
                "fn blossom_download(&self, target: impl Into<DownloadTarget>) -> DownloadBuilder",
                "Starts a BUD-01/BUD-02 `GET /<sha256>[.<ext>]` download with automatic server fallback and SHA-256 verification.",
                |call| {
                    let target = call.convert(0, convert_download_target)?;
                    let builder = this!(call, Fava).blossom_download(target);
                    Ok(app(DownloadBuilderObject(Once::new(builder))))
                },
            ),
            Function::sync(
                "blossom_list",
                Some(Receiver::Ref),
                params![("server", "ServerUrl"), ("pubkey", "PublicKey")],
                "fn blossom_list(&self, server: ServerUrl, pubkey: PublicKey) -> ListBuilder",
                "Starts a BUD-02 `GET /list/<pubkey>` request on `server`.",
                |call| {
                    let server = call.convert(0, convert_server_url)?;
                    let pubkey = call.public_key(1)?;
                    let builder = this!(call, Fava).blossom_list(server, pubkey);
                    Ok(app(ListBuilderObject(Once::new(builder))))
                },
            ),
            Function::sync(
                "blossom_delete",
                Some(Receiver::Ref),
                params![("server", "ServerUrl"), ("sha256", "BlobHash")],
                "fn blossom_delete(&self, server: ServerUrl, sha256: BlobHash) -> DeleteBuilder",
                "Starts a BUD-02 `DELETE /<sha256>` request on `server`.",
                |call| {
                    let server = call.convert(0, convert_server_url)?;
                    let sha256 = call.convert(1, convert_blob_hash)?;
                    let builder = this!(call, Fava).blossom_delete(server, sha256);
                    Ok(app(DeleteBuilderObject(Once::new(builder))))
                },
            ),
        ],
    )
}

fn auth_event_function() -> Function {
    Function::sync(
        "auth_event",
        None,
        params![("action", "AuthAction"), ("expiration", "Timestamp")],
        "pub fn auth_event(action: AuthAction, expiration: Timestamp) -> EventBuilder",
        "Constructs an unsigned kind 24242 Blossom authorization draft.",
        |call| {
            let action = call.app_arg::<AuthActionObject>(0, "AuthAction")?.0;
            let expiration = call.convert(1, convert::timestamp)?;
            Ok(native!(Builder, auth_event(action, expiration)))
        },
    )
}

fn blob_card_function() -> Function {
    Function::sync(
        "blob_card",
        None,
        params![("descriptor", "&BlobDescriptor")],
        "REPL only: fn blob_card(descriptor: &BlobDescriptor) -> PresentationWidget",
        "Formats one BlobDescriptor as a colored presentation card.",
        |call| {
            let descriptor = &call.app_arg::<BlobDescriptorObject>(0, "BlobDescriptor")?.0;
            Ok(presentation::snapshot(blob_cards::blob_card(descriptor)))
        },
    )
}

fn blob_list_card_function() -> Function {
    Function::sync(
        "blob_list_card",
        None,
        params![
            ("server", "ServerUrl"),
            ("pubkey", "PublicKey"),
            ("blobs", "Vec<BlobDescriptor>")
        ],
        "REPL only: fn blob_list_card(server: ServerUrl, pubkey: PublicKey, blobs: Vec<BlobDescriptor>) -> PresentationWidget",
        "Formats a Blossom blob listing as a colored presentation card.",
        |call| {
            let server = call.convert(0, convert_server_url)?;
            let pubkey = call.public_key(1)?;
            let blobs = call.convert(2, |value| convert::list(value, convert_blob_descriptor))?;
            Ok(presentation::snapshot(blob_cards::blob_list_card(
                &server, pubkey, &blobs,
            )))
        },
    )
}

fn server_list_card_function() -> Function {
    Function::sync(
        "server_list_card",
        None,
        params![("servers", "&Value")],
        "REPL only: fn server_list_card(servers: &Value) -> PresentationWidget",
        "Formats a live or static kind 10063 Blossom server list as a colored presentation card.",
        |call| {
            let (key, list) = match call.arg(0) {
                Value::Null => (None, None),
                Value::Native(Native::Live(view)) => {
                    let snapshot = view.read();
                    match snapshot {
                        Value::Null => (None, None),
                        Value::Native(Native::App(object)) => {
                            let list = object
                                .as_any()
                                .downcast_ref::<ServerListObject>()
                                .map(|wrapped| wrapped.0.clone())
                                .ok_or_else(|| {
                                    Failure::repl(
                                        "expected a ServerList or Live<Option<ServerList>>",
                                    )
                                })?;
                            (None, Some(list))
                        }
                        _ => {
                            return Err(Failure::repl(
                                "expected a ServerList or Live<Option<ServerList>>",
                            ));
                        }
                    }
                }
                Value::Native(Native::App(object)) => {
                    let list = object
                        .as_any()
                        .downcast_ref::<ServerListObject>()
                        .map(|wrapped| wrapped.0.clone())
                        .ok_or_else(|| {
                            Failure::repl("expected a ServerList or Live<Option<ServerList>>")
                        })?;
                    (None, Some(list))
                }
                _ => {
                    return Err(Failure::repl(
                        "expected a ServerList or Live<Option<ServerList>>",
                    ));
                }
            };
            Ok(presentation::snapshot(detached_card(key, list.as_ref())))
        },
    )
}

fn download_to_file_function() -> Function {
    Function::asynchronous(
        "download_to_file",
        None,
        params![("download", "DownloadBuilder"), ("path", "&str")],
        "REPL only: async fn download_to_file(download: DownloadBuilder, path: &str) -> Object",
        "Streams a verified Blossom download directly to disk, truncating to 0 on fallback Reset.",
        |call| async move {
            let path = call.convert(1, convert::text)?;
            let builder = take(
                call.app_arg::<DownloadBuilderObject>(0, "DownloadBuilder")?
                    .0
                    .take(),
            )?;

            let mut stream = builder
                .stream()
                .await
                .map_err(|error| Failure::call(&error))?;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path)
                .map_err(|error| Failure::Call(format!("io error opening {path}: {error}")))?;

            let mut written: u64 = 0;
            while let Some(item) = stream.next().await {
                match item.map_err(|error| Failure::call(&error))? {
                    DownloadChunk::Data(chunk) => {
                        file.write_all(&chunk).map_err(|error| {
                            Failure::Call(format!("io error writing {path}: {error}"))
                        })?;
                        written += chunk.len() as u64;
                    }
                    DownloadChunk::Reset { .. } => {
                        file.set_len(0).map_err(|error| {
                            Failure::Call(format!("io error truncating {path}: {error}"))
                        })?;
                        file.seek(SeekFrom::Start(0)).map_err(|error| {
                            Failure::Call(format!("io error seeking {path}: {error}"))
                        })?;
                        written = 0;
                    }
                }
            }
            file.flush()
                .map_err(|error| Failure::Call(format!("io error flushing {path}: {error}")))?;

            let mut result = BTreeMap::new();
            result.insert("path".to_owned(), Value::Text(path));
            result.insert(
                "server".to_owned(),
                Value::Text(stream.server().as_str().to_owned()),
            );
            result.insert("sha256".to_owned(), Value::Text(stream.sha256().to_hex()));
            result.insert("size".to_owned(), Value::Number(written.into()));
            result.insert(
                "content_type".to_owned(),
                stream
                    .content_type()
                    .map_or(Value::Null, |ct| Value::Text(ct.to_owned())),
            );
            Ok(Value::Object(result))
        },
    )
}

fn server_url_type() -> TypeBinding {
    TypeBinding::new(
        "ServerUrl",
        vec![
            Function::sync(
                "parse",
                None,
                params![("text", "&str")],
                "pub fn parse(text: &str) -> Result<Self, ParseError>",
                "Parses an `http` or `https` Blossom server base URL.",
                |call| {
                    let text = call.convert(0, convert::text)?;
                    ServerUrl::parse(&text)
                        .map(|url| app(ServerUrlObject(url)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "as_str",
                Some(Receiver::Ref),
                params![],
                "pub fn as_str(&self) -> &str",
                "The URL in the spelling it was parsed from.",
                |call| {
                    Ok(Value::Text(
                        call.app::<ServerUrlObject>()?.0.as_str().to_owned(),
                    ))
                },
            ),
        ],
    )
}

fn blob_hash_type() -> TypeBinding {
    TypeBinding::new(
        "BlobHash",
        vec![
            Function::sync(
                "from_hex",
                None,
                params![("text", "&str")],
                "pub fn from_hex(text: &str) -> Result<Self, ParseError>",
                "Parses 64 hex digits as a SHA-256 blob digest.",
                |call| {
                    let text = call.convert(0, convert::text)?;
                    BlobHash::from_hex(&text)
                        .map(|hash| app(BlobHashObject(hash)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "sha256",
                None,
                params![("bytes", "&[u8]")],
                "pub fn sha256(bytes: &[u8]) -> Self",
                "Computes the SHA-256 digest of `bytes`.",
                |call| {
                    let bytes = call.convert(0, convert_bytes)?;
                    Ok(app(BlobHashObject(BlobHash::sha256(&bytes))))
                },
            ),
            Function::sync(
                "to_hex",
                Some(Receiver::Ref),
                params![],
                "pub fn to_hex(&self) -> String",
                "Lowercase 64-character hex string.",
                |call| Ok(Value::Text(call.app::<BlobHashObject>()?.0.to_hex())),
            ),
        ],
    )
}

fn blossom_url_type() -> TypeBinding {
    TypeBinding::new(
        "BlossomUrl",
        vec![
            Function::sync(
                "parse",
                None,
                params![("text", "&str")],
                "pub fn parse(text: &str) -> Result<Self, ParseError>",
                "Parses an `http` or `https` URL whose final path segment is `<sha256>[.<ext>]`.",
                |call| {
                    let text = call.convert(0, convert::text)?;
                    BlossomUrl::parse(&text)
                        .map(|url| app(BlossomUrlObject(url)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "new",
                None,
                params![
                    ("server", "ServerUrl"),
                    ("sha256", "BlobHash"),
                    ("extension", "Option<String>")
                ],
                "pub fn new(server: ServerUrl, sha256: BlobHash, extension: Option<String>) -> Self",
                "Builds a Blossom URL from its server, digest, and optional file extension.",
                |call| {
                    let server = call.convert(0, convert_server_url)?;
                    let sha256 = call.convert(1, convert_blob_hash)?;
                    let extension =
                        call.convert(2, |value| convert::optional(value, convert::text))?;
                    Ok(app(BlossomUrlObject(BlossomUrl::new(
                        server, sha256, extension,
                    ))))
                },
            ),
            Function::sync(
                "server",
                Some(Receiver::Ref),
                params![],
                "pub fn server(&self) -> &ServerUrl",
                "The Blossom server base URL extracted from this URL.",
                |call| {
                    Ok(app(ServerUrlObject(
                        call.app::<BlossomUrlObject>()?.0.server().clone(),
                    )))
                },
            ),
            Function::sync(
                "sha256",
                Some(Receiver::Ref),
                params![],
                "pub const fn sha256(&self) -> BlobHash",
                "The SHA-256 digest of the referenced blob.",
                |call| {
                    Ok(app(BlobHashObject(
                        call.app::<BlossomUrlObject>()?.0.sha256(),
                    )))
                },
            ),
            Function::sync(
                "extension",
                Some(Receiver::Ref),
                params![],
                "pub fn extension(&self) -> Option<&str>",
                "The optional file extension (without leading `.`).",
                |call| {
                    Ok(call
                        .app::<BlossomUrlObject>()?
                        .0
                        .extension()
                        .map_or(Value::Null, |ext| Value::Text(ext.to_owned())))
                },
            ),
            Function::sync(
                "as_str",
                Some(Receiver::Ref),
                params![],
                "pub fn as_str(&self) -> &str",
                "The rendered URL string.",
                |call| {
                    Ok(Value::Text(
                        call.app::<BlossomUrlObject>()?.0.as_str().to_owned(),
                    ))
                },
            ),
        ],
    )
}

fn server_list_type() -> TypeBinding {
    TypeBinding::new(
        "ServerList",
        vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub fn new() -> Self",
                "An empty kind 10063 Blossom server list.",
                |_| Ok(app(ServerListObject(ServerList::new()))),
            ),
            Function::sync(
                "from",
                None,
                params![("event", "&Event")],
                "fn from(event: &Event) -> Self",
                "Starts editing a kind 10063 server list from an existing event, keeping unrelated tags and content.",
                |call| Ok(app(ServerListObject(ServerList::from(call.event(0)?)))),
            ),
            Function::sync(
                "servers",
                Some(Receiver::Ref),
                params![],
                "pub fn servers(&self) -> Vec<ServerUrl>",
                "Valid `server` tags in order, deduplicated by normalized URL equality.",
                |call| {
                    let servers = call
                        .app::<ServerListObject>()?
                        .0
                        .servers()
                        .into_iter()
                        .map(|url| app(ServerUrlObject(url)))
                        .collect();
                    Ok(Value::List(servers))
                },
            ),
            Function::sync(
                "add_server",
                Some(Receiver::Value),
                params![("url", "&ServerUrl")],
                "pub fn add_server(self, url: &ServerUrl) -> Self",
                "Appends `[\"server\", url]` unless an equivalent server URL is already present.",
                |call| {
                    let url = call.convert(0, convert_server_url)?;
                    Ok(app(ServerListObject(
                        call.app::<ServerListObject>()?.0.clone().add_server(&url),
                    )))
                },
            ),
            Function::sync(
                "remove_server",
                Some(Receiver::Value),
                params![("url", "&ServerUrl")],
                "pub fn remove_server(self, url: &ServerUrl) -> Self",
                "Removes every `server` tag whose value equals `url`.",
                |call| {
                    let url = call.convert(0, convert_server_url)?;
                    Ok(app(ServerListObject(
                        call.app::<ServerListObject>()?
                            .0
                            .clone()
                            .remove_server(&url),
                    )))
                },
            ),
            Function::sync(
                "pubkey",
                Some(Receiver::Value),
                params![("key", "PublicKey")],
                "fn pubkey(self, key: PublicKey) -> Self",
                "Sets the draft's author.",
                |call| {
                    let key = call.public_key(0)?;
                    Ok(app(ServerListObject(
                        call.app::<ServerListObject>()?.0.clone().pubkey(key),
                    )))
                },
            ),
            Function::sync(
                "created_at",
                Some(Receiver::Value),
                params![("created_at", "Timestamp")],
                "fn created_at(self, created_at: Timestamp) -> Self",
                "Sets the creation time; finalization uses the current time otherwise.",
                |call| {
                    let created_at = call.convert(0, convert::timestamp)?;
                    Ok(app(ServerListObject(
                        call.app::<ServerListObject>()?
                            .0
                            .clone()
                            .created_at(created_at),
                    )))
                },
            ),
        ],
    )
    .with_widget(ServerListCard)
}

fn auth_action_type() -> TypeBinding {
    TypeBinding::new(
        "AuthAction",
        vec![
            Function::sync(
                "Upload",
                None,
                params![("sha256", "BlobHash")],
                "Upload(sha256: BlobHash)",
                "Authorizes uploading the blob with digest `sha256`.",
                |call| {
                    let hash = call.convert(0, convert_blob_hash)?;
                    Ok(app(AuthActionObject(AuthAction::Upload(hash))))
                },
            ),
            Function::sync(
                "Get",
                None,
                params![("sha256", "BlobHash")],
                "Get(sha256: BlobHash)",
                "Authorizes downloading the blob with digest `sha256`.",
                |call| {
                    let hash = call.convert(0, convert_blob_hash)?;
                    Ok(app(AuthActionObject(AuthAction::Get(hash))))
                },
            ),
            Function::unit(
                "List",
                "AuthAction::List",
                "Authorizes listing blobs (`t = \"list\"`).",
                app(AuthActionObject(AuthAction::List)),
            ),
            Function::sync(
                "Delete",
                None,
                params![("sha256", "BlobHash")],
                "Delete(sha256: BlobHash)",
                "Authorizes deleting the blob with digest `sha256`.",
                |call| {
                    let hash = call.convert(0, convert_blob_hash)?;
                    Ok(app(AuthActionObject(AuthAction::Delete(hash))))
                },
            ),
        ],
    )
}

fn upload_source_type() -> TypeBinding {
    TypeBinding::new(
        "UploadSource",
        vec![
            Function::sync(
                "bytes",
                None,
                params![("bytes", "impl Into<Bytes>")],
                "pub fn bytes(bytes: impl Into<Bytes>) -> Self",
                "Creates an in-memory upload source.",
                |call| {
                    let bytes = call.convert(0, convert_bytes)?;
                    Ok(app(UploadSourceObject(Once::new(UploadSource::bytes(
                        bytes,
                    )))))
                },
            ),
            Function::sync(
                "file",
                None,
                params![("path", "impl Into<PathBuf>")],
                "pub fn file(path: impl Into<PathBuf>) -> Self",
                "Creates a streaming file upload source from `path`.",
                |call| {
                    let path = call.convert(0, convert::text)?;
                    Ok(app(UploadSourceObject(Once::new(UploadSource::file(path)))))
                },
            ),
        ],
    )
}

fn upload_builder_type() -> TypeBinding {
    TypeBinding::new(
        "UploadBuilder",
        vec![
            Function::sync(
                "content_type",
                Some(Receiver::Value),
                params![("content_type", "impl Into<String>")],
                "pub fn content_type(mut self, content_type: impl Into<String>) -> Self",
                "Sets the `Content-Type` header sent with the uploaded blob.",
                |call| {
                    let content_type = call.convert(0, convert::text)?;
                    let builder = take(call.app::<UploadBuilderObject>()?.0.take())?;
                    Ok(app(UploadBuilderObject(Once::new(
                        builder.content_type(content_type),
                    ))))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(mut self, session: impl Into<Session>) -> Self",
                "Signs the kind 24242 upload auth event as `session` instead of `fava`'s session.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    let builder = take(call.app::<UploadBuilderObject>()?.0.take())?;
                    Ok(app(UploadBuilderObject(Once::new(
                        builder.with_session(session),
                    ))))
                },
            ),
            Function::sync(
                "cancel_token",
                Some(Receiver::Value),
                params![("token", "CancellationToken")],
                "pub fn cancel_token(mut self, token: CancellationToken) -> Self",
                "Cancels hashing, signing, and streaming when triggered.",
                |call| {
                    let token = call
                        .app_arg::<CancellationTokenObject>(0, "CancellationToken")?
                        .0
                        .clone();
                    let builder = take(call.app::<UploadBuilderObject>()?.0.take())?;
                    Ok(app(UploadBuilderObject(Once::new(
                        builder.cancel_token(token),
                    ))))
                },
            ),
            Function::asynchronous(
                "send",
                Some(Receiver::Value),
                params![],
                "pub async fn send(self) -> Result<BlobDescriptor, BlossomError>",
                "Executes the upload and returns the server's `BlobDescriptor`.",
                |call| async move {
                    let builder = take(call.app::<UploadBuilderObject>()?.0.take())?;
                    builder
                        .send()
                        .await
                        .map(|descriptor| app(BlobDescriptorObject(descriptor)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

fn download_builder_type() -> TypeBinding {
    TypeBinding::new(
        "DownloadBuilder",
        vec![
            Function::sync(
                "servers",
                Some(Receiver::Value),
                params![("servers", "impl IntoIterator<Item = ServerUrl>")],
                "pub fn servers(mut self, servers: impl IntoIterator<Item = ServerUrl>) -> Self",
                "Adds explicit fallback servers in caller order.",
                |call| {
                    let servers =
                        call.convert(0, |value| convert::list(value, convert_server_url))?;
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    Ok(app(DownloadBuilderObject(Once::new(
                        builder.servers(servers),
                    ))))
                },
            ),
            Function::sync(
                "author",
                Some(Receiver::Value),
                params![("author", "PublicKey")],
                "pub fn author(mut self, author: PublicKey) -> Self",
                "Sets an author whose kind 10063 servers are resolved lazily if earlier servers fail or none were given.",
                |call| {
                    let author = call.public_key(0)?;
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    Ok(app(DownloadBuilderObject(Once::new(
                        builder.author(author),
                    ))))
                },
            ),
            Function::sync(
                "extension",
                Some(Receiver::Value),
                params![("extension", "impl Into<String>")],
                "pub fn extension(mut self, extension: impl Into<String>) -> Self",
                "Sets or overrides the optional `.<ext>` path suffix requested from servers.",
                |call| {
                    let extension = call.convert(0, convert::text)?;
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    Ok(app(DownloadBuilderObject(Once::new(
                        builder.extension(extension),
                    ))))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(mut self, session: impl Into<Session>) -> Self",
                "Uses `session` instead of `fava`'s session when retrying 401/403 responses with kind 24242 auth.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    Ok(app(DownloadBuilderObject(Once::new(
                        builder.with_session(session),
                    ))))
                },
            ),
            Function::sync(
                "cancel_token",
                Some(Receiver::Value),
                params![("token", "CancellationToken")],
                "pub fn cancel_token(mut self, token: CancellationToken) -> Self",
                "Cancels server discovery, requests, auth retries, and chunk streaming when triggered.",
                |call| {
                    let token = call
                        .app_arg::<CancellationTokenObject>(0, "CancellationToken")?
                        .0
                        .clone();
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    Ok(app(DownloadBuilderObject(Once::new(
                        builder.cancel_token(token),
                    ))))
                },
            ),
            Function::asynchronous(
                "stream",
                Some(Receiver::Value),
                params![],
                "pub async fn stream(self) -> Result<DownloadStream, BlossomError>",
                "Opens the first reachable candidate server and returns a verified `DownloadStream`.",
                |call| async move {
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    builder
                        .stream()
                        .await
                        .map(|stream| app(DownloadStreamObject(AsyncMutex::new(Some(stream)))))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::asynchronous(
                "bytes",
                Some(Receiver::Value),
                params![],
                "pub async fn bytes(self) -> Result<Bytes, BlossomError>",
                "Downloads, verifies SHA-256, and returns the complete blob bytes.",
                |call| async move {
                    let builder = take(call.app::<DownloadBuilderObject>()?.0.take())?;
                    builder
                        .bytes()
                        .await
                        .map(|bytes| app(BytesObject(bytes)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

fn download_stream_type() -> TypeBinding {
    TypeBinding::new(
        "DownloadStream",
        vec![
            Function::sync(
                "sha256",
                Some(Receiver::Ref),
                params![],
                "pub const fn sha256(&self) -> BlobHash",
                "Expected SHA-256 digest being verified.",
                |call| {
                    let guard = call
                        .app::<DownloadStreamObject>()?
                        .0
                        .try_lock()
                        .map_err(|_| Failure::repl("stream is currently in use"))?;
                    let stream = guard
                        .as_ref()
                        .ok_or_else(|| Failure::repl("internal: the value was already moved"))?;
                    Ok(app(BlobHashObject(stream.sha256())))
                },
            ),
            Function::sync(
                "server",
                Some(Receiver::Ref),
                params![],
                "pub fn server(&self) -> &ServerUrl",
                "The Blossom server currently streaming data.",
                |call| {
                    let guard = call
                        .app::<DownloadStreamObject>()?
                        .0
                        .try_lock()
                        .map_err(|_| Failure::repl("stream is currently in use"))?;
                    let stream = guard
                        .as_ref()
                        .ok_or_else(|| Failure::repl("internal: the value was already moved"))?;
                    Ok(app(ServerUrlObject(stream.server().clone())))
                },
            ),
            Function::sync(
                "content_type",
                Some(Receiver::Ref),
                params![],
                "pub fn content_type(&self) -> Option<&str>",
                "The active server's `Content-Type` header, when present.",
                |call| {
                    let guard = call
                        .app::<DownloadStreamObject>()?
                        .0
                        .try_lock()
                        .map_err(|_| Failure::repl("stream is currently in use"))?;
                    let stream = guard
                        .as_ref()
                        .ok_or_else(|| Failure::repl("internal: the value was already moved"))?;
                    Ok(stream
                        .content_type()
                        .map_or(Value::Null, |ct| Value::Text(ct.to_owned())))
                },
            ),
            Function::sync(
                "content_length",
                Some(Receiver::Ref),
                params![],
                "pub const fn content_length(&self) -> Option<u64>",
                "The active server's `Content-Length`, when known.",
                |call| {
                    let guard = call
                        .app::<DownloadStreamObject>()?
                        .0
                        .try_lock()
                        .map_err(|_| Failure::repl("stream is currently in use"))?;
                    let stream = guard
                        .as_ref()
                        .ok_or_else(|| Failure::repl("internal: the value was already moved"))?;
                    Ok(stream
                        .content_length()
                        .map_or(Value::Null, |len| Value::Number(len.into())))
                },
            ),
            Function::asynchronous(
                "next",
                Some(Receiver::Ref),
                params![],
                "pub async fn next(&mut self) -> Option<Result<DownloadChunk, BlossomError>>",
                "Yields the next verified chunk, a `Reset` when falling back to another server, or `null` when complete.",
                |call| async move {
                    let mut guard = call.app::<DownloadStreamObject>()?.0.lock().await;
                    let stream = guard
                        .as_mut()
                        .ok_or_else(|| Failure::repl("internal: the value was already moved"))?;
                    match stream.next().await {
                        None => Ok(Value::Null),
                        Some(Ok(chunk)) => Ok(app(DownloadChunkObject(chunk))),
                        Some(Err(error)) => Err(Failure::call(&error)),
                    }
                },
            ),
            Function::asynchronous(
                "collect",
                Some(Receiver::Value),
                params![],
                "pub async fn collect(mut self) -> Result<Bytes, BlossomError>",
                "Consumes the stream, discarding partial bytes on `Reset`, and returns the SHA-256-verified bytes.",
                |call| async move {
                    let stream = take(call.app::<DownloadStreamObject>()?.0.lock().await.take())?;
                    stream
                        .collect()
                        .await
                        .map(|bytes| app(BytesObject(bytes)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

fn download_chunk_type() -> TypeBinding {
    TypeBinding::new("DownloadChunk", Vec::new())
}

fn list_builder_type() -> TypeBinding {
    TypeBinding::new(
        "ListBuilder",
        vec![
            Function::sync(
                "since",
                Some(Receiver::Value),
                params![("since", "Timestamp")],
                "pub fn since(mut self, since: Timestamp) -> Self",
                "Filters results to blobs uploaded at or after `since`.",
                |call| {
                    let since = call.convert(0, convert::timestamp)?;
                    let builder = take(call.app::<ListBuilderObject>()?.0.take())?;
                    Ok(app(ListBuilderObject(Once::new(builder.since(since)))))
                },
            ),
            Function::sync(
                "until",
                Some(Receiver::Value),
                params![("until", "Timestamp")],
                "pub fn until(mut self, until: Timestamp) -> Self",
                "Filters results to blobs uploaded at or before `until`.",
                |call| {
                    let until = call.convert(0, convert::timestamp)?;
                    let builder = take(call.app::<ListBuilderObject>()?.0.take())?;
                    Ok(app(ListBuilderObject(Once::new(builder.until(until)))))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(mut self, session: impl Into<Session>) -> Self",
                "Uses `session` instead of `fava`'s session when retrying 401/403 responses with kind 24242 auth.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    let builder = take(call.app::<ListBuilderObject>()?.0.take())?;
                    Ok(app(ListBuilderObject(Once::new(
                        builder.with_session(session),
                    ))))
                },
            ),
            Function::sync(
                "cancel_token",
                Some(Receiver::Value),
                params![("token", "CancellationToken")],
                "pub fn cancel_token(mut self, token: CancellationToken) -> Self",
                "Cancels the request and optional auth retry when triggered.",
                |call| {
                    let token = call
                        .app_arg::<CancellationTokenObject>(0, "CancellationToken")?
                        .0
                        .clone();
                    let builder = take(call.app::<ListBuilderObject>()?.0.take())?;
                    Ok(app(ListBuilderObject(Once::new(
                        builder.cancel_token(token),
                    ))))
                },
            ),
            Function::asynchronous(
                "send",
                Some(Receiver::Value),
                params![],
                "pub async fn send(self) -> Result<Vec<BlobDescriptor>, BlossomError>",
                "Executes the list request and returns the parsed `BlobDescriptor` array.",
                |call| async move {
                    let builder = take(call.app::<ListBuilderObject>()?.0.take())?;
                    builder
                        .send()
                        .await
                        .map(|descriptors| {
                            Value::List(
                                descriptors
                                    .into_iter()
                                    .map(|descriptor| app(BlobDescriptorObject(descriptor)))
                                    .collect(),
                            )
                        })
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

fn delete_builder_type() -> TypeBinding {
    TypeBinding::new(
        "DeleteBuilder",
        vec![
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(mut self, session: impl Into<Session>) -> Self",
                "Signs the kind 24242 delete auth event as `session` instead of `fava`'s session.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    let builder = take(call.app::<DeleteBuilderObject>()?.0.take())?;
                    Ok(app(DeleteBuilderObject(Once::new(
                        builder.with_session(session),
                    ))))
                },
            ),
            Function::sync(
                "cancel_token",
                Some(Receiver::Value),
                params![("token", "CancellationToken")],
                "pub fn cancel_token(mut self, token: CancellationToken) -> Self",
                "Cancels signing and HTTP dispatch when triggered.",
                |call| {
                    let token = call
                        .app_arg::<CancellationTokenObject>(0, "CancellationToken")?
                        .0
                        .clone();
                    let builder = take(call.app::<DeleteBuilderObject>()?.0.take())?;
                    Ok(app(DeleteBuilderObject(Once::new(
                        builder.cancel_token(token),
                    ))))
                },
            ),
            Function::asynchronous(
                "send",
                Some(Receiver::Value),
                params![],
                "pub async fn send(self) -> Result<(), BlossomError>",
                "Executes the delete request; succeeds on any 2xx HTTP status.",
                |call| async move {
                    let builder = take(call.app::<DeleteBuilderObject>()?.0.take())?;
                    builder
                        .send()
                        .await
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

fn blob_descriptor_type() -> TypeBinding {
    TypeBinding::new("BlobDescriptor", Vec::new())
}

fn bytes_type() -> TypeBinding {
    TypeBinding::new(
        "Bytes",
        vec![
            Function::sync(
                "from",
                None,
                params![("value", "impl Into<Bytes>")],
                "fn from(value: impl Into<Bytes>) -> Self",
                "Creates a `Bytes` buffer from UTF-8 text, a list of byte integers, or another `Bytes`.",
                |call| {
                    let bytes = call.convert(0, convert_bytes)?;
                    Ok(app(BytesObject(bytes)))
                },
            ),
            Function::sync(
                "len",
                Some(Receiver::Ref),
                params![],
                "pub fn len(&self) -> usize",
                "Number of bytes contained in this `Bytes`.",
                |call| Ok(Value::Number(call.app::<BytesObject>()?.0.len().into())),
            ),
            Function::sync(
                "is_empty",
                Some(Receiver::Ref),
                params![],
                "pub fn is_empty(&self) -> bool",
                "Returns `true` if this `Bytes` has a length of 0.",
                |call| Ok(Value::Bool(call.app::<BytesObject>()?.0.is_empty())),
            ),
        ],
    )
}

fn cancellation_token_type() -> TypeBinding {
    TypeBinding::new(
        "CancellationToken",
        vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub fn new() -> Self",
                "Creates a new `CancellationToken` in the non-cancelled state.",
                |_| Ok(app(CancellationTokenObject(CancellationToken::new()))),
            ),
            Function::sync(
                "cancel",
                Some(Receiver::Ref),
                params![],
                "pub fn cancel(&self)",
                "Cancels this token and any operations listening to it.",
                |call| {
                    call.app::<CancellationTokenObject>()?.0.cancel();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "is_cancelled",
                Some(Receiver::Ref),
                params![],
                "pub fn is_cancelled(&self) -> bool",
                "Returns `true` if this token has been cancelled.",
                |call| {
                    Ok(Value::Bool(
                        call.app::<CancellationTokenObject>()?.0.is_cancelled(),
                    ))
                },
            ),
        ],
    )
}

// --- AppObject wrappers ---

struct ServerUrlObject(ServerUrl);

impl AppObject for ServerUrlObject {
    fn type_name(&self) -> &'static str {
        "ServerUrl"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::Value::String(self.0.as_str().to_owned())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct BlobHashObject(BlobHash);

impl AppObject for BlobHashObject {
    fn type_name(&self) -> &'static str {
        "BlobHash"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::Value::String(self.0.to_hex())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct BlossomUrlObject(BlossomUrl);

impl AppObject for BlossomUrlObject {
    fn type_name(&self) -> &'static str {
        "BlossomUrl"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::Value::String(self.0.as_str().to_owned())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) struct ServerListObject(pub(crate) ServerList);

impl AppObject for ServerListObject {
    fn type_name(&self) -> &'static str {
        "ServerList"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::to_value(self.0.event_builder()).expect("a draft serializes")
    }

    fn builder(&self) -> Option<EventBuilder> {
        Some(self.0.clone().into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct AuthActionObject(AuthAction);

impl AppObject for AuthActionObject {
    fn type_name(&self) -> &'static str {
        "AuthAction"
    }

    fn render(&self) -> serde_json::Value {
        match self.0 {
            AuthAction::Upload(hash) => json!({ "Upload": hash.to_hex() }),
            AuthAction::Get(hash) => json!({ "Get": hash.to_hex() }),
            AuthAction::List => json!("List"),
            AuthAction::Delete(hash) => json!({ "Delete": hash.to_hex() }),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct UploadSourceObject(Once<UploadSource>);
moved_object!(UploadSourceObject, "UploadSource");

struct UploadBuilderObject(Once<UploadBuilder>);
moved_object!(UploadBuilderObject, "UploadBuilder");

struct DownloadBuilderObject(Once<DownloadBuilder>);
moved_object!(DownloadBuilderObject, "DownloadBuilder");

struct DownloadStreamObject(AsyncMutex<Option<DownloadStream>>);

impl AppObject for DownloadStreamObject {
    fn type_name(&self) -> &'static str {
        "DownloadStream"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        json!("DownloadStream")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct DownloadChunkObject(DownloadChunk);

impl AppObject for DownloadChunkObject {
    fn type_name(&self) -> &'static str {
        "DownloadChunk"
    }

    fn render(&self) -> serde_json::Value {
        match &self.0 {
            DownloadChunk::Data(bytes) => json!({ "Data": { "len": bytes.len() } }),
            DownloadChunk::Reset { server } => json!({ "Reset": { "server": server.as_str() } }),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct ListBuilderObject(Once<ListBuilder>);
moved_object!(ListBuilderObject, "ListBuilder");

struct DeleteBuilderObject(Once<DeleteBuilder>);
moved_object!(DeleteBuilderObject, "DeleteBuilder");

struct BlobDescriptorObject(BlobDescriptor);

impl AppObject for BlobDescriptorObject {
    fn type_name(&self) -> &'static str {
        "BlobDescriptor"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::to_value(&self.0).expect("BlobDescriptor serializes")
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "sha256" => Some(app(BlobHashObject(self.0.sha256))),
            "mime_type" => Some(self.0.mime_type.clone().map_or(Value::Null, Value::Text)),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct BytesObject(Bytes);

impl AppObject for BytesObject {
    fn type_name(&self) -> &'static str {
        "Bytes"
    }

    fn render(&self) -> serde_json::Value {
        json!({
            "len": self.0.len(),
            "sha256": BlobHash::sha256(&self.0).to_hex(),
            "utf8": std::str::from_utf8(&self.0).ok(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct CancellationTokenObject(CancellationToken);

impl AppObject for CancellationTokenObject {
    fn type_name(&self) -> &'static str {
        "CancellationToken"
    }

    fn render(&self) -> serde_json::Value {
        json!({ "cancelled": self.0.is_cancelled() })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

// --- Conversions ---

fn convert_server_url(value: &Value) -> Result<ServerUrl, String> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<ServerUrlObject>()
            .map(|wrapped| wrapped.0.clone())
            .ok_or_else(|| format!("expected ServerUrl or URL text, got {}", value.type_name())),
        Value::Text(text) => ServerUrl::parse(text).map_err(|error| error.to_string()),
        other => Err(format!(
            "expected ServerUrl or URL text, got {}",
            other.type_name()
        )),
    }
}

fn convert_blob_hash(value: &Value) -> Result<BlobHash, String> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<BlobHashObject>()
            .map(|wrapped| wrapped.0)
            .ok_or_else(|| {
                format!(
                    "expected BlobHash or 64-hex sha256 text, got {}",
                    value.type_name()
                )
            }),
        Value::Text(text) => BlobHash::from_hex(text).map_err(|error| error.to_string()),
        other => Err(format!(
            "expected BlobHash or 64-hex sha256 text, got {}",
            other.type_name()
        )),
    }
}

fn convert_download_target(value: &Value) -> Result<DownloadTarget, String> {
    match value {
        Value::Native(Native::App(object)) => {
            if let Some(url) = object.as_any().downcast_ref::<BlossomUrlObject>() {
                return Ok(DownloadTarget::Url(url.0.clone()));
            }
            if let Some(hash) = object.as_any().downcast_ref::<BlobHashObject>() {
                return Ok(DownloadTarget::Hash(hash.0));
            }
            Err(format!(
                "expected BlossomUrl, BlobHash, or URL/sha256 text, got {}",
                value.type_name()
            ))
        }
        Value::Text(text) => {
            if let Ok(hash) = BlobHash::from_hex(text) {
                Ok(DownloadTarget::Hash(hash))
            } else {
                BlossomUrl::parse(text)
                    .map(DownloadTarget::Url)
                    .map_err(|error| error.to_string())
            }
        }
        other => Err(format!(
            "expected BlossomUrl, BlobHash, or URL/sha256 text, got {}",
            other.type_name()
        )),
    }
}

fn convert_bytes(value: &Value) -> Result<Bytes, String> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<BytesObject>()
            .map(|wrapped| wrapped.0.clone())
            .ok_or_else(|| {
                format!(
                    "expected Bytes, text, or byte list, got {}",
                    value.type_name()
                )
            }),
        Value::Text(text) => Ok(Bytes::copy_from_slice(text.as_bytes())),
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Value::Number(number) = item else {
                    return Err(format!("expected byte 0..=255, got {}", item.type_name()));
                };
                let byte = number
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| format!("expected byte 0..=255, got {number}"))?;
                out.push(byte);
            }
            Ok(Bytes::from(out))
        }
        other => Err(format!(
            "expected Bytes, text, or byte list, got {}",
            other.type_name()
        )),
    }
}

fn convert_upload_source(value: &Value) -> Result<UploadSource, String> {
    match value {
        Value::Native(Native::App(object)) => {
            if let Some(source) = object.as_any().downcast_ref::<UploadSourceObject>() {
                return source
                    .0
                    .take()
                    .ok_or_else(|| "internal: the value was already moved".to_owned());
            }
            if let Some(bytes) = object.as_any().downcast_ref::<BytesObject>() {
                return Ok(UploadSource::Bytes(bytes.0.clone()));
            }
            Err(format!(
                "expected UploadSource or Bytes, got {}",
                value.type_name()
            ))
        }
        other => Err(format!(
            "expected UploadSource or Bytes, got {}",
            other.type_name()
        )),
    }
}

fn convert_blob_descriptor(value: &Value) -> Result<BlobDescriptor, String> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<BlobDescriptorObject>()
            .map(|wrapped| wrapped.0.clone())
            .ok_or_else(|| format!("expected BlobDescriptor, got {}", value.type_name())),
        other => Err(format!(
            "expected BlobDescriptor, got {}",
            other.type_name()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_accept_native_objects_and_text_forms() {
        let url_text = "http://127.0.0.1:8080";
        let server = convert_server_url(&Value::Text(url_text.to_owned())).unwrap();
        assert_eq!(server.as_str(), url_text);
        assert_eq!(
            convert_server_url(&app(ServerUrlObject(server.clone()))).unwrap(),
            server
        );

        let hash = BlobHash::sha256(b"blossom");
        let parsed_hash = convert_blob_hash(&Value::Text(hash.to_hex())).unwrap();
        assert_eq!(parsed_hash, hash);
        assert_eq!(convert_blob_hash(&app(BlobHashObject(hash))).unwrap(), hash);

        let full_url = BlossomUrl::new(server.clone(), hash, Some("txt".to_owned()));
        assert_eq!(
            convert_download_target(&Value::Text(hash.to_hex())).unwrap(),
            DownloadTarget::Hash(hash)
        );
        assert_eq!(
            convert_download_target(&Value::Text(full_url.as_str().to_owned())).unwrap(),
            DownloadTarget::Url(full_url.clone())
        );
        assert_eq!(
            convert_download_target(&app(BlossomUrlObject(full_url.clone()))).unwrap(),
            DownloadTarget::Url(full_url)
        );
        assert_eq!(
            convert_download_target(&app(BlobHashObject(hash))).unwrap(),
            DownloadTarget::Hash(hash)
        );

        assert_eq!(
            convert_bytes(&Value::Text("abc".to_owned())).unwrap(),
            Bytes::from_static(b"abc")
        );
        assert_eq!(
            convert_bytes(&Value::List(vec![
                Value::Number(1.into()),
                Value::Number(255.into()),
            ]))
            .unwrap(),
            Bytes::from_static(&[1, 255])
        );
    }

    #[test]
    fn blob_descriptor_field_exposes_real_blob_hash_and_mime_type() {
        let hash = BlobHash::sha256(b"x");
        let obj = BlobDescriptorObject(BlobDescriptor {
            url: format!("http://127.0.0.1:8080/{}", hash.to_hex()),
            sha256: hash,
            size: 1,
            mime_type: Some("text/plain".to_owned()),
            uploaded: fava_primitives::Timestamp::from_secs(42),
        });
        let field_hash = obj.field("sha256").expect("sha256 field");
        assert_eq!(convert_blob_hash(&field_hash).unwrap(), hash);
        assert_eq!(
            obj.field("mime_type").map(|v| v.to_json()),
            Some(json!("text/plain"))
        );
    }
}
