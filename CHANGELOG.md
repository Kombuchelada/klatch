# Changelog

## [0.1.6] - 2026-12-31

- Settings, in the menu above the list of chats: light or dark colors whatever the desktop has, whether closing the window quits or leaves Klatch in the tray, and starting when you log in. "Allow Applets" has moved there.
- Outside Plasma, Klatch follows the desktop's dark mode, and its icons stay visible in it.

## [0.1.5] - 2026-12-31

- The app store description says that Klatch is independent of KDE, and the package description no longer calls it "a native KDE client", which could be read as official. The app itself is unchanged.

## [0.1.4] - 2026-12-29

- Applets for any desktop, and scripts, can list recent chats, open them and reply over D-Bus. It's off until you turn on "Allow Applets" in the new menu above the list of chats. [How to write one](https://github.com/Kombuchelada/klatch/blob/main/docs/applets.md).
- Klatch can be quit from that menu, for desktops without a tray.

## [0.1.3] - 2026-12-29

- For servers with BlueBubbles' Private API: reactions, replies, editing, unsending, typing indicators, starting and managing groups, and marking messages as read on your Apple devices. Klatch notices by itself whether the server can do it. Editing is left out where it would crash Messages: on macOS 26 and later, with BlueBubbles Server up to 1.9.12.
- Messages that were unsent say so. They used to disappear without a trace.
- Group Info shows who is in a group, on every server.
- When choosing whom to write to, people from your contacts are no longer listed under "Chats".

## [0.1.2] - 2026-12-29

- Voice messages play inside the conversation. Those recorded on an iPhone used to look like any other file.
- GIFs move.
- One-time codes: a button on the notification and an entry in the message's menu copy just the code. A code also gets a notification if it comes from an unknown sender.

## [0.1.1] - 2026-12-29

- A little space between message bubbles, which used to sit right on top of each other.

## [0.1.0] - 2026-12-29

The first release.

- Chats, history, photos, files and live messages from a BlueBubbles server.
- Sending text and files, one message at a time per chat, and never twice without asking.
- Search through every message, opening the conversation at the one you pick.
- Separate lists for known senders, unknown senders, spam, drafts and bookmarks, with a switch for unread.
- Notifications for people you know, which can be answered on the spot, and a tray icon.
- Copy, forward, bookmark, select several, details and delete for messages.
- Packages for apt, dnf and pacman, and a Flatpak, for x86-64 and 64-bit ARM.
