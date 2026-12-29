import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

Kirigami.ScrollablePage {
    id: page

    title: Backend.chatTitle || "Klatch"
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

    signal forwarding(list<string> messages)
    signal groupRequested

    actions: Kirigami.Action {
        text: "Group Info"
        icon.name: "system-users-symbolic"
        displayHint: Kirigami.DisplayHint.IconOnly
        visible: Backend.isGroup && !Backend.isNew
        onTriggered: page.groupRequested()
    }

    /// While choosing several messages, clicking one selects it.
    property bool selecting: false
    property list<string> selected

    function toggle(guid) {
        selected = selected.includes(guid) ? selected.filter(g => g !== guid) : [...selected, guid];
    }
    function stopSelecting() {
        selecting = false;
        selected = [];
    }
    function copy(text) {
        clipboard.text = text;
        clipboard.selectAll();
        clipboard.copy();
        clipboard.clear();
    }
    function remove(guids) {
        Backend.hide(guids, true);
        applicationWindow().showPassiveNotification("Deleted here. Your Apple devices still have " + (guids.length === 1 ? "it." : "them."), "long", "Undo", () => Backend.hide(guids, false));
    }
    function showMenu(delegate, link) {
        menu.message = delegate.guid;
        menu.text = delegate.selectedText || delegate.body;
        menu.code = Backend.codeIn(delegate.body);
        menu.partial = delegate.selectedText.length > 0;
        menu.link = link;
        menu.bookmarked = delegate.bookmarked;
        menu.sent = delegate.selectable;
        menu.canDiscard = delegate.canDiscard;
        menu.body = delegate.body;
        menu.reaction = delegate.myReaction;
        const mine = Backend.privateApi && delegate.selectable && delegate.fromMe && !delegate.failed;
        const minutes = (Date.now() - delegate.date) / 60000;
        // How long Messages allows it.
        menu.canEdit = mine && Backend.canEdit && minutes < 15 && delegate.body.length > 0;
        menu.canUnsend = mine && minutes < 2;
        menu.popup();
    }

    Connections {
        target: Backend
        function onChatChanged() {
            page.stopSelecting();
            voiceMessages.stop();
        }
    }

    VoiceMessages {
        id: voiceMessages
    }

    // QML can only reach the clipboard through a text field.
    TextEdit {
        id: clipboard
        parent: page
        visible: false
        textFormat: TextEdit.PlainText
    }

    QQC2.Menu {
        id: menu

        property string message
        property string text
        property bool partial
        property string code
        property string link
        property bool bookmarked
        /// Not still on its way or stuck here.
        property bool sent
        property bool canDiscard
        property string body
        /// What I reacted with, or empty.
        property string reaction
        property bool canEdit
        property bool canUnsend
        readonly property bool canAnswer: Backend.privateApi && sent

        component Entry: QQC2.MenuItem {
            // Hidden entries would leave a gap otherwise.
            height: visible ? implicitHeight : 0
        }

        RowLayout {
            visible: menu.canAnswer
            height: visible ? implicitHeight : 0
            spacing: 0
            Repeater {
                model: [["love", "❤️", "Love"], ["like", "👍", "Like"], ["dislike", "👎", "Dislike"], ["laugh", "😂", "Laugh"], ["emphasize", "‼️", "Emphasize"], ["question", "❓", "Question"]]
                QQC2.ToolButton {
                    required property var modelData
                    readonly property bool mine: menu.reaction === modelData[0]
                    Layout.fillWidth: true
                    text: modelData[1]
                    checked: mine
                    Accessible.name: (mine ? "Take back " : "") + modelData[2]
                    QQC2.ToolTip.text: Accessible.name
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onClicked: {
                        Backend.react(menu.message, (mine ? "-" : "") + modelData[0]);
                        menu.close();
                    }
                }
            }
        }
        Entry {
            text: "Reply"
            icon.name: "mail-reply-sender-symbolic"
            visible: menu.canAnswer
            onTriggered: composer.answer(menu.message, menu.body)
        }
        Entry {
            text: "Edit"
            icon.name: "document-edit-symbolic"
            visible: menu.canEdit
            onTriggered: composer.edit(menu.message, menu.body)
        }
        Entry {
            text: "Unsend"
            icon.name: "edit-undo-symbolic"
            visible: menu.canUnsend
            onTriggered: Backend.unsend(menu.message)
        }
        QQC2.MenuSeparator {
            visible: menu.canAnswer
            height: visible ? implicitHeight : 0
        }
        Entry {
            text: menu.partial ? "Copy Selected Text" : "Copy"
            icon.name: "edit-copy-symbolic"
            enabled: menu.text.length > 0
            onTriggered: page.copy(menu.text)
        }
        Entry {
            text: "Copy Code " + menu.code
            icon.name: "edit-copy-symbolic"
            visible: menu.code.length > 0 && !menu.partial
            onTriggered: page.copy(menu.code)
        }
        Entry {
            text: "Copy Link"
            icon.name: "edit-link-symbolic"
            visible: menu.link.length > 0
            onTriggered: page.copy(menu.link)
        }
        Entry {
            text: "Forward…"
            icon.name: "mail-forward-symbolic"
            visible: menu.sent
            onTriggered: page.forwarding([menu.message])
        }
        Entry {
            text: menu.bookmarked ? "Remove Bookmark" : "Add Bookmark"
            icon.name: menu.bookmarked ? "bookmark-remove-symbolic" : "bookmark-new-symbolic"
            visible: menu.sent
            onTriggered: Backend.bookmark([menu.message], !menu.bookmarked)
        }
        QQC2.MenuSeparator {
            visible: menu.sent
            height: visible ? implicitHeight : 0
        }
        Entry {
            text: "Select Multiple"
            icon.name: "checkbox-symbolic"
            visible: menu.sent
            onTriggered: {
                page.selected = [menu.message];
                page.selecting = true;
            }
        }
        Entry {
            text: "Message Info"
            icon.name: "documentinfo-symbolic"
            visible: menu.sent
            onTriggered: Backend.askInfo(menu.message)
        }
        QQC2.MenuSeparator {
            visible: menu.sent || menu.canDiscard
            height: visible ? implicitHeight : 0
        }
        Entry {
            text: "Delete"
            icon.name: "edit-delete-symbolic"
            visible: menu.sent || menu.canDiscard
            onTriggered: menu.sent ? page.remove([menu.message]) : Backend.discard(menu.message)
        }
    }

    Shortcut {
        enabled: page.selecting
        sequences: [StandardKey.Cancel]
        onActivated: page.stopSelecting()
    }
    Shortcut {
        enabled: page.selecting && page.selected.length > 0
        sequences: [StandardKey.Copy]
        onActivated: selectionBar.copy()
    }

    footer: Column {
        QQC2.Label {
            width: parent.width
            visible: Backend.typing && !page.selecting
            leftPadding: Kirigami.Units.largeSpacing * 2
            bottomPadding: Kirigami.Units.smallSpacing
            text: Backend.chatTitle + " is typing…"
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.italic: true
        }
        Composer {
            id: composer
            width: parent.width
            visible: Backend.chat.length > 0 && !page.selecting
            onSent: {
                list.follow = true;
                list.positionViewAtBeginning();
            }
        }
        SelectionBar {
            id: selectionBar
            width: parent.width
            visible: page.selecting
            count: page.selected.length
            onCopy: {
                page.copy(messages.textOf(page.selected));
                page.stopSelecting();
            }
            onForward: page.forwarding(page.selected)
            onBookmark: {
                Backend.bookmark(page.selected, true);
                page.stopSelecting();
            }
            onRemove: {
                page.remove(page.selected);
                page.stopSelecting();
            }
            onCancel: page.stopSelecting()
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
        currentIndex: -1

        // Dragging with the mouse selects text; the wheel and touch still scroll.
        Component.onCompleted: {
            if ("acceptedButtons" in list)
                list.acceptedButtons = Qt.NoButton;
            else // Qt before 6.9
                list.interactive = Qt.binding(() => Kirigami.Settings.hasTransientTouchInput);
        }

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
        // A position change while no height changes is the user scrolling.
        property bool follow: true
        property real lastHeights: 0
        onContentHeightChanged: if (follow)
            Qt.callLater(list.positionViewAtBeginning)
        onHeightChanged: if (follow)
            Qt.callLater(list.positionViewAtBeginning)
        onContentYChanged: {
            const heights = contentHeight + height;
            if (heights === lastHeights)
                follow = atYEnd;
            lastHeights = heights;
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
            selecting: page.selecting
            selected: page.selected.includes(guid)
            keepSelection: menu.visible
            voices: voiceMessages
            onToggled: page.toggle(guid)
            onMenuRequested: link => page.showMenu(this, link)
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: Backend.chat.length === 0
            icon.name: "dialog-messages"
            text: "Choose a chat"
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: Backend.chat.length > 0 && !Backend.loading && list.count === 0
            icon.name: "dialog-messages"
            text: Backend.isNew ? "Your first message starts the group" : "No messages yet"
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
