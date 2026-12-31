//! The part that keeps the local copy in step with the server and tells the UI what to show.
//!
//! One actor owns the database and all state and runs on its own thread, so nothing here can
//! stall the UI. Network requests run as separate tasks that report back with messages, so a
//! slow server can't stall the actor either.
//!
//! The only thing this client ever changes on the server is sending what the user wrote, and it
//! never sends anything twice without being told to. With the Private API it can do more, see
//! [`Act`], and what is read here is then read on the Mac as well.

use std::{
    collections::{BTreeSet, HashMap, HashSet, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use base64::Engine as _;
use serde_json::Value;
use tokio::{
    sync::{Mutex, Notify, Semaphore, mpsc},
    task::JoinHandle,
    time::{Instant, sleep},
};

use crate::{
    api::{
        Act, Api, ApiAttachment, ApiChat, ApiContact, ApiError, ApiMessage, PrivateApi, SendError,
        file_name,
    },
    attachments::{self, Files},
    codes,
    config::{self, Config, Paths},
    login,
    rows::{self, ChatRow, Contacts, Lookups, MessageRow, Notification},
    socket::Socket,
    store::{
        Category, Contact, Outgoing, Sending, Store, StoredChat, StoredMessage, address_key,
        full_address,
    },
};

const PAGE: usize = 50;
const FIRST_SYNC: usize = 1000;
const CATCH_UP_PAGE: usize = 500;
const HISTORY_PAGE: usize = 1000;
const MAX_HITS: usize = 200;
/// Catch-ups start a little early because iMessage can deliver messages late.
const OVERLAP_MS: i64 = 60 * 60 * 1000;
/// After being offline, only messages at most this old are worth a notification.
const NEWS_MS: i64 = 10 * 60 * 1000;
const FULL_REFRESH_MS: i64 = 12 * 60 * 60 * 1000;
/// Someone who stopped typing without saying so.
const TYPING: Duration = Duration::from_secs(60);
/// How many chats applets get to know about.
const SHARED: usize = 100;
/// Starts the id of a group that is created by the first message to it. The addresses follow.
const NEW_GROUP: &str = "new;+;";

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
    /// Open a chat at one of its messages.
    OpenMessage {
        chat: String,
        message: String,
    },
    LoadOlder,
    /// Look for chats by name or number, and for messages by their text.
    Search(String),
    View {
        view: View,
        /// Only the chats in it with unread messages.
        unread: bool,
    },
    /// Marks every chat in the current view as read.
    MarkAllRead,
    /// Each file becomes a message of its own, before the text. `chat` may be the id from a
    /// [`UiEvent::Recipients`] row for which there is no chat yet; sending creates it.
    Send {
        chat: String,
        text: String,
        files: Vec<PathBuf>,
        /// Use a text message instead of an iMessage, as long as nothing has got through yet.
        /// After that Messages decides.
        sms: bool,
        /// The message this answers, or empty. Needs the Private API.
        reply_to: String,
    },
    /// Open a chat with several people. The first message to it creates it. Needs the Private API.
    NewGroup(Vec<String>),
    /// Something else that needs the Private API.
    Act(Act),
    /// Whether the user is writing in the open chat.
    Typing(bool),
    /// Try a message again that wasn't sent or delivered.
    Resend {
        guid: String,
        sms: bool,
    },
    /// Forget a message that wasn't sent.
    Discard(String),
    Draft {
        chat: String,
        text: String,
    },
    Mute {
        chat: String,
        muted: bool,
    },
    Bookmark {
        messages: Vec<String>,
        on: bool,
    },
    /// Deletes messages in this app only, or brings them back.
    Hide {
        messages: Vec<String>,
        hidden: bool,
    },
    /// Ask for everything known about a message.
    Info(String),
    /// Look for people and chats to write to.
    Recipients(String),
    /// Open a chat with the content of these messages ready to be sent. Nothing is sent yet.
    Forward {
        messages: Vec<String>,
        to: String,
    },
    /// Download an attachment, and open it afterwards if asked.
    Fetch {
        guid: String,
        open: bool,
    },
    /// Whether the user can currently see the window.
    Active(bool),
    /// Let applets and scripts list chats and answer, or stop that.
    AllowApplets(bool),
    QuitOnClose(bool),
    /// Start along with the desktop, or stop that.
    StartAtLogin(bool),
    /// From an applet, for a chat that is in [`UiEvent::Applets`]. Anything else is ignored.
    Applet {
        chat: String,
        ask: Ask,
    },
}

#[derive(Debug)]
pub enum Ask {
    Reply(String),
    MarkRead,
}

/// Which chats to list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// Everyone but strangers and spam.
    #[default]
    Messages,
    Unknown,
    Spam,
    Drafts,
    /// Messages rather than chats.
    Bookmarks,
}

impl View {
    fn shows(self, c: &StoredChat) -> bool {
        match self {
            Self::Messages => c.category == Category::Known,
            Self::Unknown => c.category == Category::Unknown,
            Self::Spam => c.category == Category::Spam,
            Self::Drafts => !c.draft.trim().is_empty(),
            Self::Bookmarks => false,
        }
    }
}

/// How many chats want attention: unread ones, or for drafts and bookmarks all of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub messages: usize,
    pub unknown: usize,
    pub spam: usize,
    pub drafts: usize,
    pub bookmarks: usize,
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
    /// What was typed but not sent, as of opening the chat.
    pub draft: String,
    /// Newest first.
    pub rows: Vec<MessageRow>,
    pub loading: bool,
    pub has_older: bool,
    /// Nothing has got through to this person yet, so it isn't settled whether they get an
    /// iMessage or a text message.
    pub choose_service: bool,
    pub is_group: bool,
    /// It only exists once something is sent.
    pub is_new: bool,
    /// The id it had as a new group, if it was one a moment ago.
    pub was: String,
    /// See [`rows::people`].
    pub people: String,
    /// The other person is writing.
    pub typing: bool,
}

