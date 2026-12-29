# AGENTS.md

Klatch is a KDE Plasma client for a self-hosted BlueBubbles server: Kirigami and QML over Rust.

| Folder | What |
| --- | --- |
| `crates/core` | The server's interface, sync, SQLite, and turning messages into rows. No Qt |
| `crates/app` | The QML interface and the thin CXX-Qt bridge to it |
| `crates/fake-server` | A stand-in BlueBubbles server for the tests, the demo and the pictures |
| `packaging/` | The .deb, .rpm and Arch package (nfpm), and the Flatpak |
| `site/` | <https://kombuchelada.github.io/klatch/>. `site/kit` is a copy: change it in the hub repository |

## Checks

Run what applies before every push. CI (`.github/workflows/ci.yml`) is the full list.

```sh
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test
actionlint && shellcheck scripts/* packaging/linux/*.sh
scripts/build-site.sh && vnu --errors-only build/site/index.html build/site/privacy/index.html

# After a change to the interface, the dependencies or the packaging. Needs docker.
scripts/linux-packages.sh && scripts/linux-packages-check.sh
scripts/flatpak.sh && scripts/flatpak-check.sh
```

## Rules

- Nothing slow on the UI thread. The engine owns the database on its own thread and the UI only
  receives finished rows.
- A wrong password is never retried automatically: the server blocks repeated attempts.
- Nothing is ever sent twice without the user asking. The server can fail to answer about a message
  that did go out, so such a message is marked "may not have been sent" and left alone.
- What needs the Private API is an `api::Act` or a reply, is only offered while the server reports
  the Private API as connected. In tests, the stand-in server's `acts()` lists what was asked.
- Strangers aren't told when the user types, and spam isn't marked as read on the Mac.
- An address is only completed when it is certain whom it reaches. Anything else isn't offered.
- Spam never causes a notification, and a stranger only with a one-time code (`codes::find`).
- Message text is untrusted, in notifications too. Only `rows::linked`, `rows::hit_row` and
  `rows::notification` produce HTML. `linked` adds links and `hit_row` bold; nothing else adds markup.
- `docs/applets.md` is a promise to people who write applets: `Chats1` only gains things. Applets
  get known senders only, and nothing at all until the user allows it.
- Nothing is told by hue alone: the maintainer is colorblind, and so are some users.

## Real messages stay private

- Tests, demos and pictures use the stand-in server and invented people. Never put a real name,
  number, message or server address in the repository, an issue or a log.
- Never send a message through a real server. `scripts/demo` is there to try sending. The one
  exception is `cargo run -p klatch-core --example try_private_api`, which writes to one person the
  maintainer named for it.
- `KLATCH_DEMO=1` keeps a copy from taking over the running app's place on the desktop, and
  `KLATCH_PASSWORD_FILE` from touching the wallet.

## Easy to get wrong

- One binary, built on Debian 13, runs everywhere. So the interface may only use what Qt 6.8 and
  Kirigami 6.13 have, or has to check first: a property that doesn't exist keeps the window from
  opening. `scripts/linux-packages-check.sh` finds that out.
- A property typed as one of our own QML components makes Qt's compiler call a private function,
  and the app doesn't start on Fedora. Such a property is a `var`.
- A QML module the interface imports is a dependency in `packaging/linux/nfpm.yaml`, three times.
- The version is written once, in `Cargo.toml`.
- macOS 26 and later give every chat an id that starts with `any;`. `iMessage;` and `SMS;` ids are
  from older ones.
- The pictures in `docs/images` are made by `scripts/pictures`, and the social preview by
  `scripts/social-preview`. Run both after changing how the app looks.
