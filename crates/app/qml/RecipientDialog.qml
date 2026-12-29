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
    signal groupChosen(list<string> addresses)

    /// Whether several people can be chosen for a new group.
    property bool allowGroup: false
    /// Whether only single people make sense.
    property bool onlyPeople: false
    /// The people chosen for a group so far, as names and addresses.
    property list<var> people

    function addressOf(guid) {
        return guid.split(";-;")[1] ?? "";
    }
    function addPerson(name, guid) {
        const address = addressOf(guid);
        if (address && !people.some(p => p.address === address))
            people.push({
                name: name,
                address: address
            });
        text = "";
    }
    function startGroup() {
        startsGroup = true;
        close();
    }
    property bool startsGroup: false

    property ListView view
    property string choice

    function choose(guid) {
        choice = guid;
        close();
    }
    // Only now, because closing gives the focus back to whatever had it before.
    onClosed: {
        const [guid, addresses, group] = [choice, people.map(p => p.address), startsGroup];
        choice = "";
        people = [];
        startsGroup = false;
        if (group)
            groupChosen(addresses);
        else if (guid)
            chosen(guid);
    }

    footer: QQC2.ToolBar {
        visible: dialog.people.length > 0
        contentItem: RowLayout {
            Flow {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: dialog.people
                    Kirigami.Chip {
                        required property var modelData
                        required property int index
                        text: modelData.name
                        checkable: false
                        closable: true
                        onRemoved: dialog.people.splice(index, 1)
                    }
                }
            }
            QQC2.Button {
                text: dialog.people.length > 1 ? "Start Group" : "Add another person"
                icon.name: "system-users-symbolic"
                enabled: dialog.people.length > 1
                onClicked: dialog.startGroup()
            }
        }
    }

    searchFieldPlaceholderText: (messages.length > 0 ? "Forward to" : onlyPeople ? "Add" : "Write to") + " a name, phone number or email…"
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
        required property string avatar
        required property bool isGroup

        Component.onCompleted: dialog.view = ListView.view

        text: title
        highlighted: ListView.isCurrentItem
        Accessible.description: preview
        enabled: !isGroup || !dialog.onlyPeople && dialog.people.length === 0
        onClicked: if (dialog.people.length > 0)
            dialog.addPerson(title, guid);
        else
            dialog.choose(guid)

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
            QQC2.ToolButton {
                visible: dialog.allowGroup && !item.isGroup
                icon.name: "list-add-symbolic"
                text: "Add to a new group"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.text: text
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: dialog.addPerson(item.title, item.guid)
            }
        }
    }
}
