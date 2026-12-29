//! The part that keeps the local copy in step with the server and tells the UI what to show.
//!
//! One actor owns the database and all state and runs on its own thread, so nothing here can
//! stall the UI. Network requests run as separate tasks that report back with messages, so a
//! slow server can't stall the actor either.
//!
//! This client only reads. It never sends messages and never marks anything read on the server.

use std::{
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use base64::Engine as _;
use serde_json::Value;
use tokio::{
    sync::{Notify, Semaphore, mpsc},
    task::JoinHandle,
    time::{Instant, sleep},
};

use crate::{
    api::{Api, ApiAttachment, ApiChat, ApiContact, ApiError, ApiMessage},
    attachments::{self, Files},
    config::{self, Config, Paths},
    rows::{self, ChatRow, Contacts, Lookups, MessageRow},
    socket::Socket,
    store::{Contact, Store, address_key},
};

const PAGE: usize = 50;
const FIRST_SYNC: usize = 1000;
const CATCH_UP_PAGE: usize = 500;
/// Catch-ups start a little early because iMessage can deliver messages late.
const OVERLAP_MS: i64 = 60 * 60 * 1000;
const FULL_REFRESH_MS: i64 = 12 * 60 * 60 * 1000;

#[derive(Debug)]
pub enum Command {
    /// Connect with the saved server and password, or ask for them.
    Start,
    SignIn {
        server: String,
        password: String,
        remember: bool,
    },
    /// Skip the wait before the next connection attempt.
    Retry,
    OpenChat(String),
    LoadOlder,
    Filter(String),
    /// Download an attachment, and open it afterwards if asked.
    Fetch {
        guid: String,
        open: bool,
    },
    /// Whether the user can currently see the window.
    Active(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Starting,
    NeedsSignIn,
    Connecting,
    Syncing,
    Online,
    Offline,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub detail: String,
    pub server: String,
}

#[derive(Debug, Clone, Default)]
pub struct Conversation {
    pub guid: String,
    pub title: String,
    /// Newest first.
    pub rows: Vec<MessageRow>,
    pub loading: bool,
    pub has_older: bool,
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    Status(Status),
    Chats(Vec<ChatRow>),
    Conversation(Conversation),
    /// Show a downloaded file: open it, or for unknown types just its folder.
    OpenFile {
        path: PathBuf,
        reveal: bool,
    },
}

enum Msg {
    Command(Command),
    Password(Result<Option<String>>),
    Link(u64, Link),
    Sync(u64, Sync),
    Page {
        chat: String,
        older: bool,
        result: Result<Vec<ApiMessage>, ApiError>,
    },
    /// A single message fetched because its event arrived incomplete.
    Message(Box<ApiMessage>),
    NewChats(Vec<ApiChat>),
    File {
        guid: String,
        open: bool,
        result: Result<PathBuf, ApiError>,
    },
}

enum Link {
    Connecting,
    Connected,
    Event(String, Value),
    Lost(String),
    Refused(String),
}

enum Sync {
    Contacts(HashMap<String, Contact>),
    Chats(Vec<ApiChat>),
    Messages(Vec<ApiMessage>),
    Done { full: bool },
    Failed(String),
}

type Tx = mpsc::UnboundedSender<Msg>;

#[derive(Clone)]
pub struct Handle(Tx);

impl Handle {
    pub fn send(&self, command: Command) {
        // Only fails while the app is shutting down.
        _ = self.0.send(Msg::Command(command));
    }
}

/// Starts the engine. `ui` is called on the engine's thread.
pub fn spawn(paths: Paths, ui: impl Fn(UiEvent) + Send + 'static) -> Handle {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let handle = Handle(tx.clone());
    std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime without special needs");
            runtime.block_on(async move {
                let mut engine = match Engine::new(paths, tx, Box::new(ui)) {
                    Ok(engine) => engine,
                    Err((ui, e)) => {
                        let detail = format!("Can't open the local message database: {e}");
                        ui(UiEvent::Status(Status {
                            phase: Phase::Offline,
                            detail,
                            server: String::new(),
                        }));
                        return;
                    }
                };
                while let Some(msg) = rx.recv().await {
                    if let Err(e) = engine.handle(msg) {
                        engine.status(engine.phase, format!("Local database problem: {e}"));
                    }
                }
            });
        })
        .expect("spawning a thread");
    handle
}

