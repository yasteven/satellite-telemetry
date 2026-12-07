//! Independent recording process. The catalog actor owns state; websocket and
//! disk/remux workers do I/O. No actor select callback awaits another operation.
use crate::error::{ApiError, Result};
use axum::{
    Json, Router,
    body::Body,
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path as FsPath, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs,
    io::AsyncWriteExt,
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

const MAX_CHUNK: usize = 2 * 1024 * 1024;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub status: String,
    pub bytes: u64,
    pub duration_seconds: f64,
    pub mime_type: String,
    pub error: Option<String>,
}
impl Recording {
    fn active(&self) -> bool {
        matches!(
            self.status.as_str(),
            "recording" | "processing" | "deleting"
        )
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    name: String,
    mime_type: String,
}

enum Command {
    List(oneshot::Sender<Vec<Recording>>),
    Get(Uuid, oneshot::Sender<Option<Recording>>),
    Start(Recording, Box<WebSocket>),
    Progress(Recording),
    Delete(Uuid, oneshot::Sender<Result<()>>),
}
enum Completion {
    Saved(Recording),
    Deleted(Uuid, std::io::Result<()>, oneshot::Sender<Result<()>>),
    Rejected,
}
#[derive(Clone)]
struct Handle {
    tx: mpsc::Sender<Command>,
    root: PathBuf,
}
impl Handle {
    async fn request<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Command) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .try_send(make(tx))
            .map_err(|_| ApiError::unavailable("Recording mailbox is full or stopped"))?;
        tokio::time::timeout(Duration::from_secs(5), rx)
            .await
            .map_err(|_| ApiError::unavailable("Recording service timed out"))?
            .map_err(|_| ApiError::unavailable("Recording service stopped"))
    }
}

async fn save(root: &FsPath, item: &Recording) -> std::io::Result<()> {
    let tmp = root.join(format!("{}.json.tmp", item.id));
    let mut file = fs::File::create(&tmp).await?;
    file.write_all(&serde_json::to_vec(item)?).await?;
    file.sync_all().await?;
    fs::rename(tmp, root.join(format!("{}.json", item.id))).await?;
    // Persist the directory entry as well as the file before publishing completion.
    fs::File::open(root).await?.sync_all().await
}
async fn load(root: &FsPath) -> std::io::Result<BTreeMap<Uuid, Recording>> {
    fs::create_dir_all(root).await?;
    let mut entries = fs::read_dir(root).await?;
    let mut items = BTreeMap::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(mut item) = fs::read(&path)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<Recording>(&b).ok())
        else {
            return Err(std::io::Error::other(format!(
                "Unreadable recording metadata: {}",
                path.display()
            )));
        };
        if path.file_stem().and_then(|s| s.to_str()) != Some(item.id.to_string().as_str()) {
            return Err(std::io::Error::other("Recording filename/id mismatch"));
        }
        for suffix in ["part.webm", "webm", "finalizing.webm"] {
            if let Ok(meta) = fs::metadata(root.join(format!("{}.{}", item.id, suffix))).await {
                item.bytes = item.bytes.max(meta.len());
            }
        }
        if item.active() {
            item.status = "interrupted".into();
            item.error = Some("Recording service restarted before finalization".into());
            save(root, &item).await?;
        }
        items.insert(item.id, item);
    }
    Ok(items)
}

