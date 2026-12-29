# KBubbles

A placeholder name for a native Plasma client for your own [BlueBubbles](https://bluebubbles.app)
server. The interface is Kirigami/QML; everything behind it is Rust. It is not affiliated with
the BlueBubbles project.

**This is a read-only prototype.** It shows chats, history, pictures and live messages. It can't
send, and it never tells the server that something was read: unread counts are local.

![A conversation](docs/light.png)

## Running

    sudo apt install qt6-declarative-dev libkirigami-dev \
        qml6-module-org-kde-kirigamiaddons-components qml6-module-org-kde-kirigamiaddons-delegates
    scripts/demo      # invented conversations, nothing real touched
    scripts/install   # builds a release into ~/.local

The password is kept in the system keyring. Messages are cached in `~/.local/share/kbubbles`,
pictures in `~/.cache/kbubbles`.

## Layout

- `crates/core`: server API, sync, SQLite, and turning messages into rows. No Qt.
- `crates/app`: the QML interface and the thin CXX-Qt bridge to it.
- `crates/fake-server`: a stand-in BlueBubbles server for the tests and the demo.

Rules worth keeping:

- Nothing slow on the UI thread. The engine owns the database on its own thread and the UI only
  receives finished rows.
- A wrong password is never retried automatically: the server blocks repeated attempts.
- Message text is untrusted. Only `rows::linked` produces HTML, and only for links.

`cargo test` runs everything; it needs no server.
