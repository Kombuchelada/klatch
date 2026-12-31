<p align="center">
  <img src="data/io.github.kombuchelada.klatch.svg" width="128" height="128" alt="Klatch app icon: a coffee mug that is also a speech bubble">
</p>

<h1 align="center">Klatch</h1>

<p align="center">
  <a href="https://github.com/Kombuchelada/klatch/actions/workflows/ci.yml"><img src="https://github.com/Kombuchelada/klatch/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/Kombuchelada/klatch/releases/latest"><img src="https://img.shields.io/github/v/release/Kombuchelada/klatch" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Kombuchelada/klatch" alt="License: MIT"></a>
</p>

<p align="center">
  <b>iMessage on KDE Plasma, through your own BlueBubbles server.</b><br>
  A native Linux app that looks and behaves like the rest of your desktop.
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/conversation-dark.png">
    <img src="docs/images/conversation-light.png" width="820" alt="Klatch's window in Plasma's Breeze style: a list of chats on the left, and a conversation with a photo, a reaction, a reply and an unsent draft on the right">
  </picture>
</p>

[BlueBubbles](https://bluebubbles.app) is a server you run on a Mac that passes its messages on
to your other devices. Klatch is a client for it, made for Plasma: Kirigami on the outside, Rust
on the inside. A *klatch* is what you have over coffee: an informal chat.

## What it does

- **Fits in.** Your colors, fonts, icons and dark mode, a tray icon, and Plasma's own
  notifications and wallet. Or keep Klatch light or dark whatever the desktop does.
- **Finds everything.** Search goes through every message you have, not only the recent ones, and
  opens the conversation at the one you pick.
- **Select text like anywhere else.** Drag over a message. Right-click to copy, forward, bookmark,
  see its details or delete it, one at a time or several at once.
- **Strangers stay out of the way.** People you know, unknown senders and spam each have a list of
  their own, with a switch for unread. Only people you know cause notifications, which you can
  answer on the spot. The exception is a one-time code, which comes with a button to copy it.
- **Never sends twice.** If the server doesn't say whether a message went out, Klatch says so and
  leaves the choice to you.
- **Usable without telling colors apart.** Unread is bold with a count, a failed message says so
  in words, and the tray icon gains a dot.

| Search every message | Groups |
| --- | --- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/search-dark.png"><img src="docs/images/search-light.png" width="410" alt="Results for the word lake, from chats and from messages, with the word in bold"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/group-dark.png"><img src="docs/images/group-light.png" width="410" alt="A group conversation: every sender has a name and an avatar, and a message that wasn't delivered offers Send again"></picture> |

The people and conversations in these pictures are invented.

## Install

You need a Mac that runs [BlueBubbles Server](https://bluebubbles.app/install/). Klatch asks for
the server's address and password when it starts.

Add the [Kombuchelada package repository](https://kombuchelada.github.io/packages/) for your
distribution once, then install `klatch`. It updates with the rest of your system.

**Debian 13, Ubuntu 26.04, Linux Mint 27**, and later:

```sh
sudo install -d -m 0755 /etc/apt/keyrings
sudo curl -fsSL -o /etc/apt/keyrings/kombuchelada.asc https://packages.avendesora.io/key.asc
echo "deb [signed-by=/etc/apt/keyrings/kombuchelada.asc] https://packages.avendesora.io/apt stable main" | sudo tee /etc/apt/sources.list.d/kombuchelada.list
sudo apt update
sudo apt install klatch
```

**Fedora:**

```sh
sudo curl -fsSL -o /etc/yum.repos.d/kombuchelada.repo https://packages.avendesora.io/rpm/kombuchelada.repo
sudo dnf install klatch
```

**Arch Linux:**

```sh
curl -fsSL https://packages.avendesora.io/key.asc | sudo pacman-key --add -
sudo pacman-key --lsign-key A268521A4870053F4D8B494E7D226F0F9384A49D
printf '\n[kombuchelada]\nServer = https://packages.avendesora.io/arch/$arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Sy klatch
```

**Everything else**, with [Flatpak](https://flatpak.org/setup/):

```sh
flatpak install https://packages.avendesora.io/flatpak/klatch.flatpakref
```

All of them are signed with the key `A268 521A 4870 053F 4D8B  494E 7D22 6F0F 9384 A49D`. Each
[release](https://github.com/Kombuchelada/klatch/releases) also has the files to download, for
x86-64 and 64-bit ARM.

## With the Private API

Klatch works with a server as it comes. If yours also has BlueBubbles'
[Private API](https://docs.bluebubbles.app/private-api/) set up and connected, Klatch notices and
can do more:

- React to messages and reply to a particular one.
- Edit a message for 15 minutes, and unsend it for 2. Klatch doesn't offer editing with BlueBubbles
  Server up to 1.9.12 on macOS 26 or later, because there it
  [crashes Messages](https://github.com/BlueBubblesApp/bluebubbles-server/issues/898).
- Start a group, rename it, add and remove people, and leave it.
- Show when somebody types, and tell people you know when you do.
- Mark messages as read on your Apple devices when you read them here. The sender then gets a read
  receipt, if you have those turned on. Without the Private API it only works the other way round:
  what you read there is read here.

| React, reply, edit and unsend | Manage a group |
| --- | --- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/actions-dark.png"><img src="docs/images/actions-light.png" width="410" alt="The menu of a message just sent: six reactions, then Reply, Edit, Unsend, Copy, Forward and more"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/group-info-dark.png"><img src="docs/images/group-info-light.png" width="410" alt="Group Info: the group's name with a Rename button, three people who can each be removed, Add Person and Leave Group"></picture> |

The Private API needs System Integrity Protection to be off on the Mac. That makes the Mac less
secure, so decide for yourself whether it's worth it.

Message effects and group photos can't be sent. Deleting and bookmarking are always local, so your
Apple devices keep the message.

## Make your own applet

Klatch can feed an applet for COSMIC, Cinnamon, GNOME, Plasma or anything else, and scripts too. A
small D-Bus interface lists recent chats, says when something changes, opens a chat and sends an
answer. Your applet needs no Klatch code, no password and no connection of its own, and can be
written in any language.

1. Start Klatch and turn on **Allow Applets** in its settings. It's off by default, because any program
   you run can then read those chats and reply as you.
2. Ask for the three most recent chats:

   ```sh
   busctl --user call io.github.kombuchelada.klatch /io/github/kombuchelada/klatch \
       io.github.kombuchelada.klatch.Chats1 List u 3
   ```

3. Read [the guide](docs/applets.md). It describes everything there is, with
   [a complete example in Python](docs/applet-example.py) and a start in JavaScript for GNOME Shell
   and Cinnamon.

You don't need a Mac to write one: `scripts/demo` offers the same interface with invented chats.
Unknown senders and spam are never passed on.

## Status

Klatch is new. How far each part has been checked:

| | |
| --- | --- |
| Reading, searching and live messages | Used with a real server (BlueBubbles 1.9.12 on macOS 27) |
| Sending | Tested against the stand-in server in this repository. **A first message to somebody new hasn't been tried through a real one** |
| With the Private API | Reactions, replies, unsending, passing on what was read, showing others that you type, and starting and using a group work with a real server (BlueBubbles 1.9.12 on macOS 27), and so do editing and seeing somebody type with a newer helper than the one it comes with. **Renaming a group, adding and removing people, and leaving have only been tested against the stand-in server** |
| Applets | The example and every call work with the demo. **Nobody has made an applet yet** |
| Debian 13, Ubuntu 26.04, Fedora, Arch | Every build is installed on each, and signs in to the stand-in server |
| Plasma 6 on Wayland | Where it's developed |
| Flatpak | Signs in and syncs from its sandbox. **Its tray icon, notifications, saved password and starting at login haven't been tried on a real desktop** |
| 64-bit ARM, and desktops other than Plasma | **Nobody has used it there yet** |

## Good to know

- **Closing the window leaves it in the tray**, so notifications keep coming. Quit with
  <kbd>Ctrl</kbd>+<kbd>Q</kbd> or from the tray. If you'd rather have closing quit, or Klatch start
  when you log in, that's under Settings in the menu above the list of chats.
- **It connects to your server and nothing else.** There is no account, no telemetry and no update
  check.
- **Your messages are copied to your computer**, into `~/.local/share/klatch`, which only you can
  read. The password goes in the system's wallet.
- **Use HTTPS or a private network** such as Tailscale for the server. Its interface takes the
  password in the address of every request.
- **The first run downloads your whole history** in the background, so that search can go through
  it. Until that is done, the results say how far back they go.
- **A wrong password is never tried twice**, because the server blocks you after a few.

## How it's built

| | |
| --- | --- |
| `crates/core` | Rust, no Qt. The server's interface, syncing, SQLite, and turning messages into rows |
| `crates/app` | Kirigami and QML, with a thin [CXX-Qt](https://github.com/KDAB/cxx-qt) bridge |
| `crates/fake-server` | A stand-in BlueBubbles server for the tests, the demo and the pictures above |

The window never waits: one engine owns the database on a thread of its own, and hands the window
finished rows. All of Klatch's own code is safe Rust, but for the bridge to Qt.

```sh
sudo apt install qt6-declarative-dev libkf6colorscheme-dev libkf6iconthemes-dev \
    qml6-module-org-kde-kirigamiaddons-components \
    qml6-module-org-kde-kirigamiaddons-delegates qml6-module-org-kde-notifications \
    qml6-module-org-kde-kwindowsystem qml6-module-org-kde-desktop qml6-module-qtquick-dialogs

scripts/demo               # try it with invented conversations; your own are not touched
scripts/install            # build it and install it for you alone, in ~/.local
cargo test                 # needs no server
scripts/linux-packages.sh  # the .deb, the .rpm and the Arch package
scripts/flatpak.sh         # the Flatpak
```

Klatch was built with [Claude Code](https://claude.com/claude-code). [AGENTS.md](AGENTS.md) holds
the rules it works by, which are good to know before changing anything.

## Support

- **Questions and ideas:** ask in [Discussions](https://github.com/Kombuchelada/kombuchelada.github.io/discussions), one forum for all my projects.
- **Bugs:** [open an issue](https://github.com/Kombuchelada/klatch/issues/new/choose).
- **No GitHub account:** [other ways to reach me](https://kombuchelada.github.io/#help).

If Klatch is useful to you, you can [support my work on Ko-fi](https://ko-fi.com/captain_dan).

## Disclaimer

Klatch is an independent project. It is not affiliated with, endorsed by or supported by
BlueBubbles, KDE or Apple. iMessage and macOS are trademarks of Apple Inc. The names are used here
only to say what Klatch works with.

## License

[MIT](LICENSE). Use the app and its code however you like, as long as the copyright notice stays
with it.
