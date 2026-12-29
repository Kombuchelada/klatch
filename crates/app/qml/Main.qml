import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kbubbles

Kirigami.ApplicationWindow {
    id: root

    title: Backend.chatTitle ? Backend.chatTitle + " — KBubbles" : "KBubbles"
    width: Kirigami.Units.gridUnit * 60
    height: Kirigami.Units.gridUnit * 40
    minimumWidth: Kirigami.Units.gridUnit * 18
    minimumHeight: Kirigami.Units.gridUnit * 18

    pageStack.initialPage: [chatList, conversation]
    pageStack.defaultColumnWidth: Kirigami.Units.gridUnit * 17
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar
    pageStack.columnView.columnResizeMode: pageStack.wideMode ? Kirigami.ColumnView.DynamicColumns : Kirigami.ColumnView.SingleColumn

    onActiveChanged: Backend.setActive(active)
    Component.onCompleted: {
        pageStack.currentIndex = 0;
        Backend.start();
    }

    ChatListPage {
        id: chatList
        onChosen: guid => {
            Backend.openChat(guid);
            root.pageStack.currentIndex = 1;
        }
    }

    ConversationPage {
        id: conversation
        Kirigami.ColumnView.fillWidth: true
    }

    SignInDialog {
        id: signIn
    }

    Connections {
        target: Backend
        function onPhaseChanged() {
            if (Backend.phase === "signin")
                signIn.open();
            else if (Backend.phase === "syncing" || Backend.phase === "online")
                signIn.close();
        }
        function onOpenFile(path, reveal) {
            const target = reveal ? path.substring(0, path.lastIndexOf("/")) : path;
            Qt.openUrlExternally("file://" + target);
        }
    }

    Shortcut {
        sequences: [StandardKey.Quit]
        onActivated: Qt.quit()
    }
    Shortcut {
        sequences: [StandardKey.Find, "Ctrl+K"]
        onActivated: chatList.focusSearch()
    }
}
