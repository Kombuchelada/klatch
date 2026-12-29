# KBubbles

A placeholder name for a native Plasma client for your own [BlueBubbles](https://bluebubbles.app)
server. The interface is Kirigami/QML; everything behind it is Rust. It is not affiliated with
the BlueBubbles project.

**This is a prototype.** It shows chats, history, pictures and live messages, sends text and
files, searches everything, and notifies about new messages. Messages can be copied, forwarded,
bookmarked and deleted. Closing the window leaves it in the tray.

What it leaves out, and why:

- Reactions, replies, edits, unsending and typing need the server's Private API, which isn't used.
- New conversations are with one person. Starting a group needs the Private API too.
- Bookmarks and deleting are local. Apple devices keep the message.
- Recently deleted messages, and drafts from Apple devices, aren't in the server's API. The drafts
  listed here are the ones written here.
- Reading something here doesn't mark it read on Apple devices. The other way round works.

![A conversation](docs/light.png)

## Running

    sudo apt install qt6-declarative-dev libkirigami-dev \
        qml6-module-org-kde-kirigamiaddons-components qml6-module-org-kde-kirigamiaddons-delegates \
        qml6-module-org-kde-notifications qml6-module-org-kde-kwindowsystem qml6-module-qtquick-dialogs
    scripts/demo      # invented conversations, nothing real touched
    scripts/install   # builds a release into ~/.local

The password is kept in the system keyring. The first run downloads every message in the background,
so that search can look through them; until that is done, the search results say how far back they
go. Messages are stored in `~/.local/share/kbubbles`, pictures in `~/.cache/kbubbles`.

## Layout

- `crates/core`: server API, sync, SQLite, and turning messages into rows. No Qt.
- `crates/app`: the QML interface and the thin CXX-Qt bridge to it.
- `crates/fake-server`: a stand-in BlueBubbles server for the tests and the demo.

Rules worth keeping:

- Nothing slow on the UI thread. The engine owns the database on its own thread and the UI only
  receives finished rows.
- A wrong password is never retried automatically: the server blocks repeated attempts.
- Nothing is ever sent twice without the user asking. The server can fail to answer about a message
  that did go out, so such a message is marked "may not have been sent" and left alone.
- An address is only completed when it is certain whom it reaches. Anything else isn't offered.
- Strangers and spam never cause notifications.
- Message text is untrusted, in notifications too. Only `rows::linked`, `rows::hit_row` and
  `rows::notification` produce HTML. `linked` adds links and `hit_row` bold; nothing else adds markup.

`cargo test` runs everything; it needs no server.
