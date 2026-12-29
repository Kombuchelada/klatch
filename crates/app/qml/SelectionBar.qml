import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

/// What to do with the selected messages.
QQC2.ToolBar {
    id: root

    property int count
    signal copy
    signal forward
    signal bookmark
    signal remove
    signal cancel

    position: QQC2.ToolBar.Footer

    contentItem: RowLayout {
        QQC2.Label {
            Layout.leftMargin: Kirigami.Units.largeSpacing
            text: root.count === 0 ? "Click messages to select them" : root.count === 1 ? "1 message" : root.count + " messages"
        }
        Kirigami.ActionToolBar {
            Layout.fillWidth: true
            alignment: Qt.AlignRight
            actions: [
                Kirigami.Action {
                    text: "Copy"
                    icon.name: "edit-copy-symbolic"
                    enabled: root.count > 0
                    onTriggered: root.copy()
                },
                Kirigami.Action {
                    text: "Forward…"
                    icon.name: "mail-forward-symbolic"
                    enabled: root.count > 0
                    onTriggered: root.forward()
                },
                Kirigami.Action {
                    text: "Bookmark"
                    icon.name: "bookmark-new-symbolic"
                    enabled: root.count > 0
                    onTriggered: root.bookmark()
                },
                Kirigami.Action {
                    text: "Delete"
                    icon.name: "edit-delete-symbolic"
                    enabled: root.count > 0
                    onTriggered: root.remove()
                },
                Kirigami.Action {
                    text: "Cancel"
                    icon.name: "dialog-cancel-symbolic"
                    onTriggered: root.cancel()
                }
            ]
        }
    }
}