/// What the user chose, other than [`UiEvent::Applets`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Closing the window quits, instead of leaving the app in the tray.
    pub quit_on_close: bool,
    pub start_at_login: bool,
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    Status(Status),
    /// Whether the server can do what needs the Private API.
    PrivateApi(PrivateApi),
    /// The chats applets may know about, most recent first, or nothing while they aren't allowed.
    Applets(Option<Vec<ChatRow>>),
    Settings(Settings),
    Chats(Vec<ChatRow>),
    Counts(Counts),
    /// Why searching may not find everything yet, or nothing once it does.
    SearchLimit(String),
    /// Bring this message of the open conversation into view.
    Jump(String),
    /// People and chats to write to, and what was searched for.
    Recipients(String, Vec<ChatRow>),
    /// See [`rows::message_info`].
    Info(String),
    /// Add this to what is being written in the open conversation.
    Compose {
        text: String,
        files: Vec<PathBuf>,
    },
    /// Something to tell the user in passing.
    Notice(String),
    Notify(Notification),
    /// Take back the notification for a chat: it has been read.
    Dismiss(String),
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
    NewChats(Vec<ApiChat>, Option<BTreeSet<String>>),
    Sent {
        temp_guid: String,
        chat: String,
        result: Result<Box<ApiMessage>, SendError>,
    },
    Created {
        temp_guid: String,
        chat: String,
        result: Result<Box<ApiChat>, SendError>,
    },
    Acted {
        act: Act,
        result: Result<Value, ApiError>,
    },
    PrivateApi(PrivateApi),
    /// The desktop's answer to whether the app starts along with it, and what was asked.
    StartsAtLogin {
        asked: bool,
        result: Result<bool>,
    },
    /// Nothing more was heard since the typing with this number.
    TypingOver(String, u64),
    File {
        guid: String,
        open: bool,
        result: Result<PathBuf, ApiError>,
    },
}

enum Link {
    Connecting,
    Connected(PrivateApi),
    Event(String, Value),
    Lost(String),
    Refused(String),
}

enum Sync {
    Contacts(HashMap<String, Contact>),
    Chats(Vec<ApiChat>),
    Messages(Vec<ApiMessage>),
    Spam(BTreeSet<String>),
    /// Older messages, working backwards. Everything from `before` on is stored after this.
    History {
        messages: Vec<ApiMessage>,
        before: i64,
        done: bool,
    },
    /// Everything unread on the Mac in `[from, until)`.
    Unread {
        messages: Vec<ApiMessage>,
        from: i64,
        until: i64,
    },
    Done {
        full: bool,
    },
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
    /// Downloads old messages, so that searching finds them.
    history: Option<JoinHandle<()>>,
    retry: Arc<Notify>,
    /// Credentials to save once the server has accepted them.
    remember: bool,

    search: String,
    view: View,
    unread_only: bool,
    /// A chat opened from the current view. It stays listed even if reading or answering it means
    /// it no longer belongs there.
    kept: Option<String>,
    active: bool,
    allow_applets: bool,
    /// What applets were last told.
    shared: Option<Vec<ChatRow>>,
    /// The message being sent in each chat. One at a time, to keep them in order.
    sending: HashMap<String, String>,
    /// Waiting for its files to be downloaded.
    forward: Option<Forward>,
    /// Messages that were already considered for a notification.
    announced: HashSet<String>,
    /// New messages whose chat isn't known yet, as chat and message.
    unplaced: Vec<(String, String)>,
    /// Chats with a notification showing.
    notified: BTreeSet<String>,
    chat: Option<OpenChat>,
    /// The last group created here, as its id before and after.
    became: (String, String),
    private_api: PrivateApi,
    /// The chat that was told I am writing.
    typing_to: Option<String>,
    /// Keeps "stopped" from overtaking "started".
    typing_turn: Arc<Mutex<()>>,
    /// Who is writing to me, by address, with a number for each time.
    typing: HashMap<String, u64>,
    typings: u64,
    downloads: Arc<Semaphore>,
    downloading: HashSet<String>,
    /// Attachments of the open chat, by id.
    attachments: HashMap<String, ApiAttachment>,
}

