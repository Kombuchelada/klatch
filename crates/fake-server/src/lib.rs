//! A stand-in for a BlueBubbles 1.x server, for tests and for trying the app without real
//! messages. Its filtering rules (`before` exclusive, `after` inclusive, no chats on some
//! events) were copied from a real 1.9.12 server.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Path, Query, Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::broadcast};

pub const PASSWORD: &str = "p@ss word+100%";

#[derive(Clone)]
enum Push {
    Event(&'static str, Value),
    Drop,
}

#[derive(Default)]
struct Data {
    contacts: Vec<Value>,
    chats: Vec<Value>,
    messages: Vec<Value>,
    files: Vec<(String, &'static str, Vec<u8>)>,
    requests: BTreeSet<String>,
    refused: usize,
    offline: bool,
}

#[derive(Clone)]
pub struct Server {
    data: Arc<Mutex<Data>>,
    push: broadcast::Sender<Push>,
    pub url: String,
}

type Params = Query<std::collections::HashMap<String, String>>;

impl Server {
    pub async fn start(address: &str) -> Self {
        let listener = TcpListener::bind(address).await.expect("a free port");
        let url = format!("http://{}", listener.local_addr().expect("bound"));
        let server = Self {
            data: Arc::default(),
            push: broadcast::channel(64).0,
            url,
        };
        let app = Router::new()
            .route(
                "/api/v1/server/info",
                get(|| async { ok(json!({"server_version": "1.9.12"})) }),
            )
            .route(
                "/api/v1/contact",
                get(|State(s): State<Self>| async move { ok(json!(s.lock().contacts)) }),
            )
            .route("/api/v1/chat/query", post(chats))
            .route("/api/v1/message/query", post(messages))
            .route("/api/v1/message/{guid}", get(message))
            .route("/api/v1/attachment/{guid}/download", get(file))
            .route("/socket.io/", get(socket))
            .fallback(|| async { StatusCode::NOT_FOUND })
            .layer(middleware::from_fn_with_state(server.clone(), guard))
            .with_state(server.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        server
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().expect("no panics while locked")
    }

    pub fn add_contact(&self, name: &str, phone: &str) {
        self.lock()
            .contacts
            .push(json!({"displayName": name, "phoneNumbers": [{"address": phone}], "emails": []}));
    }

    pub fn add_chat(&self, guid: &str, name: &str, people: &[&str]) {
        let participants: Vec<Value> = people
            .iter()
            .map(|p| json!({"originalROWID": handle_id(p), "address": p}))
            .collect();
        self.lock().chats.push(json!({
            "guid": guid, "displayName": name, "participants": participants, "isArchived": false,
            "style": if guid.contains(";+;") { 43 } else { 45 },
            "chatIdentifier": guid.rsplit(';').next(),
        }));
    }

    /// Stores a message as if Messages had received it. `extra` overrides fields.
    pub fn add_message(
        &self,
        chat: &str,
        guid: &str,
        from: Option<&str>,
        date: i64,
        text: &str,
        extra: Value,
    ) -> Value {
        let mut data = self.lock();
        let mut message = json!({
            "originalROWID": data.messages.len() + 1, "guid": guid, "text": text,
            "dateCreated": date, "isFromMe": from.is_none(), "itemType": 0, "groupActionType": 0,
            "error": 0, "attachments": [], "chats": [{"guid": chat}],
            "handle": from.map(|f| json!({"originalROWID": handle_id(f), "address": f})),
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            message[key] = value.clone();
        }
        data.messages.push(message.clone());
        message
    }

    pub fn add_file(&self, guid: &str, mime: &'static str, content: Vec<u8>) {
        self.lock().files.push((guid.into(), mime, content));
    }

    pub fn emit(&self, event: &'static str, data: Value) {
        _ = self.push.send(Push::Event(event, data));
    }

    /// Cuts live connections, and refuses new requests while `offline`.
    pub fn set_offline(&self, offline: bool) {
        self.lock().offline = offline;
        if offline {
            _ = self.push.send(Push::Drop);
        }
    }

    pub fn listeners(&self) -> usize {
        self.push.receiver_count()
    }

    /// `METHOD /path` of everything asked for so far, ids replaced.
    pub fn requests(&self) -> BTreeSet<String> {
        self.lock().requests.clone()
    }

    /// How many requests came with a wrong password.
    pub fn refused(&self) -> usize {
        self.lock().refused
    }
}

fn handle_id(address: &str) -> u64 {
    address
        .bytes()
        .fold(7, |h, b| (h * 31 + u64::from(b)) % 1_000_003)
}

fn ok(data: Value) -> Json<Value> {
    Json(json!({"status": 200, "message": "Success", "data": data}))
}

async fn guard(
    State(s): State<Server>,
    Query(q): Params,
    request: Request,
    next: Next,
) -> Response {
    {
        let mut data = s.lock();
        if data.offline {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        if q.get("password").map(String::as_str) != Some(PASSWORD) {
            data.refused += 1;
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let path: Vec<&str> = request.uri().path().split('/').collect();
        let path = match path.as_slice() {
            ["", "api", "v1", "message", id] if *id != "query" => "/api/v1/message/:id".into(),
            ["", "api", "v1", "attachment", _, rest] => format!("/api/v1/attachment/:id/{rest}"),
            _ => request.uri().path().to_owned(),
        };
        data.requests.insert(format!("{} {path}", request.method()));
    }
    next.run(request).await
}

fn window(items: Vec<Value>, body: &Value) -> Value {
    let offset = body["offset"].as_u64().unwrap_or(0) as usize;
    let limit = body["limit"].as_u64().unwrap_or(100) as usize;
    items.into_iter().skip(offset).take(limit).collect()
}

async fn chats(State(s): State<Server>, Json(body): Json<Value>) -> Json<Value> {
    let data = s.lock();
    let mut chats = data.chats.clone();
    for chat in &mut chats {
        let last = data
            .messages
            .iter()
            .filter(|m| m["chats"][0]["guid"] == chat["guid"])
            .max_by_key(|m| m["dateCreated"].as_i64());
        if let Some(last) = last {
            // The real server leaves these out here.
            let mut last = last.clone();
            last["attachments"] = json!([]);
            last["chats"] = json!([]);
            last["handleId"] = last["handle"]["originalROWID"].as_u64().unwrap_or(0).into();
            last["handle"] = Value::Null;
            chat["lastMessage"] = last;
        }
    }
    chats.sort_by_key(|c| std::cmp::Reverse(c["lastMessage"]["dateCreated"].as_i64()));
    ok(window(chats, &body))
}

async fn messages(State(s): State<Server>, Json(body): Json<Value>) -> Json<Value> {
    let date = |m: &Value| m["dateCreated"].as_i64().unwrap_or(0);
    let mut found: Vec<Value> = s
        .lock()
        .messages
        .iter()
        .filter(|m| body["chatGuid"].is_null() || m["chats"][0]["guid"] == body["chatGuid"])
        .filter(|m| body["before"].as_i64().is_none_or(|b| date(m) < b))
        .filter(|m| body["after"].as_i64().is_none_or(|a| date(m) >= a))
        .cloned()
        .collect();
    found.sort_by_key(date);
    if body["sort"] != "ASC" {
        found.reverse();
    }
    ok(window(found, &body))
}

async fn message(State(s): State<Server>, Path(guid): Path<String>) -> Response {
    match s
        .lock()
        .messages
        .iter()
        .find(|m| m["guid"] == guid.as_str())
    {
        Some(m) => ok(m.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn file(State(s): State<Server>, Path(guid): Path<String>) -> Response {
    match s.lock().files.iter().find(|(g, ..)| *g == guid) {
        Some((_, mime, content)) => {
            ([("content-type", *mime)], Bytes::from(content.clone())).into_response()
        }
        None => {
            let error =
                json!({"type": "Server Error", "message": "Attachment does not exist in disk!"});
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"status": 500, "error": error})),
            )
                .into_response()
        }
    }
}

async fn socket(State(s): State<Server>, upgrade: WebSocketUpgrade) -> Response {
    let pushes = s.push.subscribe();
    upgrade.on_upgrade(move |ws| async move { _ = serve_socket(ws, pushes).await })
}

async fn serve_socket(
    mut ws: WebSocket,
    mut pushes: broadcast::Receiver<Push>,
) -> Result<(), axum::Error> {
    ws.send(Message::text(
        r#"0{"sid":"a","upgrades":[],"pingInterval":25000,"pingTimeout":20000}"#,
    ))
    .await?;
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.reset();
    loop {
        tokio::select! {
            _ = ping.tick() => ws.send(Message::text("2")).await?,
            incoming = ws.recv() => match incoming {
                Some(Ok(Message::Text(t))) if t.as_str() == "40" => ws.send(Message::text(r#"40{"sid":"b"}"#)).await?,
                Some(Ok(_)) => {}
                _ => return Ok(()),
            },
            push = pushes.recv() => match push {
                Ok(Push::Event(name, data)) => ws.send(Message::text(format!("42{}", json!([name, data])))).await?,
                _ => return Ok(()),
            }
        }
    }
}