async fn actor(
    mut rx: mpsc::Receiver<Command>,
    handle: Handle,
    mut stop: watch::Receiver<bool>,
    mut items: BTreeMap<Uuid, Recording>,
) {
    let mut jobs = JoinSet::new();
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            Some(command) = rx.recv() => match command {
                Command::List(reply) => {
                    let mut list: Vec<_> = items.values().cloned().collect();
                    list.sort_by_key(|r| std::cmp::Reverse((r.created_at, r.id)));
                    let _ = reply.send(list);
                },
                Command::Get(id, reply) => { let _ = reply.send(items.get(&id).cloned()); },
                Command::Progress(item) => {
                    if items.get(&item.id).is_some_and(|current| current.status == "recording" || (current.status == "processing" && item.status == "processing")) { items.insert(item.id, item); }
                },
                Command::Start(item, mut socket) => {
                    let active = items.values().filter(|r| r.active()).count();
                    let reserved: u64 = items.values().map(|r| if r.active() { MAX_BYTES } else { r.bytes }).sum();
                    if active >= 2 || items.len() >= 100 || reserved + MAX_BYTES > MAX_TOTAL {
                        jobs.spawn(async move {
                            let _ = tell(&mut socket, serde_json::json!({"type":"error","message":"Recording capacity reached; stop a session or delete old recordings"})).await;
                            Completion::Rejected
                        });
                    } else {
                        items.insert(item.id, item.clone());
                        let handle = handle.clone();
                        let stop = stop.clone();
                        jobs.spawn(async move { Completion::Saved(capture(*socket, item, handle, stop).await) });
                    }
                },
                Command::Delete(id, reply) => {
                    match items.get_mut(&id) {
                        None => { let _ = reply.send(Err(ApiError::missing("Recording not found"))); },
                        Some(item) if item.active() => { let _ = reply.send(Err(ApiError::new(StatusCode::CONFLICT, "recording_active", "Stop recording before deleting it"))); },
                        Some(item) => {
                            item.status = "deleting".into();
                            let root = handle.root.clone();
                            jobs.spawn(async move { Completion::Deleted(id, remove_files(&root, id).await, reply) });
                        }
                    }
                }
            },
            completion = jobs.join_next(), if !jobs.is_empty() => match completion {
                Some(Ok(Completion::Saved(item))) => { items.insert(item.id, item); },
                Some(Ok(Completion::Deleted(id, result, reply))) => {
                    let result = match result {
                        Ok(()) => { items.remove(&id); Ok(()) },
                        Err(error) => {
                            if let Some(item) = items.get_mut(&id) { item.status = "failed".into(); item.error = Some(error.to_string()); }
                            Err(ApiError::unavailable("Could not delete recording"))
                        }
                    };
                    let _ = reply.send(result);
                },
                Some(Err(error)) => tracing::error!(%error, "Recording worker failed"),
                _ => {}
            }
        }
    }
    // Workers observe stop themselves and persist interruption before shutdown.
    let _ = tokio::time::timeout(Duration::from_secs(8), async {
        while jobs.join_next().await.is_some() {}
    })
    .await;
    jobs.shutdown().await;
}
async fn remove_files(root: &FsPath, id: Uuid) -> std::io::Result<()> {
    // Metadata is removed last, so a failed delete remains visible/retryable.
    for suffix in ["part.webm", "finalizing.webm", "webm", "json.tmp", "json"] {
        match fs::remove_file(root.join(format!("{id}.{suffix}"))).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
async fn tell(socket: &mut WebSocket, value: serde_json::Value) -> std::result::Result<(), String> {
    tokio::time::timeout(
        Duration::from_secs(5),
        socket.send(Message::Text(value.to_string().into())),
    )
    .await
    .map_err(|_| "Recording client is not responding".to_string())?
    .map_err(|e| e.to_string())
}
async fn receive(socket: &mut WebSocket) -> std::result::Result<Message, String> {
    tokio::time::timeout(IDLE, socket.recv())
        .await
        .map_err(|_| "No recording data for 30 seconds".to_string())?
        .ok_or_else(|| "Recording connection closed before stop".to_string())?
        .map_err(|e| e.to_string())
}
async fn capture(
    mut socket: WebSocket,
    mut item: Recording,
    handle: Handle,
    mut stop: watch::Receiver<bool>,
) -> Recording {
    let started = tokio::time::Instant::now();
    let outcome = async {
        save(&handle.root, &item).await.map_err(|e| e.to_string())?;
        let raw = handle.root.join(format!("{}.part.webm", item.id));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&raw).await.map_err(|e| e.to_string())?;
        tell(&mut socket, serde_json::json!({"type":"started","id":item.id,"maxChunkBytes":MAX_CHUNK,"maxBytes":MAX_BYTES})).await?;
        loop {
            let message = tokio::select! {
                _ = stop.changed() => return Err("Recording service is shutting down".to_string()),
                _ = tokio::time::sleep_until(started + Duration::from_secs(3600)) => return Err("Recording limit is one hour".to_string()),
                result = receive(&mut socket) => result?,
            };
            match message {
                Message::Binary(data) => {
                    if data.len() > MAX_CHUNK || item.bytes + data.len() as u64 > MAX_BYTES {
                        return Err("Recording size limit exceeded".into());
                    }
                    tokio::time::timeout(IDLE, file.write_all(&data)).await.map_err(|_| "Recording disk stalled")?.map_err(|e| e.to_string())?;
                    item.bytes += data.len() as u64;
                    item.duration_seconds = started.elapsed().as_secs_f64();
                    let _ = handle.tx.try_send(Command::Progress(item.clone()));
                    // ACK means written to the OS; finalization below syncs durable bytes.
                    tell(&mut socket, serde_json::json!({"type":"ack","bytes":item.bytes})).await?;
                },
                Message::Text(text) if text.as_str() == "stop" => break,
                Message::Ping(_) | Message::Pong(_) => {},
                _ => return Err("Recording stopped without a valid stop message".into()),
            }
        }
        if item.bytes == 0 { return Err("Recording contains no media".into()); }
        file.sync_all().await.map_err(|e| e.to_string())?;
        drop(file);
        item.status = "processing".into();
        let _ = handle.tx.try_send(Command::Progress(item.clone()));
        save(&handle.root, &item).await.map_err(|e| e.to_string())?;
        let _ = tell(&mut socket, serde_json::json!({"type":"processing","id":item.id})).await;
        let finalizing = handle.root.join(format!("{}.finalizing.webm", item.id));
        // Copy codecs, do not render/transcode: add duration/cues for browser seeking.
        // Restrict the demuxer/protocol and output size; inputs are untrusted media.
        let mut child = tokio::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-f", "matroska", "-i"])
            .arg(&raw).args(["-map", "0:v:0", "-map", "0:a:0", "-c", "copy", "-fs", "300000000", "-f", "webm"])
            .arg(&finalizing).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .kill_on_drop(true).spawn().map_err(|e| format!("Cannot start ffmpeg: {e}"))?;
        let status = tokio::select! {
            _ = stop.changed() => return Err("Recording service stopped during finalization".into()),
            result = tokio::time::timeout(Duration::from_secs(60), child.wait()) => result.map_err(|_| "Finalization timed out")?.map_err(|e| e.to_string())?,
        };
        if !status.success() { return Err("Could not finalize WebM with video and microphone audio".into()); }
        let bytes = fs::metadata(&finalizing).await.map_err(|e| e.to_string())?.len();
        if bytes == 0 || bytes >= 300000000 { return Err("Finalized media exceeds the output limit".into()); }
        fs::File::open(&finalizing).await.map_err(|e| e.to_string())?.sync_all().await.map_err(|e| e.to_string())?;
        fs::rename(finalizing, handle.root.join(format!("{}.webm", item.id))).await.map_err(|e| e.to_string())?;
        item.bytes = bytes;
        item.status = "ready".into();
        save(&handle.root, &item).await.map_err(|e| e.to_string())?;
        let _ = fs::remove_file(raw).await;
        let _ = tell(&mut socket, serde_json::json!({"type":"saved","recording":item})).await;
        Ok::<(), String>(())
    }.await;
    if let Err(error) = outcome {
        item.status = "interrupted".into();
        item.error = Some(error.clone());
        if let Err(e) = save(&handle.root, &item).await {
            tracing::error!(%e, "Failed to persist recording error");
        }
        let _ = tell(
            &mut socket,
            serde_json::json!({"type":"error","message":error}),
        )
        .await;
    }
    let _ = socket.send(Message::Close(None)).await;
    item
}

async fn stream(
    State(handle): State<Handle>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response> {
    // Browsers must originate from the explicitly configured cockpit, forwarded by gateway.
    let allowed =
        std::env::var("RECORDING_ORIGIN").unwrap_or_else(|_| "http://localhost:8080".into());
    if headers.get("origin").and_then(|h| h.to_str().ok()) != Some(allowed.as_str()) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "invalid_origin",
            "Recording origin is not allowed",
        ));
    }
    Ok(ws.max_message_size(MAX_CHUNK).max_frame_size(MAX_CHUNK).on_upgrade(move |mut socket| async move {
        let first = receive(&mut socket).await;
        let start = match first {
            Ok(Message::Text(text)) => serde_json::from_str::<Start>(&text).ok(),
            _ => None,
        };
        let Some(start) = start.filter(|s| !s.name.trim().is_empty() && s.name.len() <= 120 && !s.name.chars().any(char::is_control)
            && ["video/webm;codecs=vp8,opus", "video/webm;codecs=vp9,opus", "video/webm"].contains(&s.mime_type.as_str())) else {
            let _ = tell(&mut socket, serde_json::json!({"type":"error","message":"Expected recording name and WebM MIME type"})).await;
            return;
        };
        let item = Recording { id: Uuid::new_v4(), name: start.name.trim().into(), created_at: Utc::now(), status: "recording".into(), bytes: 0, duration_seconds: 0.0, mime_type: "video/webm".into(), error: None };
        if let Err(error) = handle.tx.try_send(Command::Start(item, Box::new(socket)))
            && let Command::Start(_, mut socket) = error.into_inner() {
                let _ = tell(&mut socket, serde_json::json!({"type":"error","message":"Recording service is busy"})).await;
        }
    }).into_response())
}
fn id(value: String) -> Result<Uuid> {
    value
        .parse()
        .map_err(|_| ApiError::invalid("Recording id must be a UUID"))
}
async fn list(State(handle): State<Handle>) -> Result<Json<Vec<Recording>>> {
    Ok(Json(handle.request(Command::List).await?))
}
async fn delete(State(handle): State<Handle>, Path(value): Path<String>) -> Result<StatusCode> {
    let id = id(value)?;
    handle.request(|tx| Command::Delete(id, tx)).await??;
    Ok(StatusCode::NO_CONTENT)
}
async fn media(
    State(handle): State<Handle>,
    Path(value): Path<String>,
    request: Request<Body>,
) -> Result<Response> {
    let id = id(value)?;
    let item = handle
        .request(|tx| Command::Get(id, tx))
        .await?
        .ok_or_else(|| ApiError::missing("Recording not found"))?;
    if item.status != "ready" {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "not_ready",
            "Recording is not ready for playback",
        ));
    }
    let response = ServeFile::new(handle.root.join(format!("{id}.webm")))
        .oneshot(request)
        .await;
    Ok(response.unwrap().map(Body::new))
}

