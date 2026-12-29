//! Connection state and actions for QML.
//!
//! The bridge macro generates the `unsafe` glue, and it can only be allowed per file. Nothing
//! written by hand here needs it.
#![allow(unsafe_code)]

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList, QUrl};
use kbubbles_core::engine::{Command, Phase, UiEvent, View};

use crate::hub::{self, Desktop};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!(<QtGui/QGuiApplication>);
        type QGuiApplication;
        #[Self = "QGuiApplication"]
        #[cxx_name = "setQuitOnLastWindowClosed"]
        fn set_quit_on_last_window_closed(quit: bool);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// starting, signin, connecting, syncing, online or offline
        #[qproperty(QString, phase)]
        #[qproperty(QString, detail)]
        #[qproperty(QString, server)]
        #[qproperty(QString, chat)]
        #[qproperty(QString, chat_title, cxx_name = "chatTitle")]
        #[qproperty(bool, loading)]
        #[qproperty(bool, has_older, cxx_name = "hasOlder")]
        /// What was typed in the open chat before, as of opening it. Changes before `chat` does.
        #[qproperty(QString, draft)]
        /// Chats with unread messages, or for drafts all of them.
        #[qproperty(i32, unread_messages, cxx_name = "unreadMessages")]
        #[qproperty(i32, unread_unknown, cxx_name = "unreadUnknown")]
        #[qproperty(i32, unread_spam, cxx_name = "unreadSpam")]
        #[qproperty(i32, drafts)]
        /// Why searching may not find everything yet, or empty.
        #[qproperty(QString, search_limit, cxx_name = "searchLimit")]
        #[qproperty(bool, has_tray, cxx_name = "hasTray")]
        type Backend = super::BackendRust;

        #[qsignal]
        #[cxx_name = "openFile"]
        fn open_file(self: Pin<&mut Self>, path: QString, reveal: bool);

        #[qsignal]
        fn jump(self: Pin<&mut Self>, message: QString);
        /// `body` is markup.
        #[qsignal]
        fn notify(
            self: Pin<&mut Self>,
            chat: QString,
            title: QString,
            body: QString,
            avatar: QString,
            can_reply: bool,
        );
        #[qsignal]
        fn dismiss(self: Pin<&mut Self>, chat: QString);
        #[qsignal]
        fn raise(self: Pin<&mut Self>, token: QString);
        #[qsignal]
        fn toggle(self: Pin<&mut Self>, token: QString);
        #[qsignal]
        fn quit(self: Pin<&mut Self>);

        #[qinvokable]
        fn start(self: Pin<&mut Self>);
        #[qinvokable]
        #[cxx_name = "signIn"]
        fn sign_in(&self, server: &QString, password: &QString, remember: bool);
        #[qinvokable]
        fn retry(&self);
        #[qinvokable]
        #[cxx_name = "openChat"]
        fn open_chat(&self, guid: &QString);
        #[qinvokable]
        #[cxx_name = "openMessage"]
        fn open_message(&self, chat: &QString, message: &QString);
        #[qinvokable]
        #[cxx_name = "loadOlder"]
        fn load_older(&self);
        #[qinvokable]
        fn search(&self, text: &QString);
        /// messages, unknown, spam or drafts
        #[qinvokable]
        #[cxx_name = "setView"]
        fn set_view(&self, view: &QString, unread: bool);
        #[qinvokable]
        #[cxx_name = "markAllRead"]
        fn mark_all_read(&self);
        #[qinvokable]
        #[cxx_name = "sendMessage"]
        fn send_message(&self, chat: &QString, text: &QString, file_urls: &QStringList);
        #[qinvokable]
        fn resend(&self, guid: &QString);
        #[qinvokable]
        fn discard(&self, guid: &QString);
        #[qinvokable]
        #[cxx_name = "saveDraft"]
        fn save_draft(&self, chat: &QString, text: &QString);
        #[qinvokable]
        fn mute(&self, chat: &QString, muted: bool);
        #[qinvokable]
        fn fetch(&self, guid: &QString, open: bool);
        #[qinvokable]
        #[cxx_name = "setActive"]
        fn set_active(&self, active: bool);
    }

    impl cxx_qt::Threading for Backend {}
}

#[derive(Default)]
pub struct BackendRust {
    phase: QString,
    detail: QString,
    server: QString,
    chat: QString,
    chat_title: QString,
    loading: bool,
    has_older: bool,
    draft: QString,
    unread_messages: i32,
    unread_unknown: i32,
    unread_spam: i32,
    drafts: i32,
    search_limit: QString,
    has_tray: bool,
}

fn send(command: Command) {
    if let Ok(engine) = hub::engine() {
        engine.send(command);
    }
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Starting => "starting",
        Phase::NeedsSignIn => "signin",
        Phase::Connecting => "connecting",
        Phase::Syncing => "syncing",
        Phase::Online => "online",
        Phase::Offline => "offline",
    }
}