type Ui = Box<dyn Fn(UiEvent) + Send>;

struct Engine {
    paths: Paths,
    tx: Tx,
    ui: Ui,
    store: Store,
    files: Files,
    contacts: Contacts,
    phase: Phase,
    server: String,

    api: Option<Api>,
    /// Bumped on every sign-in, so leftovers from an earlier connection are ignored.
    generation: u64,
    link: Option<JoinHandle<()>>,
    sync: Option<JoinHandle<()>>,
    retry: Arc<Notify>,
    /// Credentials to save once the server has accepted them.
    remember: bool,

    filter: String,
    active: bool,
    chat: Option<OpenChat>,
    downloads: Arc<Semaphore>,
    downloading: HashSet<String>,
    /// Attachments of the open chat, by id.
    attachments: HashMap<String, ApiAttachment>,
}

struct OpenChat {
    guid: String,
    limit: usize,
    loading: bool,
    exhausted: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Engine {
    fn new(paths: Paths, tx: Tx, ui: Ui) -> Result<Self, (Ui, anyhow::Error)> {
        let open = || -> Result<_> {
            let store = Store::open(&paths.database)?;
            let contacts = store.contacts()?;
            Ok((store, contacts, Files::open(&paths.cache)?))
        };
        let (store, contacts, files) = match open() {
            Ok(parts) => parts,
            Err(e) => return Err((ui, e)),
        };
        Ok(Self {
            paths,
            tx,
            ui,
            store,
            files,
            contacts,
            phase: Phase::Starting,
            server: String::new(),
            api: None,
            generation: 0,
            link: None,
            sync: None,
            retry: Arc::default(),
            remember: false,
            filter: String::new(),
            active: true,
            chat: None,
            downloads: Arc::new(Semaphore::new(4)),
            downloading: HashSet::new(),
            attachments: HashMap::new(),
        })
    }

    fn status(&mut self, phase: Phase, detail: impl Into<String>) {
        self.phase = phase;
        let status = Status {
            phase,
            detail: detail.into(),
            server: self.server.clone(),
        };
        (self.ui)(UiEvent::Status(status));
    }

    fn handle(&mut self, msg: Msg) -> Result<()> {
        match msg {
            Msg::Command(command) => self.command(command)?,
            Msg::Password(Ok(Some(password))) => self.connect(&password),
            Msg::Password(Ok(None)) => self.status(Phase::NeedsSignIn, ""),
            Msg::Password(Err(e)) => {
                self.status(
                    Phase::NeedsSignIn,
                    format!("Couldn't read the saved password: {e}"),
                );
            }
            Msg::Link(generation, link) if generation == self.generation => self.link(link)?,
            Msg::Sync(generation, sync) if generation == self.generation => self.synced(sync)?,
            Msg::Link(..) | Msg::Sync(..) => {}
            Msg::Page {
                chat,
                older,
                result,
            } => self.page(&chat, older, result)?,
            Msg::Message(message) => self.received(&[*message])?,
            Msg::NewChats(chats) => {
                self.store.upsert_chats(&chats, 0)?;
                self.show_chats()?;
            }
            Msg::File { guid, open, result } => {
                self.downloading.remove(&guid);
                self.files.finished(&guid, result);
                if open {
                    self.open_file(&guid);
                }
                if self.attachments.contains_key(&guid) {
                    self.show_conversation()?;
                }
            }
        }
        Ok(())
    }

    fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Start => {
                self.show_chats()?;
                self.server = Config::load(&self.paths).server;
                if self.server.is_empty() {
                    self.status(Phase::NeedsSignIn, "");
                    return Ok(());
                }
                self.status(Phase::Connecting, "");
                let (tx, server) = (self.tx.clone(), self.server.clone());
                tokio::spawn(async move {
                    _ = tx.send(Msg::Password(config::load_password(&server).await));
                });
            }
            Command::SignIn {
                server,
                password,
                remember,
            } => {
                self.server = config::normalize_server(&server);
                self.remember = remember;
                self.connect(&password);
            }
            Command::Retry => self.retry.notify_one(),
            Command::OpenChat(guid) => {
                self.chat = Some(OpenChat {
                    guid: guid.clone(),
                    limit: PAGE,
                    loading: false,
                    exhausted: false,
                });
                self.store.mark_read(&guid)?;
                self.fetch_page(None);
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::LoadOlder => {
                let Some(chat) = self.chat.as_mut().filter(|c| !c.loading) else {
                    return Ok(());
                };
                let stored = self.store.messages(&chat.guid, chat.limit + PAGE)?.len();
                if stored > chat.limit {
                    chat.limit += PAGE;
                }
                if stored < chat.limit && !chat.exhausted {
                    // One past the oldest, because several messages can share a timestamp.
                    let before = self.store.oldest(&chat.guid)?.map(|d| d + 1);
                    chat.limit += PAGE;
                    self.fetch_page(before);
                }
                self.show_conversation()?;
            }
            Command::Filter(filter) => {
                self.filter = filter.trim().to_lowercase();
                self.show_chats()?;
            }
            Command::Fetch { guid, open } => self.fetch_file(guid, open),
            Command::Active(active) => {
                self.active = active;
                if active && let Some(chat) = &self.chat {
                    self.store.mark_read(&chat.guid)?;
                    self.show_chats()?;
                }
            }
        }
        Ok(())
    }

