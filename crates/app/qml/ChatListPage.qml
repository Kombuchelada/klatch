import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.delegates as Delegates
import io.github.kombuchelada.klatch

Kirigami.ScrollablePage {
    id: page

    /// `message` is empty, or the message to open the chat at.
    signal chosen(string guid, string message)
    signal newMessage
    signal quitRequested

    property string searchText
    /// The search result last opened.
    property string openedMessage
    signal searchRequested

    function focusSearch() {
        searchRequested();
    }

    property string view: "messages"
    /// Only the unread chats of the view.
    property bool unreadOnly: false

    function canBeUnread(view) {
        return view !== "drafts" && view !== "bookmarks";
    }
    function show(newView, unread) {
        view = newView;
        // Being unread has nothing to do with these.
        unreadOnly = unread && canBeUnread(newView);
        Backend.setView(view, unreadOnly);
    }

    readonly property list<var> views: [
        {
            id: "messages",
            name: "Messages",
            icon: "dialog-messages",
            count: Backend.unreadMessages,
            empty: "No chats yet"
        },
        {
            id: "unknown",
            name: "Unknown Senders",
            icon: "question-symbolic",
            count: Backend.unreadUnknown,
            empty: "No unknown senders"
        },
        {
            id: "spam",
            name: "Spam",
            icon: "mail-mark-junk-symbolic",
            count: Backend.unreadSpam,
            empty: "No spam"
        },
        {
            id: "drafts",
            name: "Drafts",
            icon: "document-edit-symbolic",
            count: Backend.drafts,
            empty: "No drafts"
        },
        {
            id: "bookmarks",
            name: "Bookmarks",
            icon: "bookmarks-symbolic",
            count: Backend.bookmarks,
            empty: "No bookmarks"
        }
    ]
    readonly property var current: views.find(v => v.id === view)

    title: "Chats"
    titleDelegate: RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing

        Kirigami.SearchField {
            id: search
            Layout.fillWidth: true
            placeholderText: "Search all messages…"
            onTextChanged: {
                page.searchText = text;
                Backend.search(text);
            }
            Connections {
                target: page
                function onSearchRequested() {
                    search.forceActiveFocus();
                    search.selectAll();
                }
            }
            Keys.onDownPressed: list.forceActiveFocus()
            Keys.onReturnPressed: {
                const first = list.itemAtIndex(0);
                if (first)
                    page.chosen(first.guid, first.message);
            }
        }

        QQC2.ToolButton {
            icon.name: "mail-message-new-symbolic"
            text: "New message"
            display: QQC2.AbstractButton.IconOnly
            QQC2.ToolTip.text: text + " (Ctrl+N)"
            QQC2.ToolTip.visible: hovered
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            onClicked: page.newMessage()
        }

        QQC2.ToolButton {
            id: filterButton
            icon.name: "view-filter-symbolic"
            text: "Filter chats"
            display: QQC2.AbstractButton.IconOnly
            checked: page.view !== "messages" || page.unreadOnly
            down: pressed || menu.visible
            QQC2.ToolTip.text: text
            QQC2.ToolTip.visible: hovered && !menu.visible
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            Accessible.role: Accessible.ButtonMenu
            onClicked: menu.visible ? menu.close() : menu.popup(filterButton, 0, filterButton.height)

            QQC2.Menu {
                id: menu
                Instantiator {
                    model: page.views
                    onObjectAdded: (index, object) => menu.insertItem(index, object)
                    onObjectRemoved: (index, object) => menu.removeItem(object)
                    QQC2.MenuItem {
                        required property var modelData
                        text: modelData.name + (modelData.count > 0 ? " (" + modelData.count + ")" : "")
                        icon.name: modelData.icon
                        checkable: true
                        autoExclusive: true
                        checked: page.view === modelData.id
                        onTriggered: page.show(modelData.id, page.unreadOnly)
                    }
                }
                QQC2.MenuSeparator {}
                QQC2.MenuItem {
                    text: "Unread Only"
                    icon.name: "mail-unread-symbolic"
                    checkable: true
                    checked: page.unreadOnly
                    enabled: page.canBeUnread(page.view)
                    onTriggered: page.show(page.view, !page.unreadOnly)
                }
            }
        }

        QQC2.ToolButton {
            id: appButton
            icon.name: "application-menu-symbolic"
            text: "Klatch's menu"
            display: QQC2.AbstractButton.IconOnly
            down: pressed || appMenu.visible
            QQC2.ToolTip.text: text
            QQC2.ToolTip.visible: hovered && !appMenu.visible
            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            Accessible.role: Accessible.ButtonMenu
            onClicked: appMenu.visible ? appMenu.close() : appMenu.popup(appButton, 0, appButton.height)

            QQC2.Menu {
                id: appMenu
                QQC2.MenuItem {
                    text: "Allow Applets"
                    checkable: true
                    checked: Backend.applets
                    onTriggered: {
                        Backend.allowApplets(checked);
                        if (checked)
                            applicationWindow().showPassiveNotification("Applets and scripts can now read your chats and reply as you.", "long");
                    }
                }
                QQC2.MenuSeparator {}
                QQC2.MenuItem {
                    text: "Quit"
                    icon.name: "application-exit-symbolic"
                    onTriggered: page.quitRequested()
                }
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            position: Kirigami.InlineMessage.Position.Header
            visible: Backend.phase === "offline" || Backend.detail.length > 0 && Backend.phase === "syncing"
            type: Kirigami.MessageType.Warning
            text: (Backend.phase === "offline" ? "Offline. " : "Sync problem. ") + Backend.detail
            actions: Kirigami.Action {
                text: "Retry"
                icon.name: "view-refresh-symbolic"
                onTriggered: Backend.retry()
            }
        }

        // Says which chats these are, so nobody wonders where the others went.
        QQC2.ToolBar {
            Layout.fillWidth: true
            visible: (page.view !== "messages" || page.unreadOnly) && page.searchText.length === 0
            contentItem: RowLayout {
                Kirigami.Icon {
                    Layout.leftMargin: Kirigami.Units.smallSpacing
                    source: page.current.icon
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    text: page.current.name + (page.unreadOnly ? " · Unread" : "")
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                QQC2.ToolButton {
                    icon.name: "window-close-symbolic"
                    text: "Back to all messages"
                    display: QQC2.AbstractButton.IconOnly
                    QQC2.ToolTip.text: text
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onClicked: page.show("messages", false)
                }
            }
        }

        QQC2.ToolBar {
            Layout.fillWidth: true
            visible: page.unreadOnly && page.searchText.length === 0 && page.current.count > 0
            contentItem: RowLayout {
                QQC2.ToolButton {
                    Layout.fillWidth: true
                    icon.name: "mail-mark-read-symbolic"
                    text: "Mark All as Read"
                    onClicked: Backend.markAllRead()
                }
            }
        }
    }

    footer: QQC2.ToolBar {
        readonly property bool searching: page.searchText.length > 0 && Backend.searchLimit.length > 0
        visible: searching || Backend.phase === "connecting" || Backend.phase === "syncing"
        contentItem: RowLayout {
            QQC2.BusyIndicator {
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
            }
            QQC2.Label {
                Layout.fillWidth: true
                text: page.footer.searching ? Backend.searchLimit : Backend.phase === "connecting" ? "Connecting…" : "Checking for new messages…"
                wrapMode: Text.Wrap
            }
        }
    }

    ListView {
        id: list

        reuseItems: true
        currentIndex: -1
        activeFocusOnTab: true
        model: RowModel {
            kind: "chats"
            Component.onCompleted: listen()
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 2
            visible: list.count === 0 && Backend.phase === "online"
            icon.name: page.searchText ? "search-symbolic" : page.current.icon
            text: page.searchText ? "Nothing found" : page.unreadOnly ? "Nothing unread" : page.current.empty
        }

        QQC2.Menu {
            id: chatMenu
            property string guid
            property bool muted
            QQC2.MenuItem {
                text: chatMenu.muted ? "Unmute notifications" : "Mute notifications"
                icon.name: chatMenu.muted ? "notifications-symbolic" : "notifications-disabled-symbolic"
                onTriggered: Backend.mute(chatMenu.guid, !chatMenu.muted)
            }
        }

        section.property: page.searchText ? "section" : ""
        section.delegate: Kirigami.ListSectionHeader {
            // Not a required property: Qt only sets those once, but uses headers again.
            width: ListView.view.width
            text: section
        }

        delegate: Delegates.RoundedItemDelegate {
            id: item

            required property int index
            required property string guid
            required property string title
            required property string preview
            required property string time
            required property string avatar
            required property bool isGroup
            required property int unread
            required property bool muted
            required property string message
            required property string html

            highlighted: message ? page.openedMessage === message : Backend.chat === guid
            text: title
            Accessible.description: (unread > 0 ? unread + " unread. " : "") + preview
            onClicked: {
                page.openedMessage = message;
                page.chosen(guid, message);
            }
            Keys.onReturnPressed: clicked()

            function showMenu() {
                chatMenu.guid = guid;
                chatMenu.muted = muted;
                chatMenu.popup();
            }
            Keys.onMenuPressed: showMenu()
            TapHandler {
                acceptedButtons: Qt.RightButton
                onTapped: item.showMenu()
            }

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                ContactAvatar {
                    implicitWidth: Kirigami.Units.iconSizes.medium + Kirigami.Units.smallSpacing
                    implicitHeight: implicitWidth
                    name: item.title
                    photo: item.avatar
                    isGroup: item.isGroup
                }

                ColumnLayout {
                    spacing: 0
                    RowLayout {
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: item.title
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            font.weight: item.unread > 0 ? Font.Bold : Font.Normal
                        }
                        Kirigami.Icon {
                            visible: item.muted
                            source: "notifications-disabled-symbolic"
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            opacity: 0.7
                        }
                        QQC2.Label {
                            text: item.time
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                        }
                    }
                    RowLayout {
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: item.html || item.preview
                            textFormat: item.html ? Text.StyledText : Text.PlainText
                            elide: Text.ElideRight
                            maximumLineCount: 1
                            font.pointSize: Kirigami.Theme.smallFont.pointSize
                            font.weight: item.unread > 0 ? Font.Bold : Font.Normal
                            opacity: item.unread > 0 ? 1 : 0.7
                        }
                        // Unread shows as bold text plus this number, never as a colour alone.
                        QQC2.Label {
                            visible: item.unread > 0
                            text: item.unread > 99 ? "99+" : item.unread
                            font.pointSize: Kirigami.Theme.smallFont.pointSize
                            font.weight: Font.Bold
                            color: Kirigami.Theme.highlightedTextColor
                            horizontalAlignment: Text.AlignHCenter
                            leftPadding: Kirigami.Units.smallSpacing
                            rightPadding: leftPadding
                            Layout.minimumWidth: implicitHeight
                            background: Rectangle {
                                radius: height / 2
                                color: Kirigami.Theme.highlightColor
                            }
                        }
                    }
                }
            }
        }
    }
}
