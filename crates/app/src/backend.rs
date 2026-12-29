//! Connection state and actions for QML.
//!
//! The bridge macro generates the `unsafe` glue, and it can only be allowed per file. Nothing
//! written by hand here needs it.
#![allow(unsafe_code)]

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use kbubbles_core::engine::{Command, Phase, UiEvent};

use crate::hub;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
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
        type Backend = super::BackendRust;

        #[qsignal]
        #[cxx_name = "openFile"]
        fn open_file(self: Pin<&mut Self>, path: QString, reveal: bool);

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
        #[cxx_name = "loadOlder"]
        fn load_older(&self);
        #[qinvokable]
        #[cxx_name = "setFilter"]
        fn set_filter(&self, text: &QString);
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
                    thread.queue(move |mut this| {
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
                UiEvent::Chats(_) => Ok(()),
            };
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

    fn load_older(&self) {
        send(Command::LoadOlder);
    }

    fn set_filter(&self, text: &QString) {
        send(Command::Filter(text.to_string()));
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
