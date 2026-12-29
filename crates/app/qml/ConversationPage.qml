import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kbubbles

Kirigami.ScrollablePage {
    id: page

    title: Backend.chatTitle || "KBubbles"
    leftPadding: 0
    rightPadding: 0
    Kirigami.Theme.colorSet: Kirigami.Theme.View
    Kirigami.Theme.inherit: false

    function focusComposer() {
        composer.focusText();
    }
    function saveDraft() {
        composer.save();
    }

    footer: Composer {
        id: composer
        visible: Backend.chat.length > 0
        onSent: {
            list.follow = true;
            list.positionViewAtBeginning();
        }
    }

    DropArea {
        parent: page
        anchors.fill: parent
        z: 1
        enabled: composer.visible
        keys: ["text/uri-list"]
        onDropped: drop => composer.addFiles(drop.urls)
        Rectangle {
            anchors.fill: parent
            visible: parent.containsDrag
            color: Qt.alpha(Kirigami.Theme.backgroundColor, 0.9)
            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                icon.name: "mail-attachment-symbolic"
                text: "Drop to attach"
            }
        }
    }

    ListView {
        id: list

        // Index 0 is the newest message, at the bottom. Older pages are added at the far end,
        // so loading history never moves what is on screen.
        verticalLayoutDirection: ListView.BottomToTop
        cacheBuffer: Kirigami.Units.gridUnit * 60
        spacing: 0
        topMargin: Kirigami.Units.largeSpacing
        bottomMargin: Kirigami.Units.largeSpacing
        // Dragging with the mouse selects text; the wheel and touch still scroll.
        acceptedButtons: Qt.NoButton
        currentIndex: -1

        /// The message just jumped to, for a moment.
        property string found

        Connections {
            target: Backend
            function onJump(message) {
                list.follow = false;
                list.found = message;
                foundLongEnough.restart();
                list.showFound();
                // Again once the messages around it have their real heights.
                Qt.callLater(list.showFound);
            }
        }
        function showFound() {
            const index = messages.indexOf(found);
            if (index >= 0)
                positionViewAtIndex(index, ListView.Center);
        }
        Timer {
            id: foundLongEnough
            interval: 2500
            onTriggered: list.found = ""
        }

        model: RowModel {
            id: messages
            kind: "messages"
            Component.onCompleted: listen()
            onModelReset: {
                list.follow = true;
                list.positionViewAtBeginning();
            }
        }

        // Stay on the newest message while things load or arrive, unless scrolled away from it.
        // A position change without a height change is the user scrolling.
        property bool follow: true
        property real lastHeight: 0
        onContentHeightChanged: if (follow)
            Qt.callLater(list.positionViewAtBeginning)
        onContentYChanged: {
            if (contentHeight === lastHeight)
                follow = atYEnd;
            lastHeight = contentHeight;
        }

        // Asked for well before the top, so scrolling back rarely has to wait.
        readonly property bool nearOldest: contentHeight < height * 2 || contentY - originY < height * 2
        readonly property bool wantsOlder: count > 0 && nearOldest && Backend.hasOlder && !Backend.loading
        onWantsOlderChanged: if (wantsOlder)
            Qt.callLater(Backend.loadOlder)
        onCountChanged: if (wantsOlder)
            Qt.callLater(Backend.loadOlder)

        delegate: MessageDelegate {
            width: ListView.view.width
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: Backend.chat.length === 0
            icon.name: "dialog-messages"
            text: "Choose a chat"
        }

        QQC2.BusyIndicator {
            anchors.centerIn: parent
            visible: running
            running: Backend.loading && list.count === 0
        }

        QQC2.RoundButton {
            parent: page
            anchors {
                right: parent.right
                bottom: parent.bottom
                margins: Kirigami.Units.gridUnit
                bottomMargin: Kirigami.Units.gridUnit + (page.footer.visible ? page.footer.height : 0)
            }
            visible: list.contentHeight > list.height && !list.atYEnd && list.contentY + list.height < list.originY + list.contentHeight - list.height
            icon.name: "go-bottom-symbolic"
            text: "Jump to newest"
            display: QQC2.AbstractButton.IconOnly
            QQC2.ToolTip.text: text
            QQC2.ToolTip.visible: hovered
            onClicked: {
                list.follow = true;
                list.positionViewAtBeginning();
            }
        }
    }
}