impl qobject::Backend {
    fn start(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        hub::listen(move |event| {
            // Queueing only fails once the window is gone.
            _ = match event {
                UiEvent::Status(s) => {
                    let s = s.clone();
                    thread.queue(move |mut this| {
                        this.as_mut().set_phase(phase_name(s.phase).into());
                        this.as_mut().set_detail(s.detail.as_str().into());
                        this.as_mut().set_server(s.server.as_str().into());
                    })
                }
                UiEvent::Conversation(c) => {
                    let (guid, title, loading, older) =
                        (c.guid.clone(), c.title.clone(), c.loading, c.has_older);
                    let draft = c.draft.clone();
                    thread.queue(move |mut this| {
                        this.as_mut().set_draft(draft.as_str().into());
                        this.as_mut().set_chat(guid.as_str().into());
                        this.as_mut().set_chat_title(title.as_str().into());
                        this.as_mut().set_loading(loading);
                        this.as_mut().set_has_older(older);
                    })
                }
                UiEvent::OpenFile { path, reveal } => {
                    let (path, reveal) = (path.to_string_lossy().into_owned(), *reveal);
                    thread.queue(move |this| this.open_file(path.as_str().into(), reveal))
                }
                UiEvent::Counts(c) => {
                    let c = *c;
                    thread.queue(move |mut this| {
                        this.as_mut().set_unread_messages(c.messages as i32);
                        this.as_mut().set_unread_unknown(c.unknown as i32);
                        this.as_mut().set_unread_spam(c.spam as i32);
                        this.as_mut().set_drafts(c.drafts as i32);
                    })
                }
                UiEvent::SearchLimit(why) => {
                    let why = why.clone();
                    thread.queue(move |this| this.set_search_limit(why.as_str().into()))
                }
                UiEvent::Jump(message) => {
                    let message = message.clone();
                    thread.queue(move |this| this.jump(message.as_str().into()))
                }
                UiEvent::Notify(n) => {
                    let n = n.clone();
                    thread.queue(move |this| {
                        this.notify(
                            n.chat.as_str().into(),
                            n.title.as_str().into(),
                            n.body.as_str().into(),
                            n.avatar.as_str().into(),
                            n.can_reply,
                        );
                    })
                }
                UiEvent::Dismiss(chat) => {
                    let chat = chat.clone();
                    thread.queue(move |this| this.dismiss(chat.as_str().into()))
                }
                UiEvent::Chats(_) => Ok(()),
            };
        });
        let thread = self.qt_thread();
        hub::on_desktop(move |what| {
            _ = thread.queue(move |this| match what {
                Desktop::Show(token) => this.raise(token.as_str().into()),
                Desktop::Toggle(token) => this.toggle(token.as_str().into()),
                Desktop::Quit => this.quit(),
                Desktop::Tray(there) => this.set_has_tray(there),
            });
        });
        match hub::engine() {
            Ok(engine) => engine.send(Command::Start),
            Err(e) => {
                self.as_mut().set_phase("offline".into());
                self.as_mut().set_detail(e.into());
            }
        }
    }

    fn sign_in(&self, server: &QString, password: &QString, remember: bool) {
        send(Command::SignIn {
            server: server.to_string(),
            password: password.to_string(),
            remember,
        });
    }

    fn retry(&self) {
        send(Command::Retry);
    }

    fn open_chat(&self, guid: &QString) {
        send(Command::OpenChat(guid.to_string()));
    }

    fn open_message(&self, chat: &QString, message: &QString) {
        send(Command::OpenMessage {
            chat: chat.to_string(),
            message: message.to_string(),
        });
    }

    fn load_older(&self) {
        send(Command::LoadOlder);
    }

    fn search(&self, text: &QString) {
        send(Command::Search(text.to_string()));
    }

    fn mark_all_read(&self) {
        send(Command::MarkAllRead);
    }

    fn set_view(&self, view: &QString, unread: bool) {
        let view = match view.to_string().as_str() {
            "unknown" => View::Unknown,
            "spam" => View::Spam,
            "drafts" => View::Drafts,
            _ => View::Messages,
        };
        send(Command::View { view, unread });
    }

    fn send_message(&self, chat: &QString, text: &QString, file_urls: &QStringList) {
        let path = |url: &QString| QUrl::from(url).to_local_file();
        send(Command::Send {
            chat: chat.to_string(),
            text: text.to_string(),
            files: file_urls
                .iter()
                .filter_map(path)
                .map(|p| p.to_string().into())
                .collect(),
        });
    }

    fn resend(&self, guid: &QString) {
        send(Command::Resend(guid.to_string()));
    }

    fn discard(&self, guid: &QString) {
        send(Command::Discard(guid.to_string()));
    }

    fn save_draft(&self, chat: &QString, text: &QString) {
        send(Command::Draft {
            chat: chat.to_string(),
            text: text.to_string(),
        });
    }

    fn mute(&self, chat: &QString, muted: bool) {
        send(Command::Mute {
            chat: chat.to_string(),
            muted,
        });
    }

    fn fetch(&self, guid: &QString, open: bool) {
        send(Command::Fetch {
            guid: guid.to_string(),
            open,
        });
    }

    fn set_active(&self, active: bool) {
        send(Command::Active(active));
    }
}
