//! The slice of the BlueBubbles 1.x HTTP API this client uses.

use std::{collections::BTreeSet, fmt, path::Path, time::Duration};

use reqwest::{
    StatusCode,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

#[derive(Debug)]
pub enum ApiError {
    /// The server refused the password. Never retried: the server blocks repeat offenders.
    Unauthorized,
    /// Too many wrong passwords from this address already.
    Blocked,
    Other(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("The server didn't accept the password."),
            Self::Blocked => {
                f.write_str("The server is blocking this computer after too many wrong passwords.")
            }
            Self::Other(e) => f.write_str(e),
        }
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        // The password travels in the query string, so the URL must never reach a message or log.
        let e = e.without_url();
        Self::Other(if e.is_timeout() {
            "The server took too long to answer.".into()
        } else if e.is_connect() {
            "Can't reach the server.".into()
        } else {
            e.to_string()
        })
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiHandle {
    #[serde(rename = "originalROWID")]
    pub rowid: i64,
    pub address: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiChat {
    pub guid: String,
    pub style: i64,
    pub chat_identifier: Option<String>,
    pub display_name: Option<String>,
    pub is_archived: bool,
    /// Not a known sender. The server doesn't say here whether it is spam.
    pub is_filtered: bool,
    pub participants: Vec<ApiHandle>,
    pub last_message: Option<ApiMessage>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiAttachment {
    pub guid: String,
    pub mime_type: Option<String>,
    pub transfer_name: Option<String>,
    pub total_bytes: i64,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub hide_attachment: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiMessage {
    #[serde(rename = "originalROWID")]
    pub rowid: i64,
    pub guid: String,
    pub text: Option<String>,
    pub subject: Option<String>,
    pub handle: Option<ApiHandle>,
    /// Which handle sent it. Present even where the server leaves `handle` itself out.
    pub handle_id: i64,
    pub other_handle: i64,
    pub attachments: Option<Vec<ApiAttachment>>,
    pub error: i64,
    pub date_created: Option<i64>,
    pub date_read: Option<i64>,
    pub date_delivered: Option<i64>,
    pub date_edited: Option<i64>,
    pub date_retracted: Option<i64>,
    pub is_from_me: bool,
    pub item_type: i64,
    pub group_action_type: i64,
    pub group_title: Option<String>,
    pub balloon_bundle_id: Option<String>,
    pub associated_message_guid: Option<String>,
    pub associated_message_type: Option<String>,
    pub thread_originator_guid: Option<String>,
    pub chats: Option<Vec<ApiChat>>,
    /// Our own id for a message sent from here, on the event that confirms it.
    pub temp_guid: Option<String>,
}

impl ApiMessage {
    /// The chat it belongs to, if the server said.
    pub fn chat(&self) -> Option<&str> {
        self.chats.as_ref()?.first().map(|c| c.guid.as_str())
    }
}

/// Why a message wasn't confirmed as sent.
#[derive(Debug)]
pub enum SendError {
    /// It never got as far as Messages.
    NotSent(String),
    /// Messages has it, and says it failed.
    Rejected(Box<ApiMessage>),
    /// It may have been sent anyway.
    Unknown(String),
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiAddress {
    pub address: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiContact {
    pub display_name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub phone_numbers: Vec<ApiAddress>,
    pub emails: Vec<ApiAddress>,
    pub avatar: Option<String>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    /// Without a limit on silence: the server only answers once Messages has sent the message.
    sender: reqwest::Client,
    base: String,
    password: String,
}

/// A little longer than the server itself waits for Messages, so that it gets to answer.
const TEXT_TIMEOUT: Duration = Duration::from_secs(150);
const FILE_TIMEOUT: Duration = Duration::from_secs(25 * 60);

const MESSAGE_WITH: [&str; 4] = ["chats", "attachment", "attachment.metadata", "handle"];

impl Api {
    pub fn new(base: &str, password: &str) -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(45))
                .build()?,
            sender: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .tcp_keepalive(Duration::from_secs(30))
                .build()?,
            base: base.trim_end_matches('/').to_owned(),
            password: password.to_owned(),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    fn check(response: reqwest::Response) -> Result<reqwest::Response> {
        match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ApiError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(ApiError::Blocked),
            s if s.is_success() => Ok(response),
            s => Err(ApiError::Other(format!(
                "The server answered with error {s}."
            ))),
        }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        let request = self
            .http
            .get(format!("{}/api/v1/{path}", self.base))
            .query(&[("password", self.password.as_str())])
            .query(query);
        let envelope: Envelope<T> = Self::check(request.send().await?)?.json().await?;
        Ok(envelope.data)
    }

    /// The API uses POST for these because the filters go in a body. They only read.
    async fn query<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        let request = self
            .http
            .post(format!("{}/api/v1/{path}", self.base))
            .query(&[("password", self.password.as_str())])
            .json(body);
        let envelope: Envelope<T> = Self::check(request.send().await?)?.json().await?;
        Ok(envelope.data)
    }

    pub async fn server_info(&self) -> Result<Value> {
        self.get("server/info", &[]).await
    }

    pub async fn contacts(&self) -> Result<Vec<ApiContact>> {
        self.get("contact", &[("extraProperties", "avatar")]).await
    }

    pub async fn chats(&self, offset: usize, limit: usize) -> Result<Vec<ApiChat>> {
        let body = json!({
            "offset": offset, "limit": limit,
            "with": ["participants", "lastmessage"], "sort": "lastmessage",
        });
        self.query("chat/query", &body).await
    }

    /// Newest messages first, optionally for one chat, optionally strictly before a time.
    pub async fn latest(
        &self,
        chat: Option<&str>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<ApiMessage>> {
        let mut body = json!({"limit": limit, "sort": "DESC", "with": MESSAGE_WITH});
        if let Some(chat) = chat {
            body["chatGuid"] = json!(chat);
        }
        if let Some(before) = before {
            body["before"] = json!(before);
        }
        self.query("message/query", &body).await
    }

    /// Everything from `after` (inclusive) onwards, oldest first.
    pub async fn since(&self, after: i64, offset: usize, limit: usize) -> Result<Vec<ApiMessage>> {
        let body = json!({
            "after": after, "offset": offset, "limit": limit,
            "sort": "ASC", "with": MESSAGE_WITH,
        });
        self.query("message/query", &body).await
    }

    /// Chats that Messages files under spam. Only messages can be searched for this, so chats
    /// without any aren't found.
    pub async fn spam_chats(&self) -> Result<BTreeSet<String>> {
        let messages = self.matching("chat.is_filtered = 2").await?;
        Ok(messages
            .iter()
            .filter_map(|m| m.chat().map(str::to_owned))
            .collect())
    }

    /// The newest messages the Mac considers unread, at most [`Self::MATCHES`].
    pub async fn unread(&self) -> Result<Vec<ApiMessage>> {
        self.matching("message.is_read = 0 AND message.is_from_me = 0 AND message.item_type = 0")
            .await
    }

    pub const MATCHES: usize = 1000;

    async fn matching(&self, condition: &str) -> Result<Vec<ApiMessage>> {
        let body = json!({
            "limit": Self::MATCHES, "sort": "DESC", "with": ["chats"],
            "where": [{"statement": condition, "args": {}}],
        });
        self.query("message/query", &body).await
    }

    /// Sends through Messages on the Mac and waits until it says how that went. Never call this
    /// again on its own after [`SendError::Unknown`]: that could deliver a message twice.
    pub async fn send_text(
        &self,
        chat: &str,
        temp_guid: &str,
        text: &str,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let request = self.send_request("text", TEXT_TIMEOUT).json(&json!({
            "chatGuid": chat, "tempGuid": temp_guid, "message": text, "method": "apple-script",
        }));
        Self::confirm(request).await
    }

    pub async fn send_file(
        &self,
        chat: &str,
        temp_guid: &str,
        path: &Path,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let unreadable =
            |e: std::io::Error| SendError::NotSent(format!("The file can't be read: {e}"));
        let name = file_name(path);
        let part = Part::file(path)
            .await
            .map_err(unreadable)?
            .file_name(name.clone());
        let form = Form::new()
            .text("chatGuid", chat.to_owned())
            .text("tempGuid", temp_guid.to_owned())
            .text("name", name)
            .text("method", "apple-script")
            .part("attachment", part);
        Self::confirm(
            self.send_request("attachment", FILE_TIMEOUT)
                .multipart(form),
        )
        .await
    }

    fn send_request(&self, what: &str, timeout: Duration) -> reqwest::RequestBuilder {
        self.sender
            .post(format!("{}/api/v1/message/{what}", self.base))
            .query(&[("password", self.password.as_str())])
            .timeout(timeout)
    }

    async fn confirm(
        request: reqwest::RequestBuilder,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let response = request.send().await.map_err(|e| {
            let never_left = e.is_connect() || e.is_builder();
            let why = ApiError::from(e).to_string();
            if never_left {
                SendError::NotSent(why)
            } else {
                SendError::Unknown(why)
            }
        })?;
        let status = response.status();
        let mut body: Value = response.json().await.unwrap_or_default();
        let message = serde_json::from_value::<ApiMessage>(body["data"].take())
            .ok()
            .filter(|m| !m.guid.is_empty())
            .map(Box::new);
        let reason = || {
            let e = &body["error"]["message"];
            e.as_str().map_or_else(
                || format!("The server answered with error {status}."),
                str::to_owned,
            )
        };
        match message {
            Some(m) if status.is_success() => Ok(m),
            Some(m) => Err(SendError::Rejected(m)),
            None if status.is_client_error() => Err(SendError::NotSent(reason())),
            None => Err(SendError::Unknown(reason())),
        }
    }

    pub async fn message(&self, guid: &str) -> Result<ApiMessage> {
        let with = MESSAGE_WITH.join(",");
        self.get(&format!("message/{}", encode(guid)), &[("with", &with)])
            .await
    }

    /// Streams an attachment to `to`. The server converts HEIC to JPEG on the way.
    pub async fn download(&self, guid: &str, to: &Path, max_bytes: u64) -> Result<()> {
        let request = self
            .http
            .get(format!(
                "{}/api/v1/attachment/{}/download",
                self.base,
                encode(guid)
            ))
            .query(&[("password", self.password.as_str()), ("force", "false")]);
        let response = request.send().await?;
        if response.status() == StatusCode::INTERNAL_SERVER_ERROR {
            // The one failure worth explaining. It is common, and nothing is broken.
            let body: Value = response.json().await.unwrap_or_default();
            let reason = body["error"]["message"].as_str().unwrap_or("");
            return Err(ApiError::Other(
                if reason.contains("does not exist in disk") {
                    "Not on your Mac. It may only be in iCloud.".into()
                } else {
                    format!("The server couldn't send this file. {reason}")
                },
            ));
        }
        let mut response = Self::check(response)?;
        let io = |e: std::io::Error| ApiError::Other(e.to_string());
        let mut file = tokio::fs::File::create(to).await.map_err(io)?;
        let mut written = 0;
        while let Some(chunk) = response.chunk().await? {
            written += chunk.len() as u64;
            if written > max_bytes {
                return Err(ApiError::Other("The file is too large.".into()));
            }
            file.write_all(&chunk).await.map_err(io)?;
        }
        file.flush().await.map_err(io)
    }
}

/// The name a file is sent under.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned())
}

/// Percent-encodes one path segment.
pub fn encode(segment: &str) -> String {
    use fmt::Write;
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => _ = write!(out, "%{b:02X}"),
        }
    }
    out
}
