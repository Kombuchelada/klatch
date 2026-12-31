//! The engine against a server that misbehaves the way real ones do.

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use klatch_core::{
    api::Act,
    config::Paths,
    engine::{Ask, Command, Conversation, Handle, Phase, UiEvent, View, spawn},
    rows::MessageRow,
};
use klatch_fake_server::{PASSWORD, Sending, Server};
use serde_json::json;

const CHAT: &str = "any;-;+15550100001";
const ANA: &str = "+15550100001";

struct App {
    engine: Handle,
    events: Receiver<UiEvent>,
    dir: tempfile::TempDir,
}

impl App {
    fn sign_in(server: &Server, password: &str) -> Self {
        let app = Self::open(tempfile::tempdir().unwrap());
        app.engine.send(Command::SignIn {
            server: server.url.clone(),
            password: password.into(),
            remember: false,
        });
        app
    }

    fn open(dir: tempfile::TempDir) -> Self {
        let paths = Paths {
            config: dir.path().join("config.toml"),
            database: dir.path().join("messages.db"),
            cache: dir.path().to_owned(),
            autostart: dir.path().join("autostart/klatch.desktop"),
        };
        let (tx, events) = channel();
        Self {
            engine: spawn(paths, move |e| _ = tx.send(e)),
            events,
            dir,
        }
    }

    /// Another start of the app, with this one's settings.
    fn next_start(&self) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            self.dir.path().join("config.toml"),
            dir.path().join("config.toml"),
        )
        .unwrap();
        let next = Self::open(dir);
        next.engine.send(Command::Start);
        next
    }

    fn wait<T>(&self, what: &str, mut pick: impl FnMut(UiEvent) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("never saw: {what}"));
            if let Some(found) = pick(event) {
                return found;
            }
        }
    }

    fn wait_for(&self, phase: Phase) -> String {
        self.wait(&format!("{phase:?}"), |e| match e {
            UiEvent::Status(s) if s.phase == phase => Some(s.detail),
            _ => None,
        })
    }

    fn wait_for_conversation(
        &self,
        what: &str,
        ready: impl Fn(&Conversation) -> bool,
    ) -> Vec<String> {
        self.wait(what, |e| match e {
            UiEvent::Conversation(c) if !c.loading && ready(&c) => Some(c),
            _ => None,
        })
        .rows
        .into_iter()
        .rev()
        .map(|r| r.text)
        .collect()
    }
}

fn numbered(range: std::ops::Range<i64>) -> Vec<String> {
    range.map(|i| format!("message {i}")).collect()
}