pub async fn serve() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let root =
        PathBuf::from(std::env::var_os("RECORDING_DIR").unwrap_or_else(|| "recordings".into()));
    let items = load(&root).await?;
    let (tx, rx) = mpsc::channel(128);
    let handle = Handle { tx, root };
    let (shutdown, stop) = watch::channel(false);
    let actor_task = tokio::spawn(actor(rx, handle.clone(), stop.clone(), items));
    let app = Router::new()
        .route(
            "/health",
            get(|State(handle): State<Handle>| async move {
                let entries = handle.request(Command::List).await?;
                Ok::<_, ApiError>(Json(
                    serde_json::json!({"status":"ok", "recordings": entries.len()}),
                ))
            }),
        )
        .route("/recordings", get(list))
        .route("/recordings/stream", get(stream))
        .route("/recordings/{id}", axum::routing::delete(delete))
        .route("/recordings/{id}/media", get(media))
        .with_state(handle);
    let bind = std::env::var("RECORDING_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8090".into());
    let listener = tokio::net::TcpListener::bind(bind).await?;
    let signal = async move {
        #[cfg(unix)]
        {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("SIGTERM handler");
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        let _ = shutdown.send(true);
    };
    axum::serve(listener, app)
        .with_graceful_shutdown(signal)
        .await?;
    actor_task.await?;
    Ok(())
}
