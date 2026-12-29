//! A stand-in for a BlueBubbles 1.x server, for tests and for trying the app without real
//! messages. Its filtering rules (`before` exclusive, `after` inclusive, no chats on some
//! events) were copied from a real 1.9.12 server, and its answers to sending from that version's
//! source.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Multipart, Path, Query, Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::broadcast};

pub const PASSWORD: &str = "p@ss word+100%";

#[derive(Clone)]
enum Push {
    Event(&'static str, Value),
    Drop,
}

/// What happens to the messages the app sends.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Sending {
    #[default]
    Works,
    /// Messages takes it, and says it couldn't be delivered.
    Rejected,
    /// Messages never confirms, so the server gives up waiting.
    NoAnswer,
}

/// Something the app asked to send.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub chat: String,
    pub temp_guid: String,
    /// The text, or the name of the file.
    pub content: String,
    /// The message it answers, or empty.
    pub reply_to: String,
}

#[derive(Default)]
struct Data {
    sending: Sending,
    sent: Vec<Sent>,
    private_api: bool,
    acts: Vec<String>,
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
                get(|State(s): State<Self>| async move {
                    let there = s.lock().private_api;
                    ok(json!({
                        "server_version": "1.9.12", "os_version": "15.6.1", "private_api": there,
                        "helper_connected": there,
                    }))
                }),
            )
            .route(
                "/api/v1/contact",
                get(|State(s): State<Self>| async move { ok(json!(s.lock().contacts)) }),
            )
            .route("/api/v1/chat/query", post(chats))
            .route("/api/v1/message/query", post(messages))
            .route("/api/v1/message/text", post(send_text))
            .route("/api/v1/message/attachment", post(send_file))
            .route("/api/v1/message/react", post(react))
            .route("/api/v1/message/{guid}", get(message))
            .route("/api/v1/message/{guid}/{what}", post(change_message))
            .route("/api/v1/chat/new", post(create_group))
            .route("/api/v1/chat/{guid}", put(rename))
            .route(
                "/api/v1/chat/{guid}/typing",
                post(|s, p| chat_act(s, p, "typing"))
                    .delete(|s, p| chat_act(s, p, "stopped typing")),
            )
            .route(
                "/api/v1/chat/{guid}/read",
                post(|s, p| chat_act(s, p, "read")),
            )
            .route(
                "/api/v1/chat/{guid}/leave",
                post(|s, p| chat_act(s, p, "left")),
            )
            .route("/api/v1/chat/{guid}/participant/{what}", post(participant))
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

    /// `photo` is a base64 image.
    pub fn add_photo(&self, name: &str, photo: &str) {
        for c in &mut self.lock().contacts {
            if c["displayName"] == name {
                c["avatar"] = json!(photo);
            }
        }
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

    /// 0 for a known sender, 1 for an unknown one, 2 for spam.
    pub fn set_filtered(&self, chat: &str, level: i64) {
        for c in &mut self.lock().chats {
            if c["guid"] == chat {
                c["isFiltered"] = json!(level > 0);
                c["_filtered"] = json!(level);
            }
        }
    }

    /// Whether the Mac considers a message unread. The API never says so on the message itself.
    pub fn set_unread(&self, message: &str, unread: bool) {
        for m in &mut self.lock().messages {
            if m["guid"] == message {
                m["_unread"] = json!(unread);
            }
        }
    }

    pub fn set_private_api(&self, there: bool) {
        self.lock().private_api = there;
    }

    /// What was asked of the Private API so far, except for sending.
    pub fn acts(&self) -> Vec<String> {
        self.lock().acts.clone()
    }

    /// Notes an act, or refuses it.
    fn act(&self, what: String) -> Result<(), Box<Response>> {
        let mut data = self.lock();
        if !data.private_api {
            return Err(Box::new(broken("iMessage Private API is not enabled!")));
        }
        data.acts.push(what);
        Ok(())
    }

    pub fn set_sending(&self, sending: Sending) {
        self.lock().sending = sending;
    }

    /// Everything the app asked to send so far.
    pub fn sent(&self) -> Vec<Sent> {
        self.lock().sent.clone()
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
            ["", "api", "v1", "message", id] if !["query", "text", "attachment"].contains(id) => {
                "/api/v1/message/:id".into()
            }
            ["", "api", "v1", "chat", id, rest @ ..] if !["query", "new"].contains(id) => {
                format!("/api/v1/chat/:id/{}", rest.join("/"))
            }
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
    let data = s.lock();
    let matches = |m: &Value| match body["where"][0]["statement"].as_str() {
        None => true,
        Some("chat.is_filtered = 2") => data
            .chats
            .iter()
            .any(|c| c["guid"] == m["chats"][0]["guid"] && c["_filtered"] == 2),
        Some(s) if s.starts_with("message.is_read = 0 AND message.is_from_me = 0") => {
            m["_unread"] == true
        }
        Some(s) => panic!("the fake server doesn't know: {s}"),
    };
    let mut found: Vec<Value> = data
        .messages
        .iter()
        .filter(|m| body["chatGuid"].is_null() || m["chats"][0]["guid"] == body["chatGuid"])
        .filter(|m| matches(m))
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

async fn send_text(State(s): State<Server>, Json(body): Json<Value>) -> Response {
    let field = |name: &str| body[name].as_str().unwrap_or("").to_owned();
    if field("method") == "private-api" && !s.lock().private_api {
        return broken("iMessage Private API is not enabled!");
    }
    let sent = Sent {
        chat: field("chatGuid"),
        temp_guid: field("tempGuid"),
        content: field("message"),
        reply_to: field("selectedMessageGuid"),
    };
    let text = sent.content.clone();
    deliver(&s, sent, &text, json!([])).await
}

async fn send_file(State(s): State<Server>, mut form: Multipart) -> Response {
    let mut fields = std::collections::HashMap::new();
    let mut size = 0;
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name().unwrap_or("").to_owned();
        if name == "attachment" {
            size = field.bytes().await.map_or(0, |b| b.len());
        } else {
            fields.insert(name, field.text().await.unwrap_or_default());
        }
    }
    let mut field = |name: &str| fields.remove(name).unwrap_or_default();
    let sent = Sent {
        chat: field("chatGuid"),
        temp_guid: field("tempGuid"),
        content: field("name"),
        reply_to: field("selectedMessageGuid"),
    };
    if size == 0 || sent.content.is_empty() || sent.content.contains('/') {
        return refuse("Attachment not provided or was empty!");
    }
    let attachments = json!([{
        "guid": format!("file-{}", sent.temp_guid), "transferName": sent.content,
        "totalBytes": size,
    }]);
    deliver(&s, sent, "\u{fffc}", attachments).await
}

fn refuse(why: &str) -> Response {
    let error = json!({"type": "Validation Error", "message": why});
    let body = json!({"status": 400, "error": error});
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

fn broken(why: &str) -> Response {
    let error = json!({"type": "iMessage Error", "message": why});
    let body = json!({"status": 500, "error": error});
    (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

async fn react(State(s): State<Server>, Json(body): Json<Value>) -> Response {
    let field = |name: &str| body[name].as_str().unwrap_or("").to_owned();
    let (message, reaction) = (field("selectedMessageGuid"), field("reaction"));
    if let Err(no) = s.act(format!("{reaction} {message}")) {
        return *no;
    }
    let n = s.lock().messages.len();
    let extra = json!({
        "associatedMessageGuid": format!("p:0/{message}"), "associatedMessageType": reaction,
    });
    let text = "Reacted to “…”";
    let id = format!("reaction-{n}");
    ok(s.add_message(&field("chatGuid"), &id, None, now(), text, extra)).into_response()
}

async fn change_message(
    State(s): State<Server>,
    Path((guid, what)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let text = body["editedMessage"].as_str().unwrap_or("");
    if let Err(no) = s.act(format!("{what} {guid} {text}").trim().to_owned()) {
        return *no;
    }
    let mut data = s.lock();
    let failing = data.sending != Sending::Works;
    let Some(message) = data
        .messages
        .iter_mut()
        .find(|m| m["guid"] == guid.as_str())
    else {
        return refuse("Selected message does not exist!");
    };
    if failing {
        // As seen on macOS 27: Messages crashed, and this is all the server knows.
        return ok(message.clone()).into_response();
    }
    message["dateEdited"] = json!(now());
    // An unsent message is only empty: nothing sets `dateRetracted`.
    message["text"] = if what == "unsend" {
        Value::Null
    } else {
        json!(text)
    };
    ok(message.clone()).into_response()
}

async fn create_group(State(s): State<Server>, Json(body): Json<Value>) -> Response {
    let people: Vec<&str> = body["addresses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let text = body["message"].as_str().unwrap_or("");
    if body["method"] != "private-api" && people.len() > 1 {
        return broken("Cannot create group chats on macOS Big Sur or newer!");
    }
    if text.is_empty() {
        return broken("A message is required when creating chats with the Private API!");
    }
    if let Err(no) = s.act(format!("create {} {text}", people.join(" "))) {
        return *no;
    }
    if s.lock().sending == Sending::NoAnswer {
        return broken("Failed to create new chat! Message not found after 30 seconds!");
    }
    let n = s.lock().chats.len();
    let guid = format!("any;+;group{n}");
    s.add_chat(&guid, "", &people);
    let message = s.add_message(&guid, &format!("first-{n}"), None, now(), text, json!({}));
    s.emit("new-message", message.clone());
    let mut chat = s.lock().chats[n].clone();
    chat["messages"] = json!([message]);
    ok(chat).into_response()
}

async fn chat_act(State(s): State<Server>, Path(guid): Path<String>, what: &str) -> Response {
    match s.act(format!("{what} {guid}")) {
        Ok(()) => ok(Value::Null).into_response(),
        Err(no) => *no,
    }
}

async fn rename(
    State(s): State<Server>,
    Path(guid): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let name = body["displayName"].as_str().unwrap_or("");
    if let Err(no) = s.act(format!("rename {guid} {name}")) {
        return *no;
    }
    for c in &mut s.lock().chats {
        if c["guid"] == guid.as_str() {
            c["displayName"] = json!(name);
        }
    }
    ok(Value::Null).into_response()
}

async fn participant(
    State(s): State<Server>,
    Path((guid, what)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let address = body["address"].as_str().unwrap_or("");
    if let Err(no) = s.act(format!("{what} {guid} {address}")) {
        return *no;
    }
    for c in &mut s.lock().chats {
        if c["guid"] == guid.as_str()
            && let Some(people) = c["participants"].as_array_mut()
        {
            people.retain(|p| p["address"] != address);
            if what == "add" {
                people.push(json!({"originalROWID": handle_id(address), "address": address}));
            }
        }
    }
    ok(Value::Null).into_response()
}

async fn deliver(s: &Server, sent: Sent, text: &str, attachments: Value) -> Response {
    let (sending, n) = {
        let mut data = s.lock();
        if sent.temp_guid.is_empty() || data.sent.iter().any(|o| o.temp_guid == sent.temp_guid) {
            return refuse("Message is already queued to be sent!");
        }
        data.sent.push(sent.clone());
        (data.sending, data.sent.len())
    };
    // Like Messages since macOS 26: whatever the service, one-to-one chats are "any". Writing to
    // an address without a chat creates it.
    let chat = match sent.chat.split_once(";-;") {
        Some((_, address)) => {
            let chat = format!("any;-;{address}");
            if !s.lock().chats.iter().any(|c| c["guid"] == chat.as_str()) {
                s.add_chat(&chat, "", &[address]);
            }
            chat
        }
        None => sent.chat.clone(),
    };
    // Messages takes a moment, which is when a second one could overtake.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let failed = |data: Value| {
        let error = json!({
            "type": "iMessage Error",
            "message": "Failed to send message! See attached message error code.",
        });
        let body = json!({"status": 500, "error": error, "data": data});
        (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response()
    };
    if sending == Sending::NoAnswer {
        return failed(Value::Null);
    }
    let error = if sending == Sending::Rejected { 22 } else { 0 };
    let mut extra = json!({"attachments": attachments, "error": error});
    if !sent.reply_to.is_empty() {
        extra["threadOriginatorGuid"] = json!(sent.reply_to);
    }
    let mut message = s.add_message(&chat, &format!("sent-{n}"), None, now(), text, extra);
    let mut event = message.clone();
    if chat != sent.chat {
        // The server looks for the message under the id it was given, and gives up in the end.
        s.emit("new-message", event);
        tokio::time::sleep(Duration::from_secs(120)).await;
        return failed(Value::Null);
    }
    event["tempGuid"] = json!(sent.temp_guid);
    if sending == Sending::Rejected {
        s.emit("message-send-error", event);
        return failed(message);
    }
    s.emit("new-message", event);
    // The answer itself doesn't say which chat it is about.
    message["chats"] = json!([]);
    ok(message).into_response()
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
