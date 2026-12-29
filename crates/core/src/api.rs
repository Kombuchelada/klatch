//! The slice of the BlueBubbles 1.x HTTP API this client uses.

use std::{collections::BTreeSet, fmt, path::Path, time::Duration};

use reqwest::{
    Method, StatusCode,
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
    /// Only on a chat that was just created.
    pub messages: Option<Vec<ApiMessage>>,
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

/// What only a server with the Private API can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// `reaction` is love, like, dislike, laugh, emphasize or question, with a `-` to take it back.
    React {
        chat: String,
        message: String,
        reaction: String,
    },
    Edit {
        message: String,
        text: String,
    },
    Unsend {
        message: String,
    },
    Read {
        chat: String,
    },
    Typing {
        chat: String,
        on: bool,
    },
    Rename {
        chat: String,
        name: String,
    },
    Person {
        chat: String,
        address: String,
        add: bool,
    },
    Leave {
        chat: String,
    },
}

impl Act {
    fn request(&self) -> (Method, String, Value) {
        let message = |guid: &str, what: &str| format!("message/{}/{what}", encode(guid));
        let chat = |guid: &str, what: &str| format!("chat/{}/{what}", encode(guid));
        let none = || json!({});
        match self {
            Self::React {
                chat,
                message,
                reaction,
            } => (
                Method::POST,
                "message/react".into(),
                json!({"chatGuid": chat, "selectedMessageGuid": message, "reaction": reaction}),
            ),
            Self::Edit { message: m, text } => (
                Method::POST,
                message(m, "edit"),
                // Devices that can't show edits get this as a new message, as from an iPhone.
                json!({
                    "editedMessage": text,
                    "backwardsCompatibilityMessage": format!("Edited to “{text}”"),
                }),
            ),
            Self::Unsend { message: m } => (Method::POST, message(m, "unsend"), none()),
            Self::Read { chat: c } => (Method::POST, chat(c, "read"), none()),
            Self::Typing { chat: c, on } => (
                if *on { Method::POST } else { Method::DELETE },
                chat(c, "typing"),
                none(),
            ),
            Self::Rename { chat: c, name } => (
                Method::PUT,
                format!("chat/{}", encode(c)),
                json!({"displayName": name}),
            ),
            Self::Person {
                chat: c,
                address,
                add,
            } => (
                Method::POST,
                chat(
                    c,
                    if *add {
                        "participant/add"
                    } else {
                        "participant/remove"
                    },
                ),
                json!({"address": address}),
            ),
            Self::Leave { chat: c } => (Method::POST, chat(c, "leave"), none()),
        }
    }
}

/// Which [`Act`]s the server can carry out right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrivateApi {
    pub there: bool,
    pub edits: bool,
}

