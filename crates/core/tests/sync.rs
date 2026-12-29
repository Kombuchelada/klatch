//! The engine against a server that misbehaves the way real ones do.

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use klatch_core::{
    config::Paths,
    engine::{Command, Conversation, Handle, Phase, UiEvent, View, spawn},
    rows::MessageRow,
};
use klatch_fake_server::{PASSWORD, Sending, Server};
use serde_json::json;

const CHAT: &str = "any;-;+15550100001";
const ANA: &str = "+15550100001";

struct App {
    engine: Handle,
    events: Receiver<UiEvent>,
    _dir: tempfile::TempDir,
}

impl App {
    fn sign_in(server: &Server, password: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            config: dir.path().join("config.toml"),
            database: dir.path().join("messages.db"),
            cache: dir.path().to_owned(),
        };
        let (tx, events) = channel();
        let engine = spawn(paths, move |e| _ = tx.send(e));
        engine.send(Command::SignIn {
            server: server.url.clone(),
            password: password.into(),
            remember: false,
        });
        Self {
            engine,
            events,
            _dir: dir,
        }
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
    assert!(files[0].ends_with("Cabin.pdf") && files[0].starts_with(app._dir.path()));
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"%PDF-1.4");
    assert!(server.sent().is_empty());
}
