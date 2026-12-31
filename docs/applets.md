# Writing an applet for Klatch

Klatch has a small D-Bus interface, so that an applet for any desktop, or a script, can show recent
chats, open them and answer. Klatch does the rest: the connection, the password, the history and
the sending. An applet needs no Klatch code and can be written in any language.

It is off until the user turns on **Allow Applets** in Klatch's settings, which are in the
menu above the list of chats. Ask your users to do that.

## Try it without a Mac

`scripts/demo` in this repository starts Klatch with invented chats and the interface turned on. New
messages arrive every few seconds. The demo has a bus name of its own, so it can run next to
the real Klatch:

```sh
busctl --user call io.github.kombuchelada.klatch.Demo /io/github/kombuchelada/klatch \
    io.github.kombuchelada.klatch.Chats1 List u 3
```

[applet-example.py](applet-example.py) is a complete example of 70 lines. It prints the unread
chats whenever something changes:

```sh
python3 docs/applet-example.py --demo
```

## The interface

| | |
| --- | --- |
| Bus | the session bus |
| Name | `io.github.kombuchelada.klatch`, or `io.github.kombuchelada.klatch.Demo` for the demo |
| Object | `/io/github/kombuchelada/klatch` |
| Interface | `io.github.kombuchelada.klatch.Chats1` |

### Properties

They all announce their changes with the usual `PropertiesChanged` signal.

| Property | Type | |
| --- | --- | --- |
| `Enabled` | `b` | Whether the user allows applets. While they don't, `Unread` is 0, `Online` is false, and every method fails with `org.freedesktop.DBus.Error.AccessDenied` |
| `Unread` | `u` | How many chats have unread messages, as in the tooltip of Klatch's tray icon |
| `Online` | `b` | Whether there is a connection to the server. `Reply` needs one |

### Methods

| Method | |
| --- | --- |
| `List(u limit) → aa{sv}` | The most recent chats, newest first, 100 at most |
| `Open(s chat, s activation_token)` | Shows Klatch's window with this chat open. The token is what lets the window come to the front on Wayland: get one from your toolkit, or pass an empty string |
| `Reply(s chat, s text)` | Sends a text to this chat |
| `MarkRead(s chat)` | Marks the chat as read |

`chat` is the `id` of a chat from `List`. Anything else fails with
`org.freedesktop.DBus.Error.InvalidArgs`.

Each chat in the list is a dictionary. Ignore keys you don't know, as there may be more later.

| Key | Type | |
| --- | --- | --- |
| `id` | `s` | What the other methods want. It contains a phone number or an email address, so keep it out of logs |
| `title` | `s` | The person's or the group's name |
| `preview` | `s` | The last message on one line, a draft, or a note that something wasn't sent |
| `time` | `x` | When the last message was sent, in seconds since 1970 |
| `unread` | `u` | How many messages are unread |
| `group` | `b` | Whether it's a group |
| `muted` | `b` | Whether the user muted its notifications |
| `avatar` | `s` | The path of a picture, or empty |

### Signal

`Changed()` says that the list is different now. Call `List` again. Several can follow each other
quickly while Klatch catches up, so wait for a moment of quiet if drawing is expensive.

## Good to know

- **Klatch has to be running.** Closing its window is fine, as it stays in the tray. Watch
  for the bus name to appear and disappear, and show that Klatch isn't running in the meantime.
- **`title` and `preview` are plain text from other people.** Escape them wherever your toolkit
  understands markup.
- **`Reply` returns before the message is sent.** If sending fails, Klatch tells the user and offers
  to try again. So never repeat a `Reply` yourself, even if there was no answer to the call: the
  message could arrive twice. It fails right away, and sends nothing, if there is no connection.
- **Unknown senders and spam aren't in the list,** and can't be answered from an applet.
- **Klatch shows the notifications.** An applet that shows its own would double them.
- **In a Flatpak,** your applet needs `--talk-name=io.github.kombuchelada.klatch`, and
  `--filesystem` access to the pictures if it shows them.

## GNOME Shell and Cinnamon

Their applets are JavaScript and use D-Bus through a description of the interface:

```js
const { Gio } = imports.gi; // GNOME Shell: import Gio from 'gi://Gio';

const Klatch = Gio.DBusProxy.makeProxyWrapper(`
<node><interface name="io.github.kombuchelada.klatch.Chats1">
  <property name="Enabled" type="b" access="read"/>
  <property name="Online" type="b" access="read"/>
  <property name="Unread" type="u" access="read"/>
  <method name="List"><arg type="u" direction="in"/><arg type="aa{sv}" direction="out"/></method>
  <method name="Open"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
  <method name="Reply"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
  <method name="MarkRead"><arg type="s" direction="in"/></method>
  <signal name="Changed"/>
</interface></node>`);

const klatch = new Klatch(Gio.DBus.session, 'io.github.kombuchelada.klatch',
    '/io/github/kombuchelada/klatch', (proxy, error) => {
        if (error)
            return logError(error);
        const update = () => proxy.ListRemote(10, (result, error) => {
            if (error)
                return; // Not running, or not allowed.
            for (const chat of result[0])
                log(`${chat.unread.unpack()} unread: ${chat.title.unpack()}`);
        });
        proxy.connectSignal('Changed', update);
        proxy.connect('notify::g-name-owner', update);
        update();
    }, null, Gio.DBusProxyFlags.DO_NOT_AUTO_START);
```

## Will it change?

Not in a way that breaks your applet. `Chats1` only ever gains things. If something has to work
differently, that becomes `Chats2`, next to this one.

Made something? [Tell me about it](https://github.com/Kombuchelada/kombuchelada.github.io/discussions)
and I'll link to it. If something is missing, ask for it there too.