    fn connect(&mut self, password: &str) {
        self.generation += 1;
        for task in [self.link.take(), self.sync.take()].into_iter().flatten() {
            task.abort();
        }
        match Api::new(&self.server, password) {
            Ok(api) => {
                self.api = Some(api.clone());
                self.status(Phase::Connecting, "");
                let (tx, generation) = (self.tx.clone(), self.generation);
                let send = move |link| _ = tx.send(Msg::Link(generation, link));
                self.link = Some(tokio::spawn(stay_connected(api, self.retry.clone(), send)));
            }
            Err(e) => self.status(Phase::NeedsSignIn, e.to_string()),
        }
    }

    fn link(&mut self, link: Link) -> Result<()> {
        match link {
            Link::Connecting => {
                if self.phase != Phase::Offline {
                    self.status(Phase::Connecting, "");
                }
            }
            Link::Connected => self.connected()?,
            Link::Event(name, data) => self.event(&name, data)?,
            Link::Lost(why) => {
                if let Some(sync) = self.sync.take() {
                    sync.abort();
                }
                self.status(Phase::Offline, why);
            }
            Link::Refused(why) => {
                self.api = None;
                self.status(Phase::NeedsSignIn, why);
            }
        }
        Ok(())
    }

    fn connected(&mut self) -> Result<()> {
        let Some(api) = self.api.clone() else {
            return Ok(());
        };
        if self.store.meta("server")?.is_some_and(|s| s != self.server) {
            self.store.clear()?;
            self.contacts.clear();
            self.chat = None;
            (self.ui)(UiEvent::Conversation(Conversation::default()));
        }
        self.store.set_meta("server", &self.server)?;
        if std::mem::take(&mut self.remember) {
            Config {
                server: self.server.clone(),
            }
            .save(&self.paths)?;
            let (server, password) = (self.server.clone(), api.password().to_owned());
            tokio::spawn(async move {
                if let Err(e) = config::save_password(&server, &password).await {
                    eprintln!("Couldn't save the password in the keyring: {e}");
                }
            });
        }

        let number =
            |key| -> Result<Option<i64>> { Ok(self.store.meta(key)?.and_then(|v| v.parse().ok())) };
        let cursor = number("cursor")?;
        let full = number("full_refresh")?.is_none_or(|t| now_ms() - t > FULL_REFRESH_MS);
        self.status(Phase::Syncing, "");
        let (tx, generation) = (self.tx.clone(), self.generation);
        let send = move |sync| _ = tx.send(Msg::Sync(generation, sync));
        let avatars = self.paths.cache.join("avatars");
        self.sync = Some(tokio::spawn(async move {
            // Retried until it works or the connection drops, which aborts this task.
            while let Err(e) = catch_up(&api, cursor, full, &avatars, &send).await {
                send(Sync::Failed(e.to_string()));
                sleep(Duration::from_secs(10)).await;
            }
            send(Sync::Done { full });
        }));
        // The open chat may have changed in ways a catch-up doesn't cover, like edits.
        self.fetch_page(None);
        Ok(())
    }

