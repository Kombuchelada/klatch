import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

/// Who is in the open group. With the Private API it can be changed as well. Made anew each time,
/// because a Kirigami dialog keeps the size its content had at first.
Kirigami.Dialog {
    id: dialog

    signal addRequested

    readonly property var people: Backend.people ? JSON.parse(Backend.people) : []
    /// Messages keeps smaller groups as they are.
    readonly property bool canShrink: people.length > 2

    title: "Group Info"
    preferredWidth: Kirigami.Units.gridUnit * 22
    standardButtons: Kirigami.Dialog.NoButton
    padding: Kirigami.Units.largeSpacing

    onClosed: destroy()

    function ask(question, answer, act) {
        sure.title = answer;
        sure.subtitle = question;
        sure.act = act;
        sure.open();
    }

    Kirigami.PromptDialog {
        id: sure
        property var act
        standardButtons: Kirigami.Dialog.NoButton
        customFooterActions: [
            Kirigami.Action {
                text: sure.title
                icon.name: "dialog-ok-symbolic"
                onTriggered: {
                    sure.act();
                    sure.close();
                    dialog.close();
                }
            },
            Kirigami.Action {
                text: "Cancel"
                icon.name: "dialog-cancel-symbolic"
                onTriggered: sure.close()
            }
        ]
    }

    ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            visible: Backend.privateApi
            QQC2.TextField {
                id: name
                text: Backend.chatTitle
                Layout.fillWidth: true
                Accessible.name: "Group name"
                onAccepted: if (rename.enabled)
                    rename.clicked()
            }
            QQC2.Button {
                id: rename
                text: "Rename"
                enabled: name.text.trim().length > 0 && name.text.trim() !== Backend.chatTitle
                onClicked: {
                    Backend.rename(name.text.trim());
                    dialog.close();
                }
            }
        }

        Repeater {
            model: dialog.people
            RowLayout {
                id: person
                required property var modelData
                spacing: Kirigami.Units.largeSpacing
                ContactAvatar {
                    implicitWidth: Kirigami.Units.iconSizes.medium
                    implicitHeight: implicitWidth
                    name: person.modelData[0]
                }
                ColumnLayout {
                    spacing: 0
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: person.modelData[0]
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }
                    Kirigami.SelectableLabel {
                        Layout.fillWidth: true
                        text: person.modelData[1]
                        textFormat: TextEdit.PlainText
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                    }
                }
                QQC2.ToolButton {
                    visible: Backend.privateApi && dialog.canShrink
                    icon.name: "list-remove-symbolic"
                    text: "Remove " + person.modelData[0]
                    display: QQC2.AbstractButton.IconOnly
                    QQC2.ToolTip.text: text
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onClicked: dialog.ask(person.modelData[0] + " will no longer get messages from this group.", "Remove", () => Backend.changePerson(person.modelData[1], false))
                }
            }
        }

        RowLayout {
            visible: Backend.privateApi
            Layout.topMargin: Kirigami.Units.largeSpacing
            QQC2.Button {
                text: "Add Person…"
                icon.name: "list-add-symbolic"
                onClicked: {
                    dialog.close();
                    dialog.addRequested();
                }
            }
            Item {
                Layout.fillWidth: true
            }
            QQC2.Button {
                enabled: dialog.canShrink
                text: "Leave Group…"
                icon.name: "system-log-out-symbolic"
                onClicked: dialog.ask("You will no longer get messages from this group, on any of your devices.", "Leave Group", () => Backend.leave())
            }
        }
        QQC2.Label {
            visible: Backend.privateApi && !dialog.canShrink
            Layout.fillWidth: true
            text: "Leaving or removing somebody needs at least three others in the group."
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            opacity: 0.7
        }
    }
}