struct Forward {
    to: String,
    text: String,
    files: Vec<ApiAttachment>,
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
            history: None,
            retry: Arc::default(),
            remember: false,
            search: String::new(),
            view: View::default(),
            unread_only: false,
            kept: None,
            active: true,
            allow_applets: false,
            shared: None,
            sending: HashMap::new(),
            forward: None,
            announced: HashSet::new(),
            unplaced: Vec::new(),
            notified: BTreeSet::new(),
            chat: None,
            became: Default::default(),
            private_api: PrivateApi::default(),
            typing_to: None,
            typing_turn: Arc::default(),
            typing: HashMap::new(),
            typings: 0,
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
            Msg::StartsAtLogin { asked, result } => {
                match result {
                    Ok(on) => {
                        self.change_config(|c| c.start_at_login = on);
                        if asked && !on {
                            let why = "Your desktop didn't allow Klatch to start at login.";
                            (self.ui)(UiEvent::Notice(why.into()));
                        }
                    }
                    Err(e) => {
                        (self.ui)(UiEvent::Notice(format!("This wasn't changed: {e}")));
                    }
                }
                self.show_settings();
            }
            Msg::Link(generation, link) if generation == self.generation => self.link(link)?,
            Msg::Sync(generation, sync) if generation == self.generation => self.synced(sync)?,
            Msg::Link(..) | Msg::Sync(..) => {}
            Msg::Page {
                chat,
                older,
                result,
            } => self.page(&chat, older, result)?,
            Msg::Message(message) => {
                self.received(std::slice::from_ref(&message))?;
                self.announce(&[*message])?;
            }
            Msg::NewChats(chats, spam) => {
                self.store.upsert_chats(&chats, 0)?;
                if let Some(spam) = spam {
                    self.store.set_spam(&spam)?;
                }
                self.show_chats()?;
                self.show_conversation()?;
                for (chat, message) in std::mem::take(&mut self.unplaced) {
                    self.notify(&chat, &message)?;
                }
            }
            Msg::Sent {
                temp_guid,
                chat,
                result,
            } => self.sent(&temp_guid, &chat, result)?,
            Msg::Created {
                temp_guid,
                chat,
                result,
            } => match result {
                Ok(created) => self.created(&temp_guid, &chat, *created)?,
                Err(e) => self.sent(&temp_guid, &chat, Err(e))?,
            },
            Msg::Acted { act, result } => self.acted(&act, result)?,
            Msg::PrivateApi(private_api) => self.set_private_api(private_api),
            Msg::TypingOver(who, number) => {
                if self.typing.get(&who) == Some(&number) {
                    self.typing.remove(&who);
                    self.show_conversation()?;
                }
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
                self.finish_forward()?;
            }
        }
        Ok(())
    }

    fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Start => {
                let config = Config::load(&self.paths);
                self.server = config.server;
                self.allow_applets = config.applets;
                self.show_settings();
                self.show_search_limit()?;
                self.show_chats()?;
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
            Command::OpenChat(guid) => self.open_chat(guid, PAGE)?,
            Command::OpenMessage { chat, message } => {
                // Nothing between a stored message and now is ever missing, so it is enough to
                // show more of what is there.
                let limit = self.store.depth(&chat, &message)? + PAGE;
                self.open_chat(chat, limit)?;
                (self.ui)(UiEvent::Jump(message));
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
            Command::Search(text) => {
                self.search = text.trim().to_lowercase();
                self.show_chats()?;
            }
            Command::View { view, unread } => {
                self.view = view;
                self.unread_only = unread;
                self.kept = None;
                self.show_chats()?;
            }
            Command::MarkAllRead => {
                for chat in self.store.chats()? {
                    if self.in_view(&chat) {
                        self.read(&chat.guid)?;
                    }
                }
                self.show_chats()?;
            }
            Command::Send {
                chat,
                text,
                files,
                sms,
                mut reply_to,
            } => {
                let files = files
                    .iter()
                    .map(|f| (String::new(), f.to_string_lossy().into_owned()));
                let mut parts: Vec<(String, String)> = files.collect();
                let text = text.trim();
                if !text.is_empty() {
                    parts.push((text.to_owned(), String::new()));
                }
                for (text, file) in parts {
                    // Only the first part is the answer; the rest follows it.
                    self.queue(&chat, text, file, sms, std::mem::take(&mut reply_to))?;
                }
                self.tell_typing(None);
                self.store.set_draft(&chat, "")?;
                self.send_next(&chat)?;
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::Resend { guid, sms } => {
                let Some(chat) = self.chat.as_ref().map(|c| c.guid.clone()) else {
                    return Ok(());
                };
                let stuck = self
                    .store
                    .outbox(&chat)?
                    .into_iter()
                    .find(|o| o.temp_guid == guid && o.state != Sending::Pending);
                if let Some(o) = stuck {
                    self.store.remove_outgoing(&guid)?;
                    self.queue(&chat, o.text, o.file, sms, o.reply_to)?;
                } else if let Some(m) = self.store.message(&guid)?
                    && m.from_me
                    && m.error != 0
                    && !m.text.trim().is_empty()
                {
                    let text = m.text.trim().to_owned();
                    self.queue(&chat, text, String::new(), sms, m.thread)?;
                }
                self.send_next(&chat)?;
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::NewGroup(mut addresses) => {
                addresses.dedup();
                self.open_chat(format!("{NEW_GROUP}{}", addresses.join(",")), PAGE)?;
            }
            Command::Act(act) => self.act(act),
            Command::Typing(on) => {
                let chat = self.chat.as_ref().filter(|_| on && self.private_api.there);
                let to = match chat {
                    Some(c) => self.find_chat(&c.guid)?,
                    None => None,
                };
                // Strangers don't get to know that anyone is there.
                let to = to.filter(|c| c.category == Category::Known);
                self.tell_typing(to.map(|c| c.guid));
            }
            Command::Discard(guid) => {
                self.store.discard_outgoing(&guid)?;
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::Draft { chat, text } => {
                self.store.set_draft(&chat, &text)?;
                self.show_chats()?;
            }
            Command::Mute { chat, muted } => {
                self.store.set_muted(&chat, muted)?;
                self.show_chats()?;
            }
            Command::Bookmark { messages, on } => {
                self.store.set_bookmarked(&messages, on)?;
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::Hide { messages, hidden } => {
                self.store.set_hidden(&messages, hidden)?;
                self.show_conversation()?;
                self.show_chats()?;
            }
            Command::Info(guid) => {
                if let Some(m) = self.store.message(&guid)? {
                    (self.ui)(UiEvent::Info(rows::message_info(&m, &self.contacts)));
                }
            }
            Command::Recipients(query) => {
                let rows = rows::recipients(
                    &query,
                    &self.store.chats()?,
                    &self.contacts,
                    self.store.chat_prefix()?,
                );
                (self.ui)(UiEvent::Recipients(query, rows));
            }
            Command::Forward { messages, to } => self.forward(&messages, to)?,
            Command::Fetch { guid, open } => {
                if let Some(attachment) = self.attachments.get(&guid).cloned() {
                    self.fetch_file(attachment, open);
                }
            }
            Command::AllowApplets(on) => {
                self.allow_applets = on;
                self.show_chats()?;
                self.change_config(|c| c.applets = on);
            }
            Command::QuitOnClose(on) => {
                self.change_config(|c| c.quit_on_close = on);
                self.show_settings();
            }
            Command::StartAtLogin(on) if ashpd::is_sandboxed() => {
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    _ = tx.send(Msg::StartsAtLogin {
                        asked: on,
                        result: login::ask(on).await,
                    });
                });
            }
            Command::StartAtLogin(on) => {
                if let Err(e) = login::set(&self.paths.autostart, on) {
                    (self.ui)(UiEvent::Notice(format!("This wasn't changed: {e}")));
                }
                self.show_settings();
            }
            Command::Applet { chat, ask } => {
                if !self.shared.iter().flatten().any(|c| c.guid == chat) {
                    return Ok(());
                }
                match ask {
                    Ask::MarkRead => self.read(&chat)?,
                    // A draft stays: it isn't what was sent.
                    Ask::Reply(text) if !text.trim().is_empty() => {
                        let text = text.trim().to_owned();
                        self.queue(&chat, text, String::new(), false, String::new())?;
                        self.send_next(&chat)?;
                        self.show_conversation()?;
                    }
                    Ask::Reply(_) => {}
                }
                self.show_chats()?;
            }
            Command::Active(active) => {
                self.active = active;
                if active && let Some(chat) = &self.chat {
                    self.read(&chat.guid.clone())?;
                    self.show_chats()?;
                }
                if active {
                    self.check_private_api();
                }
            }
        }
        Ok(())
    }

    fn change_config(&self, change: impl FnOnce(&mut Config)) {
        let mut config = Config::load(&self.paths);
        change(&mut config);
        if let Err(e) = config.save(&self.paths) {
            (self.ui)(UiEvent::Notice(format!("This wasn't saved: {e}")));
        }
    }

    fn show_settings(&self) {
        let config = Config::load(&self.paths);
        (self.ui)(UiEvent::Settings(Settings {
            quit_on_close: config.quit_on_close,
            start_at_login: if ashpd::is_sandboxed() {
                config.start_at_login
            } else {
                login::starts(&self.paths.autostart)
            },
        }));
    }

    fn open_chat(&mut self, guid: String, limit: usize) -> Result<()> {
        self.tell_typing(None);
        self.chat = Some(OpenChat {
            guid: guid.clone(),
            limit,
            loading: false,
            exhausted: new_group(&guid).is_some(),
        });
        let from_here = self.find_chat(&guid)?.is_some_and(|c| self.in_view(&c));
        self.kept = from_here.then(|| guid.clone());
        self.read(&guid)?;
        self.fetch_page(None);
        self.show_conversation()?;
        self.show_chats()
    }

    /// Marks a chat as read, and with the Private API on the Mac too. That tells the sender, if
    /// the Mac is set to do so.
    fn read(&self, guid: &str) -> Result<()> {
        let news = self.private_api.there
            && self
                .find_chat(guid)?
                .is_some_and(|c| c.unread > 0 && c.category != Category::Spam);
        self.store.mark_read(guid)?;
        if news {
            self.act(Act::Read { chat: guid.into() });
        }
        Ok(())
    }

    fn act(&self, act: Act) {
        let (api, tx) = (self.connected_api(), self.tx.clone());
        let turn = self.typing_turn.clone();
        tokio::spawn(async move {
            let _turn = match act {
                Act::Typing { .. } => Some(turn.lock().await),
                _ => None,
            };
            let result = match api {
                Some(api) => api.act(&act).await,
                None => Err(ApiError::Other(
                    "There is no connection to the server.".into(),
                )),
            };
            _ = tx.send(Msg::Acted { act, result });
        });
    }

    fn acted(&mut self, act: &Act, result: Result<Value, ApiError>) -> Result<()> {
        let what = match act {
            // Nobody asked for these in so many words, so nobody needs to know they failed.
            Act::Read { .. } | Act::Typing { .. } => return Ok(()),
            Act::React { .. } => "The reaction wasn't confirmed.",
            Act::Edit { .. } => "The change wasn't confirmed.",
            Act::Unsend { .. } => "The message may not have been unsent.",
            Act::Rename { .. } => "The group may not have been renamed.",
            Act::Person { add: true, .. } => "They may not have been added.",
            Act::Person { add: false, .. } => "They may not have been removed.",
            Act::Leave { .. } => "You may not have left the group.",
        };
        match result {
            Ok(data) => {
                // The live connection reports it as well, but not on every version.
                if let Act::React { .. } | Act::Edit { .. } | Act::Unsend { .. } = act
                    && let Ok(message) = serde_json::from_value::<ApiMessage>(data)
                {
                    // The server can say it worked although Messages never changed anything.
                    if let Act::Edit { text, .. } = act
                        && message.text.as_deref().map(str::trim) != Some(text.trim())
                    {
                        let why = "The Mac didn't change the message.";
                        (self.ui)(UiEvent::Notice(why.into()));
                    }
                    let chat = match act {
                        Act::React { chat, .. } => Some(chat.as_str()),
                        _ => None,
                    };
                    self.keep(&[message], chat)?;
                    self.show_conversation()?;
                    self.show_chats()?;
                } else {
                    self.refresh_chats();
                }
            }
            Err(e) => (self.ui)(UiEvent::Notice(format!("{what} {e}"))),
        }
        Ok(())
    }

    /// Tells one chat that I am writing, and the one before it that I stopped.
    fn tell_typing(&mut self, to: Option<String>) {
        if self.typing_to == to {
            return;
        }
        if let Some(chat) = std::mem::replace(&mut self.typing_to, to.clone()) {
            self.act(Act::Typing { chat, on: false });
        }
        if let Some(chat) = to {
            self.act(Act::Typing { chat, on: true });
        }
    }

    fn set_private_api(&mut self, private_api: PrivateApi) {
        self.private_api = private_api;
        if !private_api.there {
            self.typing_to = None;
        }
        (self.ui)(UiEvent::PrivateApi(private_api));
    }

    /// Messages on the Mac can lose it, or get it back, at any time.
    fn check_private_api(&self) {
        let Some(api) = self.connected_api() else {
            return;
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Ok(info) = api.server_info().await {
                _ = tx.send(Msg::PrivateApi(PrivateApi::of(&info)));
            }
        });
    }

    /// The first message to a new group was sent.
    fn created(&mut self, temp_guid: &str, new: &str, chat: ApiChat) -> Result<()> {
        self.sending.remove(new);
        self.store.remove_outgoing(temp_guid)?;
        self.store.upsert_chats(std::slice::from_ref(&chat), 0)?;
        self.keep(
            chat.messages.as_deref().unwrap_or_default(),
            Some(&chat.guid),
        )?;
        self.store.move_outbox(new, &chat.guid)?;
        self.became = (new.to_owned(), chat.guid.clone());
        if self.chat.as_ref().is_some_and(|c| c.guid == new) {
            self.open_chat(chat.guid.clone(), PAGE)?;
        }
        self.send_next(&chat.guid)?;
        self.show_conversation()?;
        self.show_chats()
    }

    fn connect(&mut self, password: &str) {
        self.generation += 1;
        for task in [self.link.take(), self.sync.take(), self.history.take()]
            .into_iter()
            .flatten()
        {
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
            Link::Connected(private_api) => {
                self.set_private_api(private_api);
                self.connected()?;
            }
            Link::Event(name, data) => self.event(&name, data)?,
            Link::Lost(why) => {
                for task in [self.sync.take(), self.history.take()]
                    .into_iter()
                    .flatten()
                {
                    task.abort();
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
            self.change_config(|c| c.server.clone_from(&self.server));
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
                        self.keep(std::slice::from_ref(last), Some(&chat.guid))?;
                    }
                }
                self.show_chats()?;
            }
            Sync::Messages(messages) => {
                self.received(&messages)?;
                if self.store.meta("cursor")?.is_some() {
                    let news = now_ms() - NEWS_MS;
                    let recent: Vec<ApiMessage> = messages
                        .iter()
                        .filter(|m| m.date_created.is_some_and(|d| d > news))
                        .cloned()
                        .collect();
                    self.announce(&recent)?;
                }
                self.advance_cursor(&messages)?;
            }
            Sync::Spam(chats) => {
                self.store.set_spam(&chats)?;
                self.show_chats()?;
            }
            Sync::Unread {
                messages,
                from,
                until,
            } => {
                let adopt = self.store.meta("adopted_unread")?.is_none();
                self.store.sync_unread(&messages, from, until, adopt)?;
                self.store.set_meta("adopted_unread", "1")?;
                if self.active
                    && let Some(chat) = &self.chat
                {
                    self.read(&chat.guid)?;
                }
                self.show_chats()?;
            }
            Sync::Done { full } => {
                if full {
                    self.store.set_meta("full_refresh", &now_ms().to_string())?;
                }
                self.status(Phase::Online, "");
                self.fetch_history()?;
            }
            Sync::History {
                messages,
                before,
                done,
            } => {
                self.keep(&messages, None)?;
                self.store.set_meta("history_before", &before.to_string())?;
                if done {
                    self.store.set_meta("history_done", "1")?;
                }
                self.show_search_limit()?;
                if !self.search.is_empty() {
                    self.show_chats()?;
                }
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
                    if name == "new-message" {
                        self.announce(std::slice::from_ref(&message))?;
                    }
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
            "typing-indicator" => {
                let Some(who) = data["guid"].as_str().and_then(address_of) else {
                    return Ok(());
                };
                if data["display"].as_bool() == Some(true) {
                    self.typings += 1;
                    self.typing.insert(who.to_owned(), self.typings);
                    let (tx, over) = (
                        self.tx.clone(),
                        Msg::TypingOver(who.to_owned(), self.typings),
                    );
                    tokio::spawn(async move {
                        sleep(TYPING).await;
                        _ = tx.send(over);
                    });
                } else {
                    self.typing.remove(who);
                }
                self.show_conversation()?;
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
        let touched = self.keep(messages, None)?;
        for m in messages.iter().filter(|m| !m.is_from_me) {
            if let Some(who) = m.chat().and_then(address_of) {
                self.typing.remove(who);
            }
        }
        // Strangers and spam can turn into known senders, for one by answering them.
        let mut unsettled = false;
        for guid in &touched {
            unsettled |= !self.store.is_known(guid)?;
        }
        if unsettled {
            self.refresh_chats();
        }
        if let Some(chat) = self.chat.as_ref().filter(|c| touched.contains(&c.guid)) {
            if self.active {
                self.read(&chat.guid)?;
            }
            self.show_conversation()?;
        }
        self.show_chats()
    }

    /// Stores messages, and settles the ones in the outbox that turn out to have been sent.
    fn keep(&mut self, messages: &[ApiMessage], chat: Option<&str>) -> Result<BTreeSet<String>> {
        let mut settled = Vec::new();
        for m in messages.iter().filter(|m| m.is_from_me) {
            if let Some(temp_guid) = &m.temp_guid {
                self.store.remove_outgoing(temp_guid)?;
            } else if let Some(chat) = m.chat().or(chat)
                && self.store.message(&m.guid)?.is_none()
                && let Some(o) = self.store.outbox(chat)?.iter().find(|o| {
                    // The server never recognises the text message that starts a chat, and
                    // only gives up on it after two minutes.
                    let unanswered =
                        matches!(o.state, Sending::Unconfirmed(_)) || self.starts_by_sms(o);
                    unanswered && is_same(o, m)
                })
            {
                self.store.remove_outgoing(&o.temp_guid)?;
                if self.sending.get(chat) == Some(&o.temp_guid) {
                    settled.push(chat.to_owned());
                }
            }
        }
        let touched = self.store.upsert_messages(messages, chat)?;
        for chat in settled {
            self.sending.remove(&chat);
            self.send_next(&chat)?;
        }
        Ok(touched)
    }

    /// Whether this goes out as a text message to someone nothing has got through to yet.
    fn starts_by_sms(&self, o: &Outgoing) -> bool {
        o.sms && !self.store.is_established(&o.chat).unwrap_or(true)
    }

    fn queue(
        &self,
        chat: &str,
        text: String,
        file: String,
        sms: bool,
        reply_to: String,
    ) -> Result<()> {
        let state = if self.connected_api().is_some() {
            Sending::Pending
        } else {
            Sending::Failed("There is no connection to the server.".into())
        };
        Ok(self.store.put_outgoing(&Outgoing {
            temp_guid: temp_guid(),
            chat: chat.to_owned(),
            date: now_ms(),
            text,
            file,
            state,
            sms: sms && address_of(chat).is_some(),
            reply_to,
        })?)
    }

    fn connected_api(&self) -> Option<Api> {
        self.api
            .clone()
            .filter(|_| matches!(self.phase, Phase::Syncing | Phase::Online))
    }

    fn send_next(&mut self, chat: &str) -> Result<()> {
        if self.sending.contains_key(chat) {
            return Ok(());
        }
        let new_group = new_group(chat);
        // A group starts with a text. Files wait until it exists.
        let waiting = |o: &Outgoing| {
            o.state == Sending::Pending && (new_group.is_none() || o.file.is_empty())
        };
        let Some(mut o) = self.store.outbox(chat)?.into_iter().find(waiting) else {
            return Ok(());
        };
        // From here on it can turn up on the Mac, which is how a lost answer gets settled.
        o.date = now_ms();
        self.store.put_outgoing(&o)?;
        self.sending.insert(chat.to_owned(), o.temp_guid.clone());
        // Messages has no such chat yet, so the server writes to the address directly.
        let to = match address_of(chat) {
            Some(address) if self.starts_by_sms(&o) => format!("SMS;-;{address}"),
            _ => chat.to_owned(),
        };
        let (api, tx) = (self.connected_api(), self.tx.clone());
        tokio::spawn(async move {
            let offline = || SendError::NotSent("There is no connection to the server.".into());
            if let Some(people) = new_group {
                let result = match api {
                    None => Err(offline()),
                    Some(api) => api.create_group(&people, &o.temp_guid, &o.text).await,
                };
                _ = tx.send(Msg::Created {
                    temp_guid: o.temp_guid,
                    chat: o.chat,
                    result,
                });
                return;
            }
            let (id, reply_to) = (&o.temp_guid, &o.reply_to);
            let result = match api {
                None => Err(offline()),
                Some(api) if o.file.is_empty() => api.send_text(&to, id, &o.text, reply_to).await,
                Some(api) => api.send_file(&to, id, Path::new(&o.file), reply_to).await,
            };
            _ = tx.send(Msg::Sent {
                temp_guid: o.temp_guid,
                chat: o.chat,
                result,
            });
        });
        Ok(())
    }

    fn sent(
        &mut self,
        temp_guid: &str,
        chat: &str,
        result: Result<Box<ApiMessage>, SendError>,
    ) -> Result<()> {
        if self.sending.get(chat).is_some_and(|t| t == temp_guid) {
            self.sending.remove(chat);
        }
        // The live connection may have confirmed it already.
        let waiting = self
            .store
            .outbox(chat)?
            .into_iter()
            .find(|o| o.temp_guid == temp_guid);
        let mut problem = false;
        match result {
            Ok(m) => {
                self.store.remove_outgoing(temp_guid)?;
                self.store.upsert_messages(&[*m], Some(chat))?;
            }
            Err(SendError::Rejected(m)) => {
                problem = true;
                self.store.remove_outgoing(temp_guid)?;
                self.store.upsert_messages(&[*m], Some(chat))?;
            }
            Err(SendError::NotSent(why)) => {
                if let Some(mut o) = waiting {
                    problem = true;
                    o.state = Sending::Failed(why);
                    self.store.put_outgoing(&o)?;
                }
            }
            Err(SendError::Unknown(why)) => {
                if let Some(mut o) = waiting {
                    if self.store.sent_since(chat, o.date, &o.text)? && !o.text.is_empty() {
                        self.store.remove_outgoing(temp_guid)?;
                    } else {
                        problem = true;
                        o.state = Sending::Unconfirmed(why);
                        self.store.put_outgoing(&o)?;
                    }
                }
            }
        }
        let watching = self.active && self.chat.as_ref().is_some_and(|c| c.guid == chat);
        if problem
            && !watching
            && let Some(info) = self.find_chat(chat)?
        {
            (self.ui)(UiEvent::Notify(rows::not_sent_notification(
                &info,
                &self.contacts,
            )));
        }
        self.send_next(chat)?;
        self.show_conversation()?;
        self.show_chats()
    }

    fn find_chat(&self, guid: &str) -> Result<Option<StoredChat>> {
        Ok(self.store.chats()?.into_iter().find(|c| c.guid == guid))
    }

    /// Considers each new message for a notification, once. Call after storing them.
    fn announce(&mut self, messages: &[ApiMessage]) -> Result<()> {
        for m in messages {
            if m.is_from_me || !self.announced.insert(m.guid.clone()) {
                continue;
            }
            let Some(chat) = m.chat() else { continue };
            if self.store.has_chat(chat)? {
                self.notify(chat, &m.guid)?;
            } else {
                self.unplaced.push((chat.to_owned(), m.guid.clone()));
            }
        }
        Ok(())
    }

    fn notify(&mut self, chat: &str, message: &str) -> Result<()> {
        let (Some(chat), Some(m)) = (self.find_chat(chat)?, self.store.message(message)?) else {
            return Ok(());
        };
        // Being looked at right now counts as read, so that is covered.
        // Codes come from strangers, and are being waited for.
        let welcome = match chat.category {
            Category::Known => true,
            Category::Unknown => codes::find(&m.text).is_some(),
            Category::Spam => false,
        };
        let wanted = chat.unread > 0 && !chat.muted && welcome;
        let says_something = m.item_type == 0 && m.reaction.is_empty() && m.date_read.is_none();
        if wanted && says_something {
            self.notified.insert(chat.guid.clone());
            (self.ui)(UiEvent::Notify(rows::notification(
                &chat,
                &m,
                &self.contacts,
            )));
        }
        Ok(())
    }

    fn refresh_chats(&self) {
        let Some(api) = self.api.clone() else { return };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let (Ok(chats), spam) = tokio::join!(api.chats(0, PAGE), api.spam_chats()) {
                _ = tx.send(Msg::NewChats(chats, spam.ok()));
            }
        });
    }

    fn fetch_page(&mut self, before: Option<i64>) {
        let (Some(api), Some(chat)) = (self.api.clone(), self.chat.as_mut()) else {
            return;
        };
        if matches!(self.phase, Phase::Offline | Phase::Connecting)
            || chat.exhausted && before.is_none() && new_group(&chat.guid).is_some()
        {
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
            self.keep(messages, Some(guid))?;
        }
        if let Some(chat) = self.chat.as_mut().filter(|c| c.guid == guid) {
            chat.loading = false;
            // A short page means there is nothing before it.
            chat.exhausted |= result.is_ok_and(|m| m.len() < PAGE);
            if self.active && !older {
                self.read(guid)?;
            }
            self.show_conversation()?;
        }
        Ok(())
    }

    /// Opens a chat with the content of these messages, once their files are here.
    fn forward(&mut self, messages: &[String], to: String) -> Result<()> {
        let mut found = Vec::new();
        for guid in messages {
            found.extend(self.store.message(guid)?);
        }
        found.sort_by_key(|m| m.date);
        let texts: Vec<&str> = found.iter().map(|m| rows::clean(&m.text)).collect();
        let files: Vec<ApiAttachment> = found
            .iter()
            .flat_map(|m| rows::visible(&m.attachments))
            .cloned()
            .collect();
        for file in &files {
            self.fetch_file(file.clone(), false);
        }
        self.forward = Some(Forward {
            to,
            text: texts
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            files,
        });
        self.finish_forward()
    }

    fn finish_forward(&mut self) -> Result<()> {
        let waiting = |f: &Forward| f.files.iter().any(|a| self.downloading.contains(&a.guid));
        let Some(f) = self.forward.take_if(|f| !waiting(f)) else {
            return Ok(());
        };
        if f.text.is_empty() && f.files.is_empty() {
            let why = "This can only be forwarded from an Apple device.";
            (self.ui)(UiEvent::Notice(why.into()));
            return Ok(());
        }
        let files: std::io::Result<Vec<PathBuf>> =
            f.files.iter().map(|a| self.files.named(a)).collect();
        let Ok(files) = files else {
            let why = "Not forwarded, because a file couldn't be downloaded.";
            (self.ui)(UiEvent::Notice(why.into()));
            return Ok(());
        };
        if self.chat.as_ref().is_none_or(|c| c.guid != f.to) {
            self.open_chat(f.to, PAGE)?;
        }
        (self.ui)(UiEvent::Compose {
            text: f.text,
            files,
        });
        Ok(())
    }

    fn fetch_file(&mut self, attachment: ApiAttachment, open: bool) {
        let guid = attachment.guid.clone();
        if self.files.path(&guid).is_some() {
            if open {
                self.open_file(&guid);
            }
            return;
        }
        let Some(api) = self.api.clone() else {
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

    fn fetch_history(&mut self) -> Result<()> {
        let Some(api) = self.api.clone() else {
            return Ok(());
        };
        if self.store.meta("history_done")?.is_some() {
            return Ok(());
        }
        let before = self.history_before()?;
        let (tx, generation) = (self.tx.clone(), self.generation);
        let send = move |sync| _ = tx.send(Msg::Sync(generation, sync));
        if let Some(old) = self
            .history
            .replace(tokio::spawn(history(api, before, send)))
        {
            old.abort();
        }
        Ok(())
    }

    fn history_before(&self) -> Result<Option<i64>> {
        Ok(self
            .store
            .meta("history_before")?
            .and_then(|v| v.parse().ok()))
    }

    fn show_search_limit(&self) -> Result<()> {
        let limit = if self.store.meta("history_done")?.is_some() {
            String::new()
        } else {
            rows::searched_back(self.history_before()?)
        };
        (self.ui)(UiEvent::SearchLimit(limit));
        Ok(())
    }

    fn in_view(&self, c: &StoredChat) -> bool {
        self.view.shows(c) && (!self.unread_only || c.unread > 0)
    }

    fn show_chats(&mut self) -> Result<()> {
        let chats = self.store.chats()?;
        let unread = |category| {
            chats
                .iter()
                .filter(|c| c.unread > 0 && c.category == category)
                .count()
        };
        let by_guid: HashMap<&str, &StoredChat> =
            chats.iter().map(|c| (c.guid.as_str(), c)).collect();
        let bookmarks: Vec<ChatRow> = self
            .store
            .bookmarks()?
            .iter()
            .filter_map(|(chat, m)| {
                let chat = by_guid.get(chat.as_str())?;
                Some(rows::bookmark_row(m, chat, &self.contacts))
            })
            .collect();
        (self.ui)(UiEvent::Counts(Counts {
            messages: unread(Category::Known),
            unknown: unread(Category::Unknown),
            spam: unread(Category::Spam),
            drafts: chats.iter().filter(|c| View::Drafts.shows(c)).count(),
            bookmarks: bookmarks.len(),
        }));
        let shared = self.allow_applets.then(|| {
            chats
                .iter()
                .filter(|c| c.category == Category::Known)
                .take(SHARED)
                .map(|c| rows::chat_row(c, &self.contacts))
                .collect()
        });
        if self.shared != shared {
            self.shared.clone_from(&shared);
            (self.ui)(UiEvent::Applets(shared));
        }
        // Searching looks through every chat, whichever view is chosen.
        let matches = |c: &StoredChat, row: &ChatRow| {
            row.title.to_lowercase().contains(&self.search)
                || c.participants
                    .iter()
                    .any(|p| p.to_lowercase().contains(&self.search))
        };
        let rows = chats
            .iter()
            .filter(|c| {
                !self.search.is_empty() || self.in_view(c) || self.kept.as_ref() == Some(&c.guid)
            })
            .map(|c| (c, rows::chat_row(c, &self.contacts)))
            .filter(|(c, row)| self.search.is_empty() || matches(c, row))
            .map(|(_, row)| ChatRow {
                section: if self.search.is_empty() { "" } else { "Chats" },
                ..row
            });
        let bookmarks = match self.view {
            View::Bookmarks if self.search.is_empty() => bookmarks,
            _ => vec![],
        };
        let hits = self.store.search(&self.search, MAX_HITS)?;
        let found = hits.iter().filter_map(|hit| {
            let chat = by_guid.get(hit.chat.as_str())?;
            Some(rows::hit_row(hit, chat, &self.contacts))
        });
        let rows = rows.chain(bookmarks).chain(found).collect();
        (self.ui)(UiEvent::Chats(rows));
        for c in chats.iter().filter(|c| c.unread == 0) {
            if self.notified.remove(&c.guid) {
                (self.ui)(UiEvent::Dismiss(c.guid.clone()));
            }
        }
        Ok(())
    }

    fn show_conversation(&mut self) -> Result<()> {
        let Some(chat) = &self.chat else {
            return Ok(());
        };
        let mut messages = self.store.messages(&chat.guid, chat.limit)?;
        let has_older = messages.len() >= chat.limit || !chat.exhausted;
        let outbox = self.store.outbox(&chat.guid)?;
        messages.extend(outbox.iter().rev().map(unsent_message));
        messages.sort_by_key(|m| (std::cmp::Reverse(m.date), m.sending.is_none()));
        self.attachments = messages
            .iter()
            .flat_map(|m| &m.attachments)
            .map(|a| (a.guid.clone(), a.clone()))
            .collect();
        let info = match self.find_chat(&chat.guid)? {
            Some(info) => info,
            // Someone nothing was ever written to.
            None => StoredChat {
                guid: chat.guid.clone(),
                is_group: new_group(&chat.guid).is_some(),
                participants: new_group(&chat.guid).unwrap_or_else(|| {
                    address_of(&chat.guid)
                        .map(str::to_owned)
                        .into_iter()
                        .collect()
                }),
                draft: self.store.early_draft(&chat.guid)?,
                ..Default::default()
            },
        };
        let is_number = address_of(&chat.guid).is_some_and(|a| !a.contains('@'));
        let choose_service =
            is_number && !chat.loading && !self.store.is_established(&chat.guid)?;
        let rows = rows::message_rows(
            &messages,
            &Lookups {
                contacts: &self.contacts,
                is_group: info.is_group,
                handle: &|rowid| self.store.handle_address(rowid).ok().flatten(),
                message: &|guid| self.store.visible_message(guid).ok().flatten(),
                attachment: &|a| match outbox.iter().find(|o| o.temp_guid == a.guid) {
                    Some(o) => attachments::local_view(&a.guid, Path::new(&o.file)),
                    None => self.files.view(a),
                },
            },
        );
        let people = rows::people(&info, &self.contacts);
        (self.ui)(UiEvent::Conversation(Conversation {
            guid: chat.guid.clone(),
            title: rows::chat_title(&info, &self.contacts),
            draft: info.draft,
            rows,
            loading: chat.loading,
            has_older,
            choose_service,
            is_group: info.is_group,
            is_new: new_group(&chat.guid).is_some(),
            was: if self.became.1 == chat.guid {
                self.became.0.clone()
            } else {
                String::new()
            },
            people,
            typing: address_of(&chat.guid).is_some_and(|who| self.typing.contains_key(who)),
        }));
        Ok(())
    }
}

/// Downloads everything older than `before`, newest first, until there is nothing left.
async fn history(api: Api, mut before: Option<i64>, send: impl Fn(Sync)) {
    // Whatever the user is waiting for goes first.
    sleep(Duration::from_secs(5)).await;
    loop {
        let messages = match api.latest(None, before, HISTORY_PAGE).await {
            Ok(messages) => messages,
            Err(e) => {
                eprintln!("Couldn't download older messages yet: {e}");
                sleep(Duration::from_secs(60)).await;
                continue;
            }
        };
        let done = messages.len() < HISTORY_PAGE;
        let oldest = messages.iter().filter_map(|m| m.date_created).min();
        // One past the oldest, because messages can share a timestamp, unless that would ask for
        // the same page forever.
        let mut next = oldest.map_or(0, |d| d + 1);
        if before == Some(next) {
            next -= 1;
        }
        before = Some(next);
        send(Sync::History {
            messages,
            before: next,
            done,
        });
        if done {
            return;
        }
        // Leaves the Mac room to breathe.
        sleep(Duration::from_millis(250)).await;
    }
}

/// Ids only have to differ from each other; the server hands them back on the sent message.
fn temp_guid() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("temp-{nanos:x}-{count}")
}

/// The address in the id of a one-to-one chat.
fn address_of(chat: &str) -> Option<&str> {
    chat.split_once(";-;").map(|(_, address)| address)
}

/// The people in a group that doesn't exist yet.
fn new_group(chat: &str) -> Option<Vec<String>> {
    let people = chat.strip_prefix(NEW_GROUP)?;
    Some(people.split(',').map(str::to_owned).collect())
}

/// Whether a message that turned up on the Mac is the one we never got an answer about.
fn is_same(o: &Outgoing, m: &ApiMessage) -> bool {
    // With no earlier messages to mix it up with, there is room for clocks that disagree.
    let leeway = if o.sms { 60_000 } else { 0 };
    m.date_created.is_some_and(|d| d >= o.date - leeway)
        && if o.file.is_empty() {
            m.text.as_deref().unwrap_or("").trim() == o.text
        } else {
            let name = file_name(Path::new(&o.file));
            m.attachments
                .iter()
                .flatten()
                .any(|a| a.transfer_name.as_ref() == Some(&name))
        }
}

/// Something from the outbox, dressed up as a message so it shows in the conversation.
fn unsent_message(o: &Outgoing) -> StoredMessage {
    let file = ApiAttachment {
        guid: o.temp_guid.clone(),
        ..Default::default()
    };
    StoredMessage {
        guid: o.temp_guid.clone(),
        date: o.date,
        from_me: true,
        text: o.text.clone(),
        thread: o.reply_to.clone(),
        attachments: if o.file.is_empty() {
            vec![]
        } else {
            vec![file]
        },
        sending: Some(o.state.clone()),
        ..Default::default()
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
            Ok(info) => match Socket::connect(&api).await {
                Ok(socket) => {
                    send(Link::Connected(PrivateApi::of(&info)));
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
    if let Some(cursor) = cursor {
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
    } else {
        send(Sync::Messages(api.latest(None, None, FIRST_SYNC).await?));
    }
    // Messages is usable without these two, and other server versions may not support them.
    // The last minute is left alone: messages can arrive while the question is on its way.
    let until = now_ms() - 60_000;
    let (spam, unread) = tokio::join!(api.spam_chats(), api.unread());
    match spam {
        Ok(chats) => send(Sync::Spam(chats)),
        Err(e) => eprintln!("Couldn't tell which chats are spam: {e}"),
    }
    match unread {
        Ok(messages) => {
            let complete = messages.len() < Api::MATCHES;
            let oldest = messages.last().and_then(|m| m.date_created);
            send(Sync::Unread {
                from: if complete { 0 } else { oldest.unwrap_or(until) },
                until,
                messages,
            });
        }
        Err(e) => eprintln!("Couldn't tell what is unread on the Mac: {e}"),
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
            address: String::new(),
        };
        for a in c.phone_numbers.iter().chain(&c.emails) {
            let contact = Contact {
                address: full_address(&a.address).unwrap_or_default(),
                ..contact.clone()
            };
            out.insert(address_key(&a.address), contact);
        }
    }
    out
}