    fn synced(&mut self, sync: Sync) -> Result<()> {
        match sync {
            Sync::Contacts(contacts) => {
                self.store.replace_contacts(&contacts)?;
                self.contacts = contacts;
                self.show_chats()?;
                self.show_conversation()?;
            }
            Sync::Chats(chats) => {
                // Everything counts as read the first time this app sees it.
                let first_time = self.store.meta("cursor")?.is_none();
                self.store
                    .upsert_chats(&chats, if first_time { now_ms() } else { 0 })?;
                for chat in &chats {
                    if let Some(last) = &chat.last_message {
                        self.store
                            .upsert_messages(std::slice::from_ref(last), Some(&chat.guid))?;
                    }
                }
                self.show_chats()?;
            }
            Sync::Messages(messages) => {
                self.received(&messages)?;
                self.advance_cursor(&messages)?;
            }
            Sync::Done { full } => {
                if full {
                    self.store.set_meta("full_refresh", &now_ms().to_string())?;
                }
                self.status(Phase::Online, "");
            }
            Sync::Failed(why) => self.status(Phase::Syncing, why),
        }
        Ok(())
    }

    /// Everything up to the cursor is stored. Only call this with messages that directly
    /// continue what came before.
    fn advance_cursor(&self, messages: &[ApiMessage]) -> Result<()> {
        let newest = messages
            .iter()
            .filter_map(|m| m.date_created)
            .max()
            .unwrap_or(0);
        let cursor = self
            .store
            .meta("cursor")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if newest > cursor {
            self.store.set_meta("cursor", &newest.to_string())?;
        }
        Ok(())
    }

