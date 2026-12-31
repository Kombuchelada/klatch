import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kwindowsystem
import io.github.kombuchelada.klatch

Kirigami.ApplicationWindow {
    id: root

    title: Backend.chatTitle ? Backend.chatTitle + " — Klatch" : "Klatch"
    width: Kirigami.Units.gridUnit * 60
    height: Kirigami.Units.gridUnit * 40
    minimumWidth: Kirigami.Units.gridUnit * 18
    minimumHeight: Kirigami.Units.gridUnit * 18

    pageStack.initialPage: [chatList, conversation]
    pageStack.defaultColumnWidth: Kirigami.Units.gridUnit * 17
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar
    pageStack.columnView.columnResizeMode: pageStack.wideMode ? Kirigami.ColumnView.DynamicColumns : Kirigami.ColumnView.SingleColumn

    property bool quitting: false
    /// Started along with the desktop, and not shown since.
    property bool waiting: Qt.application.arguments.includes("--background")
    visible: !waiting
    onVisibleChanged: if (visible)
        waiting = false

    // Without a tray to be in, the app would be running unseen. During login the tray can take a
    // moment to be there.
    Timer {
        interval: 10000
        running: root.waiting
        onTriggered: if (!Backend.hasTray)
            root.show()
    }

    onActiveChanged: Backend.setActive(active)
    // Notifications need the app running, so closing the window leaves it in the tray, unless the
    // user prefers otherwise.
    onClosing: close => {
        // Quitting closes the window too, and refusing that would cancel it.
        if (quitting)
            return;
        close.accepted = false;
        if (Backend.hasTray && !Backend.quitOnClose)
            root.putAway();
        else
            root.quit();
    }

    function putAway() {
        conversation.saveDraft();
        root.hide();
    }

    function bringUp(token) {
        root.show();
        if (token)
            KWindowSystem.setCurrentXdgActivationToken(token);
        root.raise();
        KWindowSystem.activateWindow(root);
    }
    function openChat(guid, message) {
        conversation.saveDraft();
        if (message)
            Backend.openMessage(guid, message);
        else
            Backend.openChat(guid);
        root.pageStack.currentIndex = 1;
        conversation.focusComposer();
    }
    /// For forwarding these messages, or for a new message.
    function askRecipient(messages) {
        recipients.messages = messages;
        recipients.open();
    }
    property var openSettings: null
    function showSettings() {
        // Null again once the dialog is closed.
        openSettings = openSettings ?? settings.createObject(root);
        openSettings.open();
    }
    function quit() {
        conversation.saveDraft();
        quitting = true;
        quitSoon.start();
    }

    // A moment for the draft to be written.
    Timer {
        id: quitSoon
        interval: 100
        onTriggered: Qt.quit()
    }

    Notifier {
        onOpened: (chat, token) => {
            root.bringUp(token);
            root.openChat(chat);
        }
    }
    Component.onCompleted: {
        pageStack.currentIndex = 0;
        Backend.start();
        if (waiting)
            Backend.setActive(false);
    }

    ChatListPage {
        id: chatList
        onChosen: (guid, message) => root.openChat(guid, message)
        onNewMessage: root.askRecipient([])
        onSettingsRequested: root.showSettings()
        onQuitRequested: root.quit()
    }

    ConversationPage {
        id: conversation
        Kirigami.ColumnView.fillWidth: true
        onForwarding: messages => root.askRecipient(messages)
        onGroupRequested: groupInfo.createObject(root).open()
    }

    RecipientDialog {
        id: recipients
        allowGroup: Backend.privateApi && messages.length === 0
        onGroupChosen: addresses => {
            conversation.saveDraft();
            conversation.stopSelecting();
            Backend.newGroup(addresses);
            root.pageStack.currentIndex = 1;
            conversation.focusComposer();
        }
        onChosen: chat => {
            if (messages.length === 0)
                return root.openChat(chat);
            conversation.saveDraft();
            conversation.stopSelecting();
            Backend.forward(messages, chat);
            root.pageStack.currentIndex = 1;
        }
    }

    RecipientDialog {
        id: newPerson
        onlyPeople: true
        onChosen: chat => Backend.changePerson(addressOf(chat), true)
    }

    Component {
        id: groupInfo
        GroupDialog {
            onAddRequested: newPerson.open()
        }
    }

    Component {
        id: messageInfo
        MessageInfoDialog {}
    }

    Component {
        id: settings
        SettingsDialog {}
    }

    SignInDialog {
        id: signIn
    }

    Connections {
        target: Backend
        function onPhaseChanged() {
            if (Backend.phase === "signin") {
                signIn.open();
                // Nothing would arrive until the user does something.
                if (root.waiting)
                    root.show();
            } else if (Backend.phase === "syncing" || Backend.phase === "online")
                signIn.close();
        }
        function onRaise(token) {
            root.bringUp(token);
        }
        function onToggle(token) {
            if (root.active)
                root.putAway();
            else
                root.bringUp(token);
        }
        function onOpenRequested(chat, token) {
            root.bringUp(token);
            root.openChat(chat);
        }
        function onQuit() {
            root.quit();
        }
        function onMessageInfo(lines) {
            messageInfo.createObject(root, {
                lines: JSON.parse(lines)
            }).open();
        }
        function onNotice(text) {
            root.showPassiveNotification(text, "long");
        }
        function onOpenFile(path, reveal) {
            const target = reveal ? path.substring(0, path.lastIndexOf("/")) : path;
            Qt.openUrlExternally("file://" + target);
        }
    }

    Shortcut {
        sequences: [StandardKey.Close]
        onActivated: root.close()
    }
    Shortcut {
        sequences: [StandardKey.Preferences, "Ctrl+,"]
        onActivated: root.showSettings()
    }
    Shortcut {
        sequences: [StandardKey.Quit]
        onActivated: root.quit()
    }
    Shortcut {
        sequences: [StandardKey.New]
        onActivated: root.askRecipient([])
    }
    Shortcut {
        sequences: [StandardKey.Find, "Ctrl+K"]
        onActivated: chatList.focusSearch()
    }
}
