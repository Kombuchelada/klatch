import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.delegates as Delegates
import io.github.kombuchelada.klatch

/// Asks whom to write to.
Kirigami.SearchDialog {
    id: dialog

    /// Messages to forward, or none for a new message.
    property list<string> messages
    signal chosen(string chat)

    property ListView view
    property string choice

    function choose(guid) {
        choice = guid;
        close();
    }
    // Only now, because closing gives the focus back to whatever had it before.
    onClosed: if (choice) {
        const guid = choice;
        choice = "";
        chosen(guid);
    }

    searchFieldPlaceholderText: (messages.length > 0 ? "Forward to" : "Write to") + " a name, phone number or email…"
    emptyText: "Nobody found. Phone numbers need an area code, or + and a country code."

    onTextChanged: Backend.findRecipients(text)
    onAboutToShow: Backend.findRecipients(text)
    onAccepted: if (currentItem)
        currentItem.clicked()

    model: RowModel {
        kind: "recipients"
        Component.onCompleted: listen()
        onModelReset: if (dialog.view)
            dialog.view.currentIndex = 0
    }

    section.property: "section"
    section.delegate: Kirigami.ListSectionHeader {
        required property string section
        width: ListView.view.width
        text: section
    }

    delegate: Delegates.RoundedItemDelegate {
        id: item

        required property int index
        required property string guid
        required property string title
        required property string preview
        required property string avatar
        required property bool isGroup

        Component.onCompleted: dialog.view = ListView.view

        text: title
        highlighted: ListView.isCurrentItem
        Accessible.description: preview
        onClicked: dialog.choose(guid)

        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            ContactAvatar {
                implicitWidth: Kirigami.Units.iconSizes.medium
                implicitHeight: implicitWidth
                name: item.title
                photo: item.avatar
                isGroup: item.isGroup
            }
            ColumnLayout {
                spacing: 0
                QQC2.Label {
                    Layout.fillWidth: true
                    text: item.title
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    visible: item.preview !== item.title
                    text: item.preview
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font: Kirigami.Theme.smallFont
                    opacity: 0.7
                }
            }
        }
    }
}