    fn event(&mut self, name: &str, data: Value) -> Result<()> {
        match name {
            "new-message" | "updated-message" | "message-send-error" => {
                let Ok(message) = serde_json::from_value::<ApiMessage>(data) else {
                    return Ok(());
                };
                let placed = message.chats.as_ref().is_some_and(|c| !c.is_empty())
                    || self.store.message(&message.guid)?.is_some();
                if placed {
                    self.received(std::slice::from_ref(&message))?;
                    // While a catch-up runs there may still be a gap before this message.
                    if self.phase == Phase::Online {
                        self.advance_cursor(&[message])?;
                    }
                } else if let Some(api) = self.api.clone() {
                    // Messages sometimes links a new message to its chat a moment later.
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        for wait in [1, 3, 10] {
                            sleep(Duration::from_secs(wait)).await;
                            if let Ok(m) = api.message(&message.guid).await
                                && m.chats.as_ref().is_some_and(|c| !c.is_empty())
                            {
                                _ = tx.send(Msg::Message(Box::new(m)));
                                return;
                            }
                        }
                    });
                }
            }
            "chat-read-status-changed" => {
                if data["read"].as_bool() == Some(true)
                    && let Some(guid) = data["chatGuid"].as_str()
                {
                    self.store.mark_read(guid)?;
                    self.show_chats()?;
                }
            }
            "group-name-change"
            | "participant-added"
            | "participant-removed"
            | "participant-left" => {
                self.received(
                    &serde_json::from_value::<ApiMessage>(data)
                        .into_iter()
                        .collect::<Vec<_>>(),
                )?;
                self.refresh_chats();
            }
            _ => {}
        }
        Ok(())
    }

    fn received(&mut self, messages: &[ApiMessage]) -> Result<()> {
        let touched = self.store.upsert_messages(messages, None)?;
        let mut unknown = false;
        for guid in &touched {
            unknown |= !self.store.has_chat(guid)?;
        }
        if unknown {
            self.refresh_chats();
        }
        if let Some(chat) = self.chat.as_ref().filter(|c| touched.contains(&c.guid)) {
            if self.active {
                self.store.mark_read(&chat.guid)?;
            }
            self.show_conversation()?;
        }
        self.show_chats()
    }

    fn refresh_chats(&self) {
        let Some(api) = self.api.clone() else { return };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Ok(chats) = api.chats(0, PAGE).await {
                _ = tx.send(Msg::NewChats(chats));
            }
        });
    }

    fn fetch_page(&mut self, before: Option<i64>) {
        let (Some(api), Some(chat)) = (self.api.clone(), self.chat.as_mut()) else {
            return;
        };
        if matches!(self.phase, Phase::Offline | Phase::Connecting) {
            return;
        }
        chat.loading = true;
        let (tx, chat) = (self.tx.clone(), chat.guid.clone());
        tokio::spawn(async move {
            let result = api.latest(Some(&chat), before, PAGE).await;
            _ = tx.send(Msg::Page {
                chat,
                older: before.is_some(),
                result,
            });
        });
    }

    fn page(
        &mut self,
        guid: &str,
        older: bool,
        result: Result<Vec<ApiMessage>, ApiError>,
    ) -> Result<()> {
        if let Ok(messages) = &result {
            self.store.upsert_messages(messages, Some(guid))?;
        }
        if let Some(chat) = self.chat.as_mut().filter(|c| c.guid == guid) {
            chat.loading = false;
            // A short page means there is nothing before it.
            chat.exhausted |= result.is_ok_and(|m| m.len() < PAGE);
            if self.active && !older {
                self.store.mark_read(guid)?;
            }
            self.show_conversation()?;
        }
        Ok(())
    }

    fn fetch_file(&mut self, guid: String, open: bool) {
        if self.files.path(&guid).is_some() {
            if open {
                self.open_file(&guid);
            }
            return;
        }
        let (Some(api), Some(attachment)) =
            (self.api.clone(), self.attachments.get(&guid).cloned())
        else {
            return;
        };
        if !self.downloading.insert(guid.clone()) {
            return;
        }
        let (tx, dir, limit) = (
            self.tx.clone(),
            self.files.dir().to_owned(),
            self.downloads.clone(),
        );
        tokio::spawn(async move {
            let _permit = limit.acquire().await;
            let result = attachments::download(api, dir, attachment).await;
            _ = tx.send(Msg::File { guid, open, result });
        });
    }

    fn open_file(&self, guid: &str) {
        if let Some(path) = self.files.path(guid) {
            let reveal = path.extension().is_none_or(|e| e == "bin" || e == "zip");
            (self.ui)(UiEvent::OpenFile {
                path: path.to_owned(),
                reveal,
            });
        }
    }

    fn show_chats(&self) -> Result<()> {
        let chats = self.store.chats()?;
        let rows = chats
            .iter()
            .map(|c| (c, rows::chat_row(c, &self.contacts)))
            .filter(|(c, row)| {
                self.filter.is_empty()
                    || row.title.to_lowercase().contains(&self.filter)
                    || c.participants
                        .iter()
                        .any(|p| p.to_lowercase().contains(&self.filter))
            })
            .map(|(_, row)| row)
            .collect();
        (self.ui)(UiEvent::Chats(rows));
        Ok(())
    }

    fn show_conversation(&mut self) -> Result<()> {
        let Some(chat) = &self.chat else {
            return Ok(());
        };
        let messages = self.store.messages(&chat.guid, chat.limit)?;
        self.attachments = messages
            .iter()
            .flat_map(|m| &m.attachments)
            .map(|a| (a.guid.clone(), a.clone()))
            .collect();
        let info = self
            .store
            .chats()?
            .into_iter()
            .find(|c| c.guid == chat.guid)
            .unwrap_or_default();
        let rows = rows::message_rows(
            &messages,
            &Lookups {
                contacts: &self.contacts,
                is_group: info.is_group,
                handle: &|rowid| self.store.handle_address(rowid).ok().flatten(),
                message: &|guid| self.store.message(guid).ok().flatten(),
                attachment: &|a| self.files.view(a),
            },
        );
        (self.ui)(UiEvent::Conversation(Conversation {
            guid: chat.guid.clone(),
            title: rows::chat_title(&info, &self.contacts),
            rows,
            loading: chat.loading,
            has_older: messages.len() >= chat.limit || !chat.exhausted,
        }));
        Ok(())
    }
}

