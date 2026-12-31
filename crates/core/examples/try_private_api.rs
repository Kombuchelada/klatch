//! Tries what needs the Private API against a real server, the way the app does it. It sends a
//! few real messages, to the one person given and nobody else:
//!
//!     cargo run -p klatch-core --example try_private_api -- SERVER PASSWORD-FILE ADDRESS
//!
//! `ADDRESS` is a phone number like +15550100001 or an email address you already have a chat
//! with. Let them know first. Nothing of what they wrote is printed.
//!
//! With two or more addresses it starts a group with them and tries what there is for groups.
//! Taking somebody out, adding them again and leaving need at least three: Messages doesn't allow
//! it in a smaller group. If you already have a group with exactly these people, their devices
//! may show all of this in that one. A name can't be taken away again through the server, so the
//! group only gets one with TRY_NAME=1.

use std::{
    process::ExitCode,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use klatch_core::{
    api::Act,
    config::Paths,
    engine::{Command, Conversation, Handle, Phase, UiEvent, spawn},
    rows::MessageRow,
};

struct App {
    engine: Handle,
    events: Receiver<UiEvent>,
    failed: bool,
}

impl App {
    /// Waits for something to happen, and says how that went.
    fn step<T>(&mut self, what: &str, pick: impl Fn(&UiEvent) -> Option<T>) -> Option<T> {
        let started = Instant::now();
        let mut why = "nothing happened for 75 seconds".to_owned();
        while let Some(left) = Duration::from_secs(75).checked_sub(started.elapsed()) {
            let Ok(event) = self.events.recv_timeout(left) else {
                break;
            };
            if let Some(found) = pick(&event) {
                println!("ok      {what} ({:.1} s)", started.elapsed().as_secs_f32());
                return Some(found);
            }
            if let UiEvent::Notice(notice) = event {
                why = notice;
                break;
            }
        }
        println!("FAILED  {what}: {why}");
        self.failed = true;
        None
    }

    fn row(&mut self, what: &str, ready: impl Fn(&MessageRow) -> bool) -> Option<MessageRow> {
        self.step(what, |e| match e {
            UiEvent::Conversation(c) => c.rows.iter().find(|r| ready(r)).cloned(),
            _ => None,
        })
    }

    fn act(&self, act: Act) {
        self.engine.send(Command::Act(act));
    }

    fn send(&mut self, chat: &str, text: &str, reply_to: &str) -> Option<MessageRow> {
        self.engine.send(Command::Send {
            chat: chat.into(),
            text: text.into(),
            files: vec![],
            sms: false,
            reply_to: reply_to.into(),
        });
        let what = if reply_to.is_empty() {
            "a message"
        } else {
            "a reply"
        };
        let row = self.row(what, |r| {
            r.from_me
                && r.text == text
                && !r.pending
                && r.reply_to.is_empty() == reply_to.is_empty()
        })?;
        if row.failed {
            println!("FAILED  it says: {} {}", row.status, row.error);
            self.failed = true;
            return None;
        }
        Some(row)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, password, addresses @ ..] = args.as_slice() else {
        eprintln!("Usage: try_private_api SERVER PASSWORD-FILE ADDRESS...");
        return ExitCode::FAILURE;
    };
    if addresses.is_empty() {
        eprintln!("Whom may it write to?");
        return ExitCode::FAILURE;
    }
    let password = std::fs::read_to_string(password).expect("a password file");
    let dir = std::env::temp_dir().join(format!("klatch-try-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder for the copy of the messages");
    let failed = run(server, password.trim(), addresses, &dir);
    _ = std::fs::remove_dir_all(&dir);
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run(server: &str, password: &str, addresses: &[String], dir: &std::path::Path) -> bool {
    let (tx, events) = channel();
    let paths = Paths {
        config: dir.join("config.toml"),
        database: dir.join("messages.db"),
        cache: dir.to_owned(),
        autostart: dir.join("autostart.desktop"),
    };
    let mut app = App {
        engine: spawn(paths, move |e| _ = tx.send(e)),
        events,
        failed: false,
    };
    app.engine.send(Command::SignIn {
        server: server.into(),
        password: password.into(),
        remember: false,
    });
    let edits = app.step("the server has the Private API", |e| match e {
        UiEvent::PrivateApi(p) => p.there.then_some(p.edits),
        _ => None,
    });
    app.step("signed in and up to date", |e| match e {
        UiEvent::Status(s) => (s.phase == Phase::Online).then_some(()),
        _ => None,
    });
    if app.failed {
        return true;
    }
    match addresses {
        [address] => one_person(&mut app, address, edits),
        _ => group(&mut app, addresses),
    }
    app.failed
}

fn group(app: &mut App, addresses: &[String]) {
    app.engine.send(Command::NewGroup(addresses.to_vec()));
    let Some(new) = app.step("a new group, not created yet", |e| match e {
        UiEvent::Conversation(c) => (c.is_new && c.is_group).then(|| c.guid.clone()),
        _ => None,
    }) else {
        return;
    };
    let run = std::process::id();
    let text = format!("Klatch test {run}: a new group. Please ignore this and what follows");
    app.engine.send(Command::Send {
        chat: new.clone(),
        text: text.clone(),
        files: vec![],
        sms: false,
        reply_to: String::new(),
    });
    let Some((chat, first)) = app.step("the first message creates it", |e| match e {
        UiEvent::Conversation(c) if c.guid != new && c.is_group && !c.is_new => c
            .rows
            .iter()
            .find(|r| r.from_me && r.text == text && !r.pending && !r.failed)
            .map(|r| (c.guid.clone(), r.guid.clone())),
        _ => None,
    }) else {
        return;
    };
    let named = |app: &mut App, what: &str, name: &str| {
        app.act(Act::Rename {
            chat: chat.clone(),
            name: name.into(),
        });
        app.step(what, |e| match e {
            UiEvent::Conversation(c) => (c.guid == chat && c.title == name).then_some(()),
            _ => None,
        });
    };
    app.act(Act::React {
        chat: chat.clone(),
        message: first.clone(),
        reaction: "like".into(),
    });
    app.row("a reaction", |r| r.guid == first && r.my_reaction == "like");
    app.send(&chat, &format!("Klatch test {run}: a second message"), "");
    app.send(&chat, &format!("Klatch test {run}: a reply"), &first);
    if std::env::var_os("TRY_NAME").is_some() {
        named(app, "a name", &format!("Klatch test {run}"));
    } else {
        println!("skipped naming it, without TRY_NAME");
    }
    let [.., last] = addresses else { return };
    if addresses.len() < 3 {
        println!("skipped taking somebody out, adding them and leaving: that needs three people");
        return;
    }
    for (add, what) in [(false, "taking somebody out"), (true, "adding them again")] {
        app.act(Act::Person {
            chat: chat.clone(),
            address: last.clone(),
            add,
        });
        app.step(what, |e| match e {
            UiEvent::Conversation(c) => {
                (c.guid == chat && c.people.contains(last.as_str()) == add).then_some(())
            }
            _ => None,
        });
    }
    app.act(Act::Leave { chat: chat.clone() });
    app.row("leaving", |r| {
        r.is_event && r.text == "You left the conversation"
    });
}

fn one_person(app: &mut App, address: &str, edits: Option<bool>) {
    // Only a chat that exists, and only the one with exactly this person.
    let ending = format!(";-;{address}");
    app.engine.send(Command::Search(String::new()));
    let Some(chat) = app.step("the chat", |e| match e {
        UiEvent::Chats(rows) => rows
            .iter()
            .find(|r| r.guid.ends_with(&ending))
            .map(|r| r.guid.clone()),
        _ => None,
    }) else {
        return;
    };
    app.engine.send(Command::OpenChat(chat.clone()));
    app.step("the conversation", |e| match e {
        UiEvent::Conversation(Conversation { guid, loading, .. }) => {
            (*guid == chat && !loading).then_some(())
        }
        _ => None,
    });
    // Both of these only show on the other side.
    app.engine.send(Command::Typing(true));
    std::thread::sleep(Duration::from_secs(4));

    // Every run has its own texts, so that it can't mistake an earlier one for its own.
    let run = std::process::id();
    let Some(first) = app.send(
        &chat,
        &format!("Klatch test {run}: this mesage gets edited"),
        "",
    ) else {
        return;
    };
    let guid = first.guid;
    // Set TRY_EDIT for a server whose helper you replaced with a newer one.
    if edits == Some(true) || std::env::var_os("TRY_EDIT").is_some() {
        app.act(Act::Edit {
            message: guid.clone(),
            text: format!("Klatch test {run}: this message was edited"),
        });
        app.row("the edit", |r| {
            r.guid == guid && r.text.ends_with("was edited")
        });
    } else {
        println!("skipped the edit, because this server's helper would crash Messages");
    }
    for (reaction, what) in [("love", "a reaction"), ("-love", "taking it back")] {
        app.act(Act::React {
            chat: chat.clone(),
            message: guid.clone(),
            reaction: reaction.into(),
        });
        let there = !reaction.starts_with('-');
        app.row(what, |r| {
            r.guid == guid && (r.my_reaction == "love") == there
        });
    }
    if let Some(reply) = app.send(
        &chat,
        &format!("Klatch test {run}: a reply that gets unsent"),
        &guid,
    ) {
        app.act(Act::Unsend {
            message: reply.guid.clone(),
        });
        app.row("unsending it", |r| r.guid == reply.guid && r.is_event);
    }
}
