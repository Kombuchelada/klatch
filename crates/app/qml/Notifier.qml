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
        function onNotify(chat, title, body, avatar, canReply) {
            root.close(chat);
            const n = component.createObject(root, {
                chat,
                title,
                text: body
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
    }

    readonly property Component component: Component {
        Notification {
            id: notification

            required property string chat

            componentName: "klatch"
            eventId: "message"
            iconName: "io.github.kombuchelada.klatch"
            defaultAction: NotificationAction {
                label: "Open"
                onActivated: root.opened(notification.chat, notification.xdgActivationToken)
            }

            onClosed: {
                if (root.showing[chat] === this)
                    delete root.showing[chat];
            }
        }
    }
}