fn add(server: &Server, i: i64) -> serde_json::Value {
    // Threes share a timestamp, so some page boundaries split messages with equal dates.
    let date = 1_700_000_000_000 + i / 3 * 60_000;
    server.add_message(
        CHAT,
        &format!("m{i}"),
        Some(ANA),
        date,
        &format!("message {i}"),
        json!({}),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_missed_or_repeated_across_a_dropped_connection() {
    let server = Server::start("127.0.0.1:0").await;
    server.add_chat(CHAT, "", &[ANA]);
    (0..1200).for_each(|i| _ = add(&server, i));
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    app.engine.send(Command::OpenChat(CHAT.into()));
    assert_eq!(
        app.wait_for_conversation("the newest page", |c| c.rows.len() == 50),
        numbered(1150..1200)
    );

    // One arrives live, then more than a catch-up page's worth while disconnected.
    server.emit("new-message", add(&server, 1200));
    app.wait_for_conversation("the live message", |c| c.rows[0].text == "message 1200");
    server.set_offline(true);
    app.wait_for(Phase::Offline);
    (1201..1901).for_each(|i| _ = add(&server, i));
    server.set_offline(false);
    app.engine.send(Command::Retry);
    app.wait_for(Phase::Online);

    // Scroll to the very beginning, past what the first sync stored.
    let mut have = 0;
    let all = loop {
        app.engine.send(Command::LoadOlder);
        let c = app.wait("an older page", |e| match e {
            UiEvent::Conversation(c) if !c.loading && (c.rows.len() > have || !c.has_older) => {
                Some(c)
            }
            _ => None,
        });
        have = c.rows.len();
        if !c.has_older {
            break c.rows.into_iter().rev().map(|r| r.text).collect::<Vec<_>>();
        }
    };
    let mut sorted = all.clone();
    sorted.sort_by_key(|t| t.trim_start_matches("message ").parse::<i64>().unwrap());
    assert_eq!(sorted, numbered(0..1901));

    // Reading only reads: above all, the server is never told that something was read.
    let allowed = [
        "GET /api/v1/contact",
        "GET /api/v1/server/info",
        "GET /socket.io/",
        "POST /api/v1/chat/query",
        "POST /api/v1/message/query",
    ];
    assert_eq!(
        server
            .requests()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        allowed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_is_tried_once() {
    let server = Server::start("127.0.0.1:0").await;
    let app = App::sign_in(&server, "wrong");
    let detail = app.wait_for(Phase::NeedsSignIn);
    assert!(
        !detail.is_empty() && !detail.contains("wrong"),
        "must explain without leaking: {detail}"
    );
    // Longer than the first two reconnect delays. The real server blocks repeated attempts.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(server.refused(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn searching_finds_old_messages_and_opens_them() {
    let server = Server::start("127.0.0.1:0").await;
    server.add_chat(CHAT, "", &[ANA]);
    // Further back than the first sync goes, with a page boundary inside equal timestamps.
    let date = 1_600_000_000_000;
    let text = "After forty minutes of waiting, meet me at the café <b>in</b> New York";
    server.add_message(CHAT, "old", Some(ANA), date, text, json!({}));
    (0..2300).for_each(|i| _ = add(&server, i));
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);

    app.engine.send(Command::Search("cafe yor".into()));
    let hit = app.wait("the old message", |e| match e {
        UiEvent::Chats(rows) => rows.into_iter().find(|r| !r.message.is_empty()),
        _ => None,
    });
    assert_eq!((hit.guid.as_str(), hit.message.as_str()), (CHAT, "old"));
    // The list is narrow, so the match comes early.
    let shown = "…meet me at the <b>café</b> &lt;b&gt;in";
    assert!(hit.html.starts_with(shown), "{}", hit.html);

    app.engine.send(Command::OpenMessage {
        chat: hit.guid,
        message: hit.message,
    });
    let mut shown = Vec::new();
    app.wait("the jump to it", |e| match e {
        UiEvent::Conversation(c) => {
            shown = c.rows;
            None
        }
        UiEvent::Jump(guid) => {
            assert!(shown.iter().any(|r| r.guid == guid));
            Some(())
        }
        _ => None,
    });
    assert_eq!(shown.len(), 2301);
}

fn minutes_ago(minutes: i64) -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_millis() as i64 - minutes * 60_000
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_is_sent_once_and_in_order() {
    let server = Server::start("127.0.0.1:0").await;
    server.add_chat(CHAT, "", &[ANA]);
    server.add_message(CHAT, "m0", Some(ANA), minutes_ago(9), "hi", json!({}));
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    app.engine.send(Command::OpenChat(CHAT.into()));
    let send = |text: &str, files| {
        app.engine.send(Command::Send {
            chat: CHAT.into(),
            text: text.into(),
            files,
            sms: false,
            reply_to: String::new(),
        });
    };
    let sent = || -> Vec<String> { server.sent().into_iter().map(|s| s.content).collect() };
    // My messages, oldest first, once `count` of them have settled.
    let settled = |count: usize| -> Vec<MessageRow> {
        app.wait(&format!("{count} settled messages"), |e| match e {
            UiEvent::Conversation(c) => {
                let mine: Vec<_> = c.rows.into_iter().rev().filter(|r| r.from_me).collect();
                (mine.len() == count && mine.iter().all(|r| !r.pending)).then_some(mine)
            }
            _ => None,
        })
    };

    // Written faster than they can be sent.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a note.txt");
    std::fs::write(&file, "remember the milk").unwrap();
    send("one", vec![file]);
    send("two", vec![]);
    let rows = settled(3);
    assert_eq!(sent(), ["a note.txt", "one", "two"]);
    assert!(rows.iter().all(|r| !r.failed), "{rows:?}");

    // Without an answer it may still have been sent, so it must not go out again by itself.
    server.set_sending(Sending::NoAnswer);
    send("three", vec![]);
    let rows = settled(4);
    assert!(rows[3].failed && rows[3].can_retry);
    server.set_offline(true);
    app.wait_for(Phase::Offline);
    let late = server.add_message(CHAT, "m3", None, minutes_ago(0), "three", json!({}));
    assert_eq!(sent().len(), 4);
    server.set_offline(false);
    app.engine.send(Command::Retry);
    app.wait("the late message settling it", |e| match e {
        UiEvent::Conversation(c) => (c.rows[0].guid == late["guid"]
            && c.rows.iter().filter(|r| r.text == "three").count() == 1)
            .then_some(()),
        _ => None,
    });
    app.wait_for(Phase::Online);

    // Asking for another try sends it again.
    server.set_sending(Sending::Rejected);
    send("four", vec![]);
    let rows = settled(5);
    assert!(rows[4].failed);
    server.set_sending(Sending::Works);
    app.engine.send(Command::Resend {
        guid: rows[4].guid.clone(),
        sms: false,
    });
    let rows = settled(6);
    assert!(rows[5].text == "four" && !rows[5].failed);
    assert_eq!(
        sent(),
        ["a note.txt", "one", "two", "three", "four", "four"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_and_spam_stay_out_of_the_way() {
    let server = Server::start("127.0.0.1:0").await;
    let chats =
        ["friend", "muted", "quiet", "stranger", "spam"].map(|n| format!("any;-;{n}@example.com"));
    let [friend, muted, quiet, stranger, spam] = &chats;
    for (chat, level) in [
        (friend, 0),
        (muted, 0),
        (quiet, 0),
        (stranger, 1),
        (spam, 2),
    ] {
        let from = chat.trim_start_matches("any;-;");
        server.add_chat(chat, "", &[from]);
        server.set_filtered(chat, level);
        server.add_message(chat, chat, Some(from), minutes_ago(90), "hello", json!({}));
    }
    // Unread on the Mac since before this app was first started.
    for chat in [friend, muted, stranger, spam] {
        server.set_unread(chat, true);
    }

    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    app.engine.send(Command::Draft {
        chat: muted.clone(),
        text: "Dear".into(),
    });
    let lists = |view, unread, expected: &[&String]| {
        app.engine.send(Command::View { view, unread });
        app.wait(
            &format!("{expected:?} as {view:?}, unread {unread}"),
            |e| match e {
                UiEvent::Chats(rows) => {
                    let mut listed: Vec<_> = rows.iter().map(|r| &r.guid).collect();
                    listed.sort();
                    (listed == expected).then_some(())
                }
                _ => None,
            },
        );
    };
    lists(View::Unknown, false, &[stranger]);
    lists(View::Spam, false, &[spam]);
    lists(View::Drafts, false, &[muted]);
    lists(View::Messages, true, &[friend, muted]);
    lists(View::Unknown, true, &[stranger]);
    // Only what is listed gets marked.
    app.engine.send(Command::MarkAllRead);
    lists(View::Unknown, true, &[]);
    lists(View::Messages, true, &[friend, muted]);
    lists(View::Spam, true, &[spam]);
    lists(View::Messages, false, &[friend, muted, quiet]);

    app.engine.send(Command::Mute {
        chat: muted.clone(),
        muted: true,
    });
    let arrive = |chat: &str, id: &str, text: &str| {
        let from = chat.trim_start_matches("any;-;");
        let m = server.add_message(chat, id, Some(from), minutes_ago(2), text, json!({}));
        server.set_unread(id, true);
        server.emit("new-message", m.clone());
        m
    };
    arrive(stranger, "n1", "You won");
    arrive(spam, "n2", "Your code is 482913");
    arrive(muted, "n3", "psst");
    let lunch = arrive(friend, "n4", "<b>Lunch?</b>");
    server.emit("new-message", lunch);
    // The one thing worth hearing from a stranger.
    arrive(stranger, "n6", "Your code is 482913");
    arrive(friend, "n5", "12:30");
    let mut heard: Vec<(String, String, bool)> = Vec::new();
    while heard.last().is_none_or(|(b, ..)| b != "12:30") {
        heard.push(app.wait("a notification", |e| match e {
            UiEvent::Notify(n) => Some((n.body, n.code, n.can_reply)),
            _ => None,
        }));
    }
    let expected = [
        ("&lt;b&gt;Lunch?&lt;/b&gt;", "", true),
        ("Your code is 482913", "482913", false),
        ("12:30", "", true),
    ];
    assert_eq!(heard, expected.map(|(b, c, r)| (b.into(), c.into(), r)));

    // Read on the phone while this app was offline.
    server.set_offline(true);
    app.wait_for(Phase::Offline);
    for m in [friend, "n4", "n5"] {
        server.set_unread(m, false);
    }
    server.set_offline(false);
    app.engine.send(Command::Retry);
    let read = app.wait("the notification going away", |e| match e {
        UiEvent::Dismiss(chat) => Some(chat),
        _ => None,
    });
    assert_eq!(&read, friend);
}

#[tokio::test(flavor = "multi_thread")]
async fn applets_reach_friends_only_and_only_while_allowed() {
    let server = Server::start("127.0.0.1:0").await;
    let chats = ["friend", "stranger", "spam"].map(|n| format!("any;-;{n}@example.com"));
    let [friend, stranger, spam] = &chats;
    for (chat, level) in [(friend, 0), (stranger, 1), (spam, 2)] {
        let from = chat.trim_start_matches("any;-;");
        server.add_chat(chat, "", &[from]);
        server.set_filtered(chat, level);
        server.add_message(chat, chat, Some(from), minutes_ago(9), "hello", json!({}));
        server.set_unread(chat, true);
    }
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    let ask = |chat: &String, ask| {
        let chat = chat.clone();
        app.engine.send(Command::Applet { chat, ask });
    };
    let reply = |chat, text: &str| ask(chat, Ask::Reply(text.into()));
    // The chats applets know about, with how much is unread in each.
    let told = |app: &App, expected: Option<Vec<(String, i64)>>| {
        app.wait(&format!("applets told {expected:?}"), |e| match e {
            UiEvent::Applets(chats) => {
                let chats: Option<Vec<_>> =
                    chats.map(|c| c.into_iter().map(|c| (c.guid, c.unread)).collect());
                (chats == expected).then_some(())
            }
            _ => None,
        });
    };
    let sent = || -> Vec<String> { server.sent().into_iter().map(|s| s.content).collect() };

    reply(friend, "too early");
    app.engine.send(Command::AllowApplets(true));
    told(&app, Some(vec![(friend.clone(), 1)]));

    app.engine.send(Command::Draft {
        chat: friend.clone(),
        text: "Dear".into(),
    });
    reply(stranger, "who is this?");
    reply(spam, "stop");
    reply(friend, " ");
    reply(friend, "hi");
    ask(friend, Ask::MarkRead);
    told(&app, Some(vec![(friend.clone(), 0)]));
    eventually("the reply", || sent() == ["hi"]).await;
    app.engine.send(Command::OpenChat(friend.clone()));
    app.wait("what was being written", |e| match e {
        UiEvent::Conversation(c) => (c.guid == *friend && c.draft == "Dear").then_some(()),
        _ => None,
    });

    // Still allowed the next time the app starts.
    let next = app.next_start();
    next.wait("applets allowed again", |e| match e {
        UiEvent::Applets(chats) => chats,
        _ => None,
    });

    app.engine.send(Command::AllowApplets(false));
    told(&app, None);
    reply(friend, "too late");
    app.engine.send(Command::Send {
        chat: friend.clone(),
        text: "bye".into(),
        files: vec![],
        sms: false,
        reply_to: String::new(),
    });
    eventually("the last message", || sent().len() > 1).await;
    assert_eq!(sent(), ["hi", "bye"]);
}

#[test]
fn settings_last_and_follow_the_desktops_own() {
    let app = App::open(tempfile::tempdir().unwrap());
    let entry = app.dir.path().join("autostart/klatch.desktop");
    // Whether closing quits, and whether the app starts at login.
    let told = |app: &App, expected: (bool, bool)| {
        app.wait(&format!("settings told {expected:?}"), |e| match e {
            UiEvent::Settings(s) => ((s.quit_on_close, s.start_at_login) == expected).then_some(()),
            _ => None,
        });
    };
    app.engine.send(Command::Start);
    told(&app, (false, false));

    // One doesn't undo another.
    app.engine.send(Command::QuitOnClose(true));
    app.engine.send(Command::AllowApplets(true));
    app.engine.send(Command::StartAtLogin(true));
    told(&app, (true, true));
    let text = std::fs::read_to_string(&entry).unwrap();
    assert!(text.contains("\" --background\n"), "{text}");
    told(&app.next_start(), (true, false));

    // Turned off in the desktop's settings, which leave the file where it is.
    std::fs::write(&entry, format!("{text}Hidden=true\n")).unwrap();
    app.engine.send(Command::Start);
    told(&app, (true, false));
    app.engine.send(Command::StartAtLogin(true));
    told(&app, (true, true));
    app.engine.send(Command::StartAtLogin(false));
    told(&app, (true, false));
    assert!(!entry.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_message_reaches_the_right_person_once() {
    let server = Server::start("127.0.0.1:0").await;
    server.add_chat(CHAT, "", &[ANA]);
    server.add_message(CHAT, "m0", Some(ANA), minutes_ago(9), "hi", json!({}));
    // The last ten digits of one number are a valid number elsewhere.
    for (name, phone) in [
        ("Ana", "(555) 010-0001"),
        ("Dana", "(212) 555-0177"),
        ("Dan in London", "+44 20 7946 0958"),
        ("Dan's old number", "555-0199"),
    ] {
        server.add_contact(name, phone);
    }
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    let recipients = |query: &str| -> Vec<(String, String)> {
        app.engine.send(Command::Recipients(query.into()));
        app.wait("recipients", |e| match e {
            UiEvent::Recipients(q, rows) if q == query => {
                Some(rows.into_iter().map(|r| (r.title, r.guid)).collect())
            }
            _ => None,
        })
    };
    let row = |title: &str, guid: &str| (title.to_owned(), guid.to_owned());
    let dana = "any;-;+12125550177";
    assert_eq!(
        recipients("dan"),
        [
            row("Dan in London", "any;-;+442079460958"),
            row("Dana", dana)
        ]
    );
    assert_eq!(recipients("ana")[0], row("Ana", CHAT));
    assert_eq!(recipients("(212) 555-0177"), [row("Dana", dana)]);
    assert_eq!(
        recipients("212 555 0142"),
        [row("(212) 555-0142", "any;-;+12125550142")]
    );

    app.engine.send(Command::OpenChat(dana.into()));
    app.wait("a new chat", |e| match e {
        UiEvent::Conversation(c) => (c.choose_service && c.title == "Dana").then_some(()),
        _ => None,
    });
    for text in ["hello", "it's me"] {
        app.engine.send(Command::Send {
            chat: dana.into(),
            text: text.into(),
            files: vec![],
            sms: true,
            reply_to: String::new(),
        });
    }
    // The server takes two minutes to answer about the first one, but it has long arrived.
    app.wait("both messages settled", |e| match e {
        UiEvent::Conversation(c) => (c.rows.len() == 2
            && c.rows.iter().all(|r| !r.pending && !r.failed)
            && !c.choose_service)
            .then_some(()),
        _ => None,
    });
    let sent: Vec<_> = server
        .sent()
        .into_iter()
        .map(|s| (s.chat, s.content))
        .collect();
    assert_eq!(
        sent,
        [row("SMS;-;+12125550177", "hello"), row(dana, "it's me")]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_can_be_deleted_bookmarked_and_forwarded_here() {
    let server = Server::start("127.0.0.1:0").await;
    let other = "any;-;ben@example.com";
    server.add_chat(CHAT, "", &[ANA]);
    server.add_chat(other, "", &["ben@example.com"]);
    server.add_message(other, "b", None, minutes_ago(99), "hi", json!({}));
    server.add_file("f1", "application/pdf", b"%PDF-1.4".to_vec());
    let file = json!({"attachments": [
        {"guid": "f1", "mimeType": "application/pdf", "transferName": "../Cabin.pdf", "totalBytes": 8}]});
    server.add_message(CHAT, "m1", Some(ANA), minutes_ago(9), "cabin rental", file);
    server.add_message(
        CHAT,
        "m2",
        Some(ANA),
        minutes_ago(8),
        "cabin secret",
        json!({}),
    );
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    app.engine.send(Command::OpenChat(CHAT.into()));
    app.wait_for_conversation("both messages", |c| c.rows.len() == 2);

    let some = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    app.engine.send(Command::Bookmark {
        messages: some(&["m1", "m2"]),
        on: true,
    });
    app.engine.send(Command::Hide {
        messages: some(&["m2"]),
        hidden: true,
    });
    // It must not come back with the next copy from the server.
    server.set_offline(true);
    app.wait_for(Phase::Offline);
    server.set_offline(false);
    app.engine.send(Command::Retry);
    app.wait_for(Phase::Online);
    app.engine.send(Command::OpenChat(CHAT.into()));
    let texts = app.wait_for_conversation("the chat again", |_| true);
    assert_eq!(texts, ["cabin rental"]);
    let shown = |search: &str, view| -> Vec<(String, String)> {
        app.engine.send(Command::View {
            view: View::Drafts,
            unread: false,
        });
        app.engine.send(Command::Search("no such thing".into()));
        app.wait("an empty list", |e| match e {
            UiEvent::Chats(rows) => rows.is_empty().then_some(()),
            _ => None,
        });
        app.engine.send(Command::View {
            view,
            unread: false,
        });
        app.engine.send(Command::Search(search.into()));
        app.wait("a list", |e| match e {
            UiEvent::Chats(rows) if !rows.is_empty() => {
                Some(rows.into_iter().map(|r| (r.message, r.preview)).collect())
            }
            _ => None,
        })
    };
    let row = |message: &str, preview: &str| (message.to_owned(), preview.to_owned());
    assert_eq!(shown("", View::Bookmarks), [row("m1", "cabin rental")]);
    assert_eq!(
        shown("", View::Messages),
        [row("", "cabin rental"), row("", "You: hi")]
    );
    assert_eq!(shown("cabin", View::Messages), [row("m1", "cabin rental")]);

    app.engine.send(Command::Hide {
        messages: some(&["m2"]),
        hidden: false,
    });
    let texts = app.wait_for_conversation("it being back", |c| c.rows.len() == 2);
    assert_eq!(texts, ["cabin rental", "cabin secret"]);

    // Chosen in any order, forwarded in the order they were written, and only once asked to.
    app.engine.send(Command::Forward {
        messages: some(&["m2", "m1"]),
        to: other.into(),
    });
    let mut open = String::new();
    let (text, files) = app.wait("something to send", |e| match e {
        UiEvent::Conversation(c) => {
            open = c.guid;
            None
        }
        UiEvent::Compose { text, files } => Some((text, files)),
        _ => None,
    });
    assert_eq!(
        (open.as_str(), text.as_str()),
        (other, "cabin rental\ncabin secret")
    );
    assert!(files[0].ends_with("Cabin.pdf") && files[0].starts_with(app.dir.path()));
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"%PDF-1.4");
    assert!(server.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_private_api_is_used_when_it_is_there_and_only_then() {
    let server = Server::start("127.0.0.1:0").await;
    server.add_chat(CHAT, "", &[ANA]);
    server.add_message(CHAT, "m0", Some(ANA), minutes_ago(9), "hi", json!({}));
    server.add_message(CHAT, "m1", None, minutes_ago(8), "helo", json!({}));
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    app.engine.send(Command::OpenChat(CHAT.into()));
    app.wait_for_conversation("the chat", |c| c.rows.len() == 2);

    let react = |reaction: &str| {
        app.engine.send(Command::Act(Act::React {
            chat: CHAT.into(),
            message: "m0".into(),
            reaction: reaction.into(),
        }));
    };
    // Reading, typing and getting news without it asks for nothing, and trying says why not.
    app.engine.send(Command::Typing(true));
    let news = server.add_message(CHAT, "m2", Some(ANA), minutes_ago(7), "news", json!({}));
    server.emit("new-message", news);
    react("love");
    let why = app.wait("the reason", |e| match e {
        UiEvent::Notice(why) => Some(why),
        _ => None,
    });
    assert!(why.contains("Private API"), "{why}");
    assert!(server.acts().is_empty());

    // Coming back to the window notices that it is there now.
    server.set_private_api(true);
    app.engine.send(Command::Active(true));
    app.wait("the Private API", |e| {
        matches!(e, UiEvent::PrivateApi(p) if p.there && p.edits).then_some(())
    });
    let row = |what: &str, guid: &str, ready: &dyn Fn(&MessageRow) -> bool| {
        app.wait(what, |e| match e {
            UiEvent::Conversation(c) => c.rows.into_iter().find(|r| r.guid == guid && ready(r)),
            _ => None,
        })
    };
    react("love");
    row("my reaction", "m0", &|r| r.my_reaction == "love");
    react("-love");
    row("it taken back", "m0", &|r| {
        r.my_reaction.is_empty() && r.reactions.is_empty()
    });
    let edit = || {
        app.engine.send(Command::Act(Act::Edit {
            message: "m1".into(),
            text: "hello".into(),
        }));
    };
    server.set_sending(Sending::NoAnswer);
    edit();
    app.wait("that nothing was edited", |e| {
        matches!(e, UiEvent::Notice(_)).then_some(())
    });
    server.set_sending(Sending::Works);
    edit();
    row("the edit", "m1", &|r| r.text == "hello");
    app.engine.send(Command::Act(Act::Unsend {
        message: "m1".into(),
    }));
    row("it unsent", "m1", &|r| r.is_event);

    // The first part of what is sent is the reply.
    app.engine.send(Command::Send {
        chat: CHAT.into(),
        text: "yes".into(),
        files: vec![],
        sms: false,
        reply_to: "m0".into(),
    });
    row("the reply", "sent-1", &|r| r.reply_to == "hi");
    assert_eq!(server.sent()[0].reply_to, "m0");

    // Typing is said once however much is typed, and taken back.
    app.engine.send(Command::Typing(true));
    app.engine.send(Command::Typing(true));
    app.engine.send(Command::Typing(false));
    server.emit(
        "typing-indicator",
        json!({"display": true, "guid": format!("iMessage;-;{ANA}")}),
    );
    app.wait("their typing", |e| match e {
        UiEvent::Conversation(c) => c.typing.then_some(()),
        _ => None,
    });
    let news = server.add_message(CHAT, "m3", Some(ANA), minutes_ago(0), "ok", json!({}));
    server.emit("new-message", news);
    app.wait("the message ending it", |e| match e {
        UiEvent::Conversation(c) => (!c.typing && c.rows[0].text == "ok").then_some(()),
        _ => None,
    });
    let expected = [
        "love m0".to_owned(),
        "-love m0".into(),
        "edit m1 hello".into(),
        "edit m1 hello".into(),
        "unsend m1".into(),
        format!("typing {CHAT}"),
        format!("stopped typing {CHAT}"),
        format!("read {CHAT}"),
    ];
    eventually("every act, once", || {
        let mut acts = server.acts();
        // Requests about typing overtake each other here, and nothing depends on their order.
        acts.sort();
        let mut expected = expected.to_vec();
        expected.sort();
        acts == expected
    })
    .await;
}

async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_message_to_a_new_group_creates_it_once() {
    const BEN: &str = "+15550100002";
    let server = Server::start("127.0.0.1:0").await;
    server.set_private_api(true);
    server.add_chat(CHAT, "", &[ANA]);
    server.add_message(CHAT, "m0", Some(ANA), minutes_ago(9), "hi", json!({}));
    let app = App::sign_in(&server, PASSWORD);
    app.wait_for(Phase::Online);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("map.txt");
    std::fs::write(&file, "x").unwrap();
    let new_group = || {
        app.engine
            .send(Command::NewGroup(vec![ANA.into(), BEN.into()]));
        let c = app.wait("the empty group", |e| match e {
            UiEvent::Conversation(c) => c.is_new.then_some(c),
            _ => None,
        });
        assert!(c.is_group && c.rows.is_empty() && c.people.contains(BEN));
        c.guid
    };
    let send = |chat: String, files| {
        app.engine.send(Command::Send {
            chat,
            text: "dinner?".into(),
            files,
            sms: false,
            reply_to: String::new(),
        });
    };

    // It may have been created without an answer, so it isn't created again.
    server.set_sending(Sending::NoAnswer);
    let guid = new_group();
    send(guid, vec![]);
    let failed = app.wait("the missing answer", |e| match e {
        UiEvent::Conversation(c) => c.rows.into_iter().find(|r| r.failed),
        _ => None,
    });
    app.engine.send(Command::Discard(failed.guid));
    server.set_sending(Sending::Works);

    // A file can't start a group, so it follows.
    let guid = new_group();
    send(guid, vec![file]);
    let c = app.wait("the real group", |e| match e {
        UiEvent::Conversation(c) => {
            (!c.is_new && c.rows.len() == 2 && c.rows.iter().all(|r| !r.pending)).then_some(c)
        }
        _ => None,
    });
    assert_eq!(c.guid, "any;+;group1");
    let create = format!("create {ANA} {BEN} dinner?");
    assert_eq!(server.acts(), [create.clone(), create]);
    let sent = server.sent();
    assert_eq!(
        (sent.len(), sent[0].chat.as_str(), sent[0].content.as_str()),
        (1, "any;+;group1", "map.txt")
    );

    let guid = c.guid;
    app.engine.send(Command::Act(Act::Rename {
        chat: guid.clone(),
        name: "Dinner".into(),
    }));
    app.engine.send(Command::Act(Act::Person {
        chat: guid,
        address: ANA.into(),
        add: false,
    }));
    app.wait("the new name and the one person left", |e| match e {
        UiEvent::Conversation(c) => (c.title == "Dinner" && !c.people.contains(ANA)).then_some(()),
        _ => None,
    });
}
