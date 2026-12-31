//! Connection state and actions for QML.
//!
//! The bridge macro generates the `unsafe` glue, and it can only be allowed per file. Nothing
//! written by hand here needs it.
#![allow(unsafe_code)]

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList, QUrl};
use klatch_core::{
    api::Act,
    codes,
    engine::{Command, Phase, UiEvent, View},
};

use crate::{
    clipboard,
    hub::{self, Desktop},
};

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

        include!("klatch/src/colors.h");
        #[cxx_name = "colorIcons"]
        fn color_icons();
        #[cxx_name = "chosenColors"]
        fn chosen_colors() -> QString;
        #[cxx_name = "chooseColors"]
        fn choose_colors(scheme: &QString);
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
        #[qproperty(i32, bookmarks)]
        /// Whether the open chat has yet to start, as an iMessage or, with `sms`, a text message.
        #[qproperty(bool, choose_service, cxx_name = "chooseService")]
        #[qproperty(bool, sms)]
        /// Why searching may not find everything yet, or empty.
        #[qproperty(QString, search_limit, cxx_name = "searchLimit")]
        #[qproperty(bool, has_tray, cxx_name = "hasTray")]
        /// Whether the server can do what needs the Private API.
        #[qproperty(bool, private_api, cxx_name = "privateApi")]
        /// Whether that includes editing messages.
        #[qproperty(bool, can_edit, cxx_name = "canEdit")]
        #[qproperty(bool, is_group, cxx_name = "isGroup")]
        /// Whether the open chat is a group that the first message to it creates.
        #[qproperty(bool, is_new, cxx_name = "isNew")]
        /// The id the open chat had while it was new. Changes before `chat` does.
        #[qproperty(QString, chat_was, cxx_name = "chatWas")]
        /// Who is in the open chat, as a JSON list of names and addresses.
        #[qproperty(QString, people)]
        /// Whether the other person is writing.
        #[qproperty(bool, typing)]
        /// Whether applets and scripts may list chats and answer.
        #[qproperty(bool, applets)]
        /// The id of the chosen color scheme, or empty for the desktop's colors.
        #[qproperty(QString, colors)]
        /// Whether closing the window quits even if there is a tray.
        #[qproperty(bool, quit_on_close, cxx_name = "quitOnClose")]
        #[qproperty(bool, start_at_login, cxx_name = "startAtLogin")]
        type Backend = super::BackendRust;

        #[qsignal]
        #[cxx_name = "openFile"]
        fn open_file(self: Pin<&mut Self>, path: QString, reveal: bool);

        /// Text and file addresses to add to what is being written.
        #[qsignal]
        fn compose(self: Pin<&mut Self>, text: QString, file_urls: QStringList);
        /// A JSON list of labels and texts.
        #[qsignal]
        #[cxx_name = "messageInfo"]
        fn message_info(self: Pin<&mut Self>, lines: QString);
        #[qsignal]
        fn notice(self: Pin<&mut Self>, text: QString);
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
            code: QString,
            can_reply: bool,
        );
        #[qsignal]
        #[cxx_name = "codeNotCopied"]
        fn code_not_copied(self: Pin<&mut Self>, chat: QString, token: QString);
        #[qsignal]
        fn dismiss(self: Pin<&mut Self>, chat: QString);
        #[qsignal]
        fn raise(self: Pin<&mut Self>, token: QString);
        #[qsignal]
        fn toggle(self: Pin<&mut Self>, token: QString);
        #[qsignal]
        #[cxx_name = "openRequested"]
        fn open_requested(self: Pin<&mut Self>, chat: QString, token: QString);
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
        /// messages, unknown, spam, drafts or bookmarks
        #[qinvokable]
        #[cxx_name = "setView"]
        fn set_view(&self, view: &QString, unread: bool);
        #[qinvokable]
        #[cxx_name = "markAllRead"]
        fn mark_all_read(&self);
        #[qinvokable]
        #[cxx_name = "sendMessage"]
        fn send_message(
            &self,
            chat: &QString,
            text: &QString,
            file_urls: &QStringList,
            reply_to: &QString,
        );
        // Everything from here to `leave` needs the Private API. What isn't about a message is
        // about the open chat.
        #[qinvokable]
        #[cxx_name = "newGroup"]
        fn new_group(&self, addresses: &QStringList);
        #[qinvokable]
        fn react(&self, message: &QString, reaction: &QString);
        #[qinvokable]
        fn edit(&self, message: &QString, text: &QString);
        #[qinvokable]
        fn unsend(&self, message: &QString);
        #[qinvokable]
        #[cxx_name = "tellTyping"]
        fn tell_typing(&self, on: bool);
        #[qinvokable]
        fn rename(&self, name: &QString);
        #[qinvokable]
        #[cxx_name = "changePerson"]
        fn change_person(&self, address: &QString, add: bool);
        #[qinvokable]
        fn leave(&self);
        #[qinvokable]
        fn resend(&self, guid: &QString);
        #[qinvokable]
        fn discard(&self, guid: &QString);
        #[qinvokable]
        fn bookmark(&self, messages: &QStringList, on: bool);
        /// Deletes messages in this app only, or brings them back.
        #[qinvokable]
        fn hide(&self, messages: &QStringList, hidden: bool);
        #[qinvokable]
        #[cxx_name = "askInfo"]
        fn ask_info(&self, message: &QString);
        /// The one-time code in a message, or nothing.
        #[qinvokable]
        #[cxx_name = "codeIn"]
        fn code_in(&self, text: &QString) -> QString;
        /// Copies a code while the window may be closed. `codeNotCopied` hands back the rest if
        /// that isn't possible.
        #[qinvokable]
        #[cxx_name = "copyCode"]
        fn copy_code(&self, code: &QString, chat: &QString, token: &QString);
        #[qinvokable]
        #[cxx_name = "findRecipients"]
        fn find_recipients(&self, text: &QString);
        #[qinvokable]
        fn forward(&self, messages: &QStringList, chat: &QString);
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
        #[qinvokable]
        #[cxx_name = "allowApplets"]
        fn allow_applets(&self, on: bool);
        #[qinvokable]
        #[cxx_name = "chooseColors"]
        fn choose_colors(self: Pin<&mut Self>, scheme: &QString);
        #[qinvokable]
        #[cxx_name = "chooseQuitOnClose"]
        fn choose_quit_on_close(&self, on: bool);
        /// `startAtLogin` follows once the desktop has agreed.
        #[qinvokable]
        #[cxx_name = "chooseStartAtLogin"]
        fn choose_start_at_login(&self, on: bool);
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
    bookmarks: i32,
    choose_service: bool,
    sms: bool,
    search_limit: QString,
    has_tray: bool,
    private_api: bool,
    can_edit: bool,
    is_group: bool,
    is_new: bool,
    chat_was: QString,
    people: QString,
    typing: bool,
    applets: bool,
    colors: QString,
    quit_on_close: bool,
    start_at_login: bool,
}