impl PrivateApi {
    pub fn of(server_info: &Value) -> Self {
        let there = ["private_api", "helper_connected"]
            .iter()
            .all(|key| server_info[key].as_bool() == Some(true));
        let version = |key: &str| -> Vec<u32> {
            let text = server_info[key].as_str().unwrap_or("");
            text.split('.').map_while(|n| n.parse().ok()).collect()
        };
        // Editing takes Messages down there, and the server says it worked:
        // https://github.com/BlueBubblesApp/bluebubbles-server/issues/898
        let crashes =
            version("os_version") >= vec![26] && version("server_version") <= vec![1, 9, 12];
        Self {
            there,
            edits: there && !crashes,
        }
    }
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
        reply_to: &str,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let mut body = json!({
            "chatGuid": chat, "tempGuid": temp_guid, "message": text, "method": "apple-script",
        });
        if !reply_to.is_empty() {
            body["method"] = json!("private-api");
            body["selectedMessageGuid"] = json!(reply_to);
        }
        Self::confirm(self.send_request("message/text", TEXT_TIMEOUT).json(&body)).await
    }

    /// Starts a group with its first message. Only with the Private API, and like all sending
    /// never to be repeated after [`SendError::Unknown`].
    pub async fn create_group(
        &self,
        addresses: &[String],
        temp_guid: &str,
        text: &str,
    ) -> std::result::Result<Box<ApiChat>, SendError> {
        let request = self.send_request("chat/new", TEXT_TIMEOUT).json(&json!({
            "addresses": addresses, "tempGuid": temp_guid, "message": text,
            "method": "private-api", "service": "iMessage",
        }));
        let (status, mut body) = Self::answer(request).await?;
        serde_json::from_value::<ApiChat>(body["data"].take())
            .ok()
            .filter(|c| status.is_success() && !c.guid.is_empty())
            .map(Box::new)
            .ok_or_else(|| Self::unsent(status, &body))
    }

    /// What this answers with depends on the act: the message or chat as it is now, or nothing.
    pub async fn act(&self, act: &Act) -> Result<Value> {
        let (method, path, body) = act.request();
        let request = self
            .sender
            .request(method, format!("{}/api/v1/{path}", self.base))
            .query(&[("password", self.password.as_str())])
            .timeout(TEXT_TIMEOUT)
            .json(&body);
        let response = request.send().await?;
        let status = response.status();
        if status == StatusCode::INTERNAL_SERVER_ERROR || status == StatusCode::BAD_REQUEST {
            let body: Value = response.json().await.unwrap_or_default();
            return Err(ApiError::Other(reason(status, &body)));
        }
        let mut body: Value = Self::check(response)?.json().await?;
        Ok(body["data"].take())
    }

    pub async fn send_file(
        &self,
        chat: &str,
        temp_guid: &str,
        path: &Path,
        reply_to: &str,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let unreadable =
            |e: std::io::Error| SendError::NotSent(format!("The file can't be read: {e}"));
        let name = file_name(path);
        let part = Part::file(path)
            .await
            .map_err(unreadable)?
            .file_name(name.clone());
        let mut form = Form::new()
            .text("chatGuid", chat.to_owned())
            .text("tempGuid", temp_guid.to_owned())
            .text("name", name)
            .part("attachment", part);
        form = if reply_to.is_empty() {
            form.text("method", "apple-script")
        } else {
            form.text("method", "private-api")
                .text("selectedMessageGuid", reply_to.to_owned())
        };
        Self::confirm(
            self.send_request("message/attachment", FILE_TIMEOUT)
                .multipart(form),
        )
        .await
    }

    fn send_request(&self, what: &str, timeout: Duration) -> reqwest::RequestBuilder {
        self.sender
            .post(format!("{}/api/v1/{what}", self.base))
            .query(&[("password", self.password.as_str())])
            .timeout(timeout)
    }

    async fn answer(
        request: reqwest::RequestBuilder,
    ) -> std::result::Result<(StatusCode, Value), SendError> {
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
        Ok((status, response.json().await.unwrap_or_default()))
    }

    fn unsent(status: StatusCode, body: &Value) -> SendError {
        if status.is_client_error() {
            SendError::NotSent(reason(status, body))
        } else {
            SendError::Unknown(reason(status, body))
        }
    }

    async fn confirm(
        request: reqwest::RequestBuilder,
    ) -> std::result::Result<Box<ApiMessage>, SendError> {
        let (status, mut body) = Self::answer(request).await?;
        let message = serde_json::from_value::<ApiMessage>(body["data"].take())
            .ok()
            .filter(|m| !m.guid.is_empty())
            .map(Box::new);
        match message {
            Some(m) if status.is_success() => Ok(m),
            Some(m) => Err(SendError::Rejected(m)),
            None => Err(Self::unsent(status, &body)),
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

/// The server's own explanation of what went wrong, if it gave one.
fn reason(status: StatusCode, body: &Value) -> String {
    body["error"]["message"].as_str().map_or_else(
        || format!("The server answered with error {status}."),
        str::to_owned,
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_is_not_offered_where_it_crashes_messages() {
        for (macos, server, edits) in [
            ("27.3.1", "1.9.12", false),
            ("26.0", "1.9.9", false),
            ("15.6.1", "1.9.12", true),
            ("27.3.1", "1.9.13", true),
            ("27.3.1", "2.0.0", true),
        ] {
            let mut info = json!({
                "os_version": macos, "server_version": server, "private_api": true,
                "helper_connected": true,
            });
            let there = PrivateApi::of(&info);
            assert_eq!(
                (there.there, there.edits),
                (true, edits),
                "{macos} {server}"
            );
            info["helper_connected"] = json!(false);
            assert_eq!(PrivateApi::of(&info), PrivateApi::default());
        }
    }
}
