import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.delegates as Delegates
import org.kde.kirigamiaddons.components as Components
import io.github.kbubbles

Kirigami.ScrollablePage {
    id: page

    signal chosen(string guid)

    property string searchText
    signal searchRequested

    function focusSearch() {
        searchRequested();
    }

    title: "Chats"
    titleDelegate: Kirigami.SearchField {
        id: search
        Layout.fillWidth: true
        placeholderText: "Search chats…"
        onTextChanged: {
            page.searchText = text;
            Backend.setFilter(text);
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
            if (list.count > 0)
                page.chosen(list.itemAtIndex(0).guid);
        }
    }

    header: Kirigami.InlineMessage {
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

    footer: QQC2.ToolBar {
        visible: Backend.phase === "connecting" || Backend.phase === "syncing"
        contentItem: RowLayout {
            QQC2.BusyIndicator {
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
            }
            QQC2.Label {
                Layout.fillWidth: true
                text: Backend.phase === "connecting" ? "Connecting…" : "Checking for new messages…"
                elide: Text.ElideRight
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
            icon.name: "search-symbolic"
            text: page.searchText ? "No chats found" : "No chats yet"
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

            highlighted: Backend.chat === guid
            text: title
            Accessible.description: (unread > 0 ? unread + " unread. " : "") + preview
            onClicked: page.chosen(guid)
            Keys.onReturnPressed: clicked()

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Components.Avatar {
                    readonly property bool plain: item.isGroup || /^[(+\d]/.test(item.title)

                    implicitWidth: Kirigami.Units.iconSizes.medium + Kirigami.Units.smallSpacing
                    implicitHeight: implicitWidth
                    name: item.title
                    source: item.avatar ? "file://" + item.avatar : ""
                    // Some of the colours picked from names leave the icon invisible.
                    color: plain ? Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.35) : Components.NameUtils.colorsFromString(item.title)
                    iconSource: item.isGroup ? "system-users-symbolic" : "user-symbolic"
                    initialsMode: plain ? Components.Avatar.InitialsMode.UseIcon : Components.Avatar.InitialsMode.UseInitials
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
                        QQC2.Label {
                            text: item.time
                            font: Kirigami.Theme.smallFont
                            opacity: 0.7
                        }
                    }
                    RowLayout {
                        QQC2.Label {
                            Layout.fillWidth: true
                            text: item.preview
                            textFormat: Text.PlainText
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