/// Keeps a live connection open until aborted, or until the server refuses the password.
async fn stay_connected(api: Api, retry: Arc<Notify>, send: impl Fn(Link)) {
    let mut delay = 1;
    loop {
        send(Link::Connecting);
        let started = Instant::now();
        // Plain HTTP first: it tells a wrong password apart from an unreachable server.
        let why = match api.server_info().await {
            Err(e @ (ApiError::Unauthorized | ApiError::Blocked)) => {
                return send(Link::Refused(e.to_string()));
            }
            Err(e) => e.to_string(),
            Ok(_) => match Socket::connect(&api).await {
                Ok(socket) => {
                    send(Link::Connected);
                    listen(socket, &send).await
                }
                Err(e) => e,
            },
        };
        send(Link::Lost(why));
        if started.elapsed() > Duration::from_secs(60) {
            delay = 1;
        }
        tokio::select! {
            () = sleep(Duration::from_secs(delay)) => {}
            () = retry.notified() => {}
        }
        delay = (delay * 2).min(30);
    }
}

async fn listen(mut socket: Socket, send: &impl Fn(Link)) -> String {
    const TICK: Duration = Duration::from_secs(5);
    let mut wall = SystemTime::now();
    let mut tick = tokio::time::interval(TICK);
    let (tx, mut rx) = mpsc::unbounded_channel();
    // Reading happens in its own task so a tick never cancels it halfway through a packet.
    let reader = tokio::spawn(async move {
        loop {
            let event = socket.event().await;
            let stop = event.is_err();
            if tx.send(event).is_err() || stop {
                return;
            }
        }
    });
    let why = loop {
        tokio::select! {
            event = rx.recv() => match event {
                Some(Ok((name, data))) => send(Link::Event(name, data)),
                Some(Err(why)) => break why,
                None => break "The live connection dropped.".into(),
            },
            _ = tick.tick() => {
                // Timers stop while the computer sleeps but the clock doesn't. After a sleep
                // the connection is probably dead, and waiting to find out wastes a minute.
                let slept = wall.elapsed().unwrap_or_default() > TICK * 4;
                wall = SystemTime::now();
                if slept {
                    break "Reconnecting after sleep.".into();
                }
            }
        }
    };
    reader.abort();
    why
}

async fn catch_up(
    api: &Api,
    cursor: Option<i64>,
    full: bool,
    avatars: &Path,
    send: &impl Fn(Sync),
) -> Result<(), ApiError> {
    if full {
        send(Sync::Contacts(contacts(api.contacts().await?, avatars)));
    }
    const CHATS: usize = 200;
    for page in 0.. {
        let chats = api.chats(page * CHATS, CHATS).await?;
        let last = chats.len() < CHATS || !full;
        send(Sync::Chats(chats));
        if last {
            break;
        }
    }
    let Some(cursor) = cursor else {
        send(Sync::Messages(api.latest(None, None, FIRST_SYNC).await?));
        return Ok(());
    };
    for page in 0.. {
        let messages = api
            .since(cursor - OVERLAP_MS, page * CATCH_UP_PAGE, CATCH_UP_PAGE)
            .await?;
        let last = messages.len() < CATCH_UP_PAGE;
        send(Sync::Messages(messages));
        if last {
            break;
        }
    }
    Ok(())
}

/// Contacts by address, with their pictures written to disk.
fn contacts(contacts: Vec<ApiContact>, avatars: &Path) -> HashMap<String, Contact> {
    _ = fs::create_dir_all(avatars);
    let mut out = HashMap::new();
    for c in contacts {
        let name = c
            .display_name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                [c.first_name, c.last_name]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        let avatar = c.avatar.filter(|a| !a.is_empty()).and_then(|data| {
            let data = data
                .rsplit_once("base64,")
                .map_or(data.as_str(), |(_, d)| d);
            let image = base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .ok()?;
            // Named by content, so a changed picture isn't hidden by the UI's image cache.
            let mut hasher = DefaultHasher::new();
            image.hash(&mut hasher);
            let path = avatars.join(format!("{:016x}", hasher.finish()));
            if !path.exists() {
                fs::write(&path, image).ok()?;
            }
            Some(path.to_string_lossy().into_owned())
        });
        let contact = Contact {
            name: name.trim().to_owned(),
            avatar: avatar.unwrap_or_default(),
        };
        for a in c.phone_numbers.iter().chain(&c.emails) {
            out.insert(address_key(&a.address), contact.clone());
        }
    }
    out
}
