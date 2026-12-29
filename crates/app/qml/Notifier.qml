import QtQuick
import org.kde.notification
import io.github.kombuchelada.klatch

/// Shows at most one notification per chat: the newest message replaces the one before it.
QtObject {
    id: root

    signal opened(string chat, string token)

    property var showing: ({})

    function close(chat) {
        const old = showing[chat];
        delete showing[chat];
        old?.close();
    }

    readonly property Connections connections: Connections {
        target: Backend
        function onNotify(chat, title, body, avatar, code, canReply) {
            root.close(chat);
            const n = component.createObject(root, {
                chat,
                title,
                text: body,
                code
            });
            // Just reading this property adds the reply field.
            if (canReply) {
                n.replyAction.label = "Reply";
                n.replyAction.placeholderText = "Message";
                n.replyAction.replied.connect(text => Backend.sendMessage(chat, text, []));
            }
            if (avatar)
                n.setHint("image-path", "file://" + avatar);
            root.showing[chat] = n;
            n.sendEvent();
        }
        function onDismiss(chat) {
            root.close(chat);
        }
        // The next best thing: the message, with the code in its menu.
        function onCodeNotCopied(chat, token) {
            root.opened(chat, token);
        }
    }

    readonly property Component component: Component {
        Notification {
            id: notification

            required property string chat
            required property string code

            componentName: "klatch"
            eventId: "message"
            iconName: "io.github.kombuchelada.klatch"
            defaultAction: NotificationAction {
                label: "Open"
                onActivated: root.opened(notification.chat, notification.xdgActivationToken)
            }

            readonly property NotificationAction copyAction: NotificationAction {
                label: "Copy " + notification.code
                onActivated: Backend.copyCode(notification.code, notification.chat, notification.xdgActivationToken)
            }
            actions: code ? [copyAction] : []

            onClosed: {
                if (root.showing[chat] === this)
                    delete root.showing[chat];
            }
        }
    }
}