fn send(command: Command) {
    if let Ok(engine) = hub::engine() {
        engine.send(command);
    }
}

fn strings(list: &QStringList) -> Vec<String> {
    list.iter().map(QString::to_string).collect()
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
        self.as_mut().set_colors(qobject::chosen_colors());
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
                    let (draft, choose) = (c.draft.clone(), c.choose_service);
                    let (was, people) = (c.was.clone(), c.people.clone());
                    let (is_group, is_new, typing) = (c.is_group, c.is_new, c.typing);
                    thread.queue(move |mut this| {
                        if this.chat().to_string() != guid {
                            this.as_mut().set_sms(false);
                        }
                        this.as_mut().set_choose_service(choose);
                        this.as_mut().set_is_group(is_group);
                        this.as_mut().set_is_new(is_new);
                        this.as_mut().set_people(people.as_str().into());
                        this.as_mut().set_typing(typing);
                        this.as_mut().set_chat_was(was.as_str().into());
                        this.as_mut().set_draft(draft.as_str().into());
                        this.as_mut().set_chat(guid.as_str().into());
                        this.as_mut().set_chat_title(title.as_str().into());
                        this.as_mut().set_loading(loading);
                        this.as_mut().set_has_older(older);
                    })
                }
                UiEvent::PrivateApi(p) => {
                    let p = *p;
                    thread.queue(move |mut this| {
                        this.as_mut().set_private_api(p.there);
                        this.as_mut().set_can_edit(p.edits);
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
                        this.as_mut().set_bookmarks(c.bookmarks as i32);
                    })
                }
                UiEvent::SearchLimit(why) => {
                    let why = why.clone();
                    thread.queue(move |this| this.set_search_limit(why.as_str().into()))
                }
                UiEvent::Compose { text, files } => {
                    let text = text.clone();
                    let files: Vec<String> = files
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    thread.queue(move |this| {
                        let mut urls = QStringList::default();
                        for path in &files {
                            let url = QUrl::from_local_file(&path.as_str().into());
                            urls.append(url.to_qstring());
                        }
                        this.compose(text.as_str().into(), urls);
                    })
                }
                UiEvent::Info(lines) => {
                    let lines = lines.clone();
                    thread.queue(move |this| this.message_info(lines.as_str().into()))
                }
                UiEvent::Notice(text) => {
                    let text = text.clone();
                    thread.queue(move |this| this.notice(text.as_str().into()))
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
                            n.code.as_str().into(),
                            n.can_reply,
                        );
                    })
                }
                UiEvent::Dismiss(chat) => {
                    let chat = chat.clone();
                    thread.queue(move |this| this.dismiss(chat.as_str().into()))
                }
                UiEvent::Applets(chats) => {
                    let on = chats.is_some();
                    thread.queue(move |this| this.set_applets(on))
                }
                UiEvent::Settings(s) => {
                    let s = *s;
                    thread.queue(move |mut this| {
                        this.as_mut().set_quit_on_close(s.quit_on_close);
                        this.as_mut().set_start_at_login(s.start_at_login);
                    })
                }
                UiEvent::Chats(_) | UiEvent::Recipients(..) => Ok(()),
            };
        });
        let thread = self.qt_thread();
        hub::on_desktop(move |what| {
            _ = thread.queue(move |this| match what {
                Desktop::Show(token) => this.raise(token.as_str().into()),
                Desktop::Toggle(token) => this.toggle(token.as_str().into()),
                Desktop::Open { chat, token } => {
                    this.open_requested(chat.as_str().into(), token.as_str().into());
                }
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
            "bookmarks" => View::Bookmarks,
            _ => View::Messages,
        };
        send(Command::View { view, unread });
    }

    fn send_message(
        &self,
        chat: &QString,
        text: &QString,
        file_urls: &QStringList,
        reply_to: &QString,
    ) {
        let path = |url: &QString| QUrl::from(url).to_local_file();
        send(Command::Send {
            chat: chat.to_string(),
            text: text.to_string(),
            files: file_urls
                .iter()
                .filter_map(path)
                .map(|p| p.to_string().into())
                .collect(),
            sms: *self.sms(),
            reply_to: reply_to.to_string(),
        });
    }

    fn new_group(&self, addresses: &QStringList) {
        send(Command::NewGroup(strings(addresses)));
    }

    fn react(&self, message: &QString, reaction: &QString) {
        send(Command::Act(Act::React {
            chat: self.chat().to_string(),
            message: message.to_string(),
            reaction: reaction.to_string(),
        }));
    }

    fn edit(&self, message: &QString, text: &QString) {
        send(Command::Act(Act::Edit {
            message: message.to_string(),
            text: text.to_string(),
        }));
    }

    fn unsend(&self, message: &QString) {
        send(Command::Act(Act::Unsend {
            message: message.to_string(),
        }));
    }

    fn tell_typing(&self, on: bool) {
        send(Command::Typing(on));
    }

    fn rename(&self, name: &QString) {
        send(Command::Act(Act::Rename {
            chat: self.chat().to_string(),
            name: name.to_string(),
        }));
    }

    fn change_person(&self, address: &QString, add: bool) {
        send(Command::Act(Act::Person {
            chat: self.chat().to_string(),
            address: address.to_string(),
            add,
        }));
    }

    fn leave(&self) {
        send(Command::Act(Act::Leave {
            chat: self.chat().to_string(),
        }));
    }

    fn resend(&self, guid: &QString) {
        send(Command::Resend {
            guid: guid.to_string(),
            sms: *self.sms(),
        });
    }

    fn discard(&self, guid: &QString) {
        send(Command::Discard(guid.to_string()));
    }

    fn bookmark(&self, messages: &QStringList, on: bool) {
        send(Command::Bookmark {
            messages: strings(messages),
            on,
        });
    }

    fn hide(&self, messages: &QStringList, hidden: bool) {
        send(Command::Hide {
            messages: strings(messages),
            hidden,
        });
    }

    fn ask_info(&self, message: &QString) {
        send(Command::Info(message.to_string()));
    }

    fn code_in(&self, text: &QString) -> QString {
        QString::from(codes::find(&text.to_string()).unwrap_or_default())
    }

    fn copy_code(&self, code: &QString, chat: &QString, token: &QString) {
        let (chat, token, thread) = (chat.to_string(), token.to_string(), self.qt_thread());
        clipboard::copy(code.to_string(), move || {
            _ = thread.queue(move |this| {
                this.code_not_copied(chat.as_str().into(), token.as_str().into());
            });
        });
    }

    fn find_recipients(&self, text: &QString) {
        send(Command::Recipients(text.to_string()));
    }

    fn forward(&self, messages: &QStringList, chat: &QString) {
        send(Command::Forward {
            messages: strings(messages),
            to: chat.to_string(),
        });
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

    fn allow_applets(&self, on: bool) {
        send(Command::AllowApplets(on));
    }

    fn choose_colors(self: Pin<&mut Self>, scheme: &QString) {
        qobject::choose_colors(scheme);
        self.set_colors(qobject::chosen_colors());
    }

    fn choose_quit_on_close(&self, on: bool) {
        send(Command::QuitOnClose(on));
    }

    fn choose_start_at_login(&self, on: bool) {
        send(Command::StartAtLogin(on));
    }

    fn set_active(&self, active: bool) {
        send(Command::Active(active));
    }
}
