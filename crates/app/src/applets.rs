//! What applets and scripts can do over D-Bus once the user allows it. `docs/applets.md` describes
//! it for the people who write them: what is there stays as it is.

use std::collections::HashMap;

use klatch_core::{
    engine::{Ask, Command, Phase, UiEvent},
    rows::ChatRow,
};
use tokio::sync::watch;
use zbus::{Connection, Variant, fdo, object_server::SignalEmitter};

use crate::hub::{self, Desktop};

#[derive(Clone, Default, PartialEq)]
pub struct News {
    /// Nothing while applets aren't allowed.
    chats: Option<Vec<ChatRow>>,
    unread: u32,
    online: bool,
}

impl News {
    fn unread(&self) -> u32 {
        self.chats.as_ref().map_or(0, |_| self.unread)
    }

    fn online(&self) -> bool {
        self.chats.is_some() && self.online
    }
}

/// What there is to know, from now on.
pub fn news() -> watch::Receiver<News> {
    let (tx, rx) = watch::channel(News::default());
    hub::listen(move |event| {
        tx.send_if_modified(|news| {
            let before = news.clone();
            match event {
                UiEvent::Applets(chats) => news.chats.clone_from(chats),
                UiEvent::Counts(c) => news.unread = c.messages as u32,
                UiEvent::Status(s) => {
                    news.online = matches!(s.phase, Phase::Syncing | Phase::Online);
                }
                _ => return false,
            }
            *news != before
        });
    });
    rx
}

pub struct Applets(watch::Receiver<News>);

impl Applets {
    pub fn new(news: watch::Receiver<News>) -> Self {
        Self(news)
    }

    fn chats(&self) -> fdo::Result<Vec<ChatRow>> {
        self.0.borrow().chats.clone().ok_or_else(|| {
            fdo::Error::AccessDenied("Turn on “Allow Applets” in Klatch's settings first.".into())
        })
    }

    /// Only chats an applet was told about, so a mistake in one can't write to anybody else.
    fn known(&self, chat: &str) -> fdo::Result<()> {
        if self.chats()?.iter().any(|c| c.guid == chat) {
            Ok(())
        } else {
            Err(fdo::Error::InvalidArgs("List has no such chat.".into()))
        }
    }
}

fn ask(chat: String, ask: Ask) -> fdo::Result<()> {
    let engine = hub::engine().map_err(|e| fdo::Error::Failed(e.into()))?;
    engine.send(Command::Applet { chat, ask });
    Ok(())
}

#[zbus::interface(name = "io.github.kombuchelada.klatch.Chats1")]
impl Applets {
    #[zbus(property)]
    fn enabled(&self) -> bool {
        self.0.borrow().chats.is_some()
    }

    #[zbus(property)]
    fn online(&self) -> bool {
        self.0.borrow().online()
    }

    #[zbus(property)]
    fn unread(&self) -> u32 {
        self.0.borrow().unread()
    }

    fn list(&self, limit: u32) -> fdo::Result<Vec<HashMap<&'static str, Variant<'static>>>> {
        let chats = self.chats()?.into_iter().take(limit as usize);
        Ok(chats
            .map(|c| {
                HashMap::from([
                    ("id", c.guid.into()),
                    ("title", c.title.into()),
                    ("preview", c.preview.into()),
                    ("time", (c.date / 1000).into()),
                    ("unread", (c.unread as u32).into()),
                    ("group", c.is_group.into()),
                    ("muted", c.muted.into()),
                    ("avatar", c.avatar.into()),
                ])
            })
            .collect())
    }

    fn open(&self, chat: String, activation_token: String) -> fdo::Result<()> {
        self.known(&chat)?;
        hub::tell(Desktop::Open {
            chat,
            token: activation_token,
        });
        Ok(())
    }

    fn reply(&self, chat: String, text: String) -> fdo::Result<()> {
        self.known(&chat)?;
        if text.trim().is_empty() {
            return Err(fdo::Error::InvalidArgs("There is no text.".into()));
        }
        if !self.0.borrow().online() {
            let why = "Nothing was sent: there is no connection to the server.";
            return Err(fdo::Error::Failed(why.into()));
        }
        ask(chat, Ask::Reply(text))
    }

    fn mark_read(&self, chat: String) -> fdo::Result<()> {
        self.known(&chat)?;
        ask(chat, Ask::MarkRead)
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Tells applets what changes, until the app quits.
pub async fn run(
    connection: &Connection,
    path: &str,
    mut news: watch::Receiver<News>,
) -> zbus::Result<()> {
    let served = connection
        .object_server()
        .interface::<_, Applets>(path)
        .await?;
    let emitter = served.signal_emitter();
    let mut before = News::default();
    while news.changed().await.is_ok() {
        let now = news.borrow_and_update().clone();
        let applets = served.get().await;
        if now.chats.is_some() != before.chats.is_some() {
            applets.enabled_changed(emitter).await?;
        }
        if now.online() != before.online() {
            applets.online_changed(emitter).await?;
        }
        if now.unread() != before.unread() {
            applets.unread_changed(emitter).await?;
        }
        if now.chats != before.chats {
            Applets::changed(emitter).await?;
        }
        before = now;
    }
    Ok(())
}
