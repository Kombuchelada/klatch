//! The engine against a server that misbehaves the way real ones do.

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use kbubbles_core::{
    config::Paths,
    engine::{Command, Conversation, Handle, Phase, UiEvent, spawn},
};
use kbubbles_fake_server::{PASSWORD, Server};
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

    // The promise that this version only reads: nothing else was ever asked of the server.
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
